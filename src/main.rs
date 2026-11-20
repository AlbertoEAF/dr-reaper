use clap::Parser;
use globset::{Glob, GlobSet, GlobSetBuilder};
use std::path::PathBuf;
use std::time::Instant;
use std::{
    error::Error,
    fmt, fs,
    fs::File,
    io,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
};

mod reaper {
    pub use rpp_parser::parser::parse_element;
    pub use rpp_parser::parser::Child;
    pub use rpp_parser::parser::Element;
}

#[derive(Parser)]
struct Args {
    /// Directory to scan
    root: PathBuf,

    /// Follow symlinks
    #[arg(short, long)]
    follow_links: bool,

    /// Write output to a file
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Choose paths to ignore
    #[arg(short, long)]
    exclude_paths_file: Option<PathBuf>,
}

#[derive(PartialEq)]
enum FsFileType {
    Symlink,
    Dir,
    File,
    Other,
}

impl fmt::Display for FsFileType {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let s = match self {
            FsFileType::Symlink => "S",
            FsFileType::Dir => "D",
            FsFileType::File => "F",
            FsFileType::Other => "O",
        };
        write!(f, "{}", s)
    }
}

fn parse_file_type(ft: fs::FileType) -> FsFileType {
    match ft {
        ft if ft.is_symlink() => FsFileType::Symlink,
        ft if ft.is_dir() => FsFileType::Dir,
        ft if ft.is_file() => FsFileType::File,
        _ => FsFileType::Other,
    }
}

struct FsEntry {
    ftype: FsFileType,
    path: PathBuf,
}

fn visit(
    path: &Path,
    fs_entries: &mut Vec<FsEntry>,
    //    follow_symlinks: bool,
    exclude_globset: &GlobSet,
) {
    let mut dir_queue = vec![path.to_path_buf()];

    while let Some(dir) = dir_queue.pop() {
        if exclude_globset.is_match(&dir) {
            continue; // skipping.
        }
        // println!("scanning {}", dir.display());
        let dir_entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) => {
                eprintln!("Cannot read dir {}: {err}", dir.display());
                continue;
            }
        };
        let mut child_dirs = Vec::new();
        for entry in dir_entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    eprintln!("Cannot read {}: {err}", dir.display());
                    continue;
                }
            };
            let path = entry.path();
            let ftype = match entry.file_type() {
                Ok(ftype) => parse_file_type(ftype),
                Err(err) => {
                    eprintln!("Cannot get type for {}: {err}", path.display());
                    continue;
                }
            };
            if let FsFileType::Dir = ftype {
                child_dirs.push(path.clone());
            }
            fs_entries.push(FsEntry { ftype, path });
        }
        dir_queue.extend(child_dirs);
    }
}

fn read_exclude_paths(path: &Path) -> Result<GlobSet, Box<dyn Error>> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let mut builder = GlobSetBuilder::new();

    for line in reader.lines() {
        builder.add(Glob::new(&line?)?);
    }

    Ok(builder.build()?)
}

fn walk(element: &reaper::Element, depth: usize) {
    let indent = "  ".repeat(depth);
    println!("{indent}{:?} {:?}", element.tag, element.attr);

    for child in &element.children {
        match child {
            reaper::Child::Line(line) => {
                println!("{indent}  Line: {line:?}");
            }
            reaper::Child::Element(nested) => {
                walk(nested, depth + 1);
            }
        }
    }
}

#[derive(Debug)]
struct ReaperItem {
    name: String,
    source_path: PathBuf,
}

#[derive(Debug)]
struct ReaperTrack {
    name: String,
    items: Vec<ReaperItem>,
}

fn find_reaper_line_tagged(children: &[reaper::Child], tag: &str) -> Option<String> {
    children.iter().find_map(|c| match c {
        reaper::Child::Line(line) if line.first() == Some(&tag) => {
            line.get(1).copied().map(str::to_owned)
        }
        _ => None,
    })
}

/// Makes things faster and skips the bug in parsing extensions in rpp-parser e.g. with mcu_klinke
fn strip_useless_blocks(text: &str) -> String {
    let mut skip_depth = 0;

    text.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if skip_depth == 0 {
                if trimmed == "<EXTENSIONS"
                    || trimmed.starts_with("<VST ")
                    || trimmed.starts_with("<SOURCE MIDI")
                {
                    skip_depth = 1;
                    return None;
                }
            } else {
                if trimmed == ">" {
                    skip_depth -= 1;
                } else if trimmed.starts_with("<") {
                    skip_depth += 1;
                }
                return None;
            }

            Some(line)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_reaper_project_media_files(path: &Path) {
    println!("\n### Parsing .rpp {}", path.display());

    let text: String = fs::read_to_string(path).unwrap();
    let filtered: String = strip_useless_blocks(&text);
    //    rpf_file.write_all(filtered.as_bytes()).unwrap();
    println!(
        "filtered from {}B to {}B. parsing...",
        text.len(),
        filtered.len()
    );

    /*
        let myrpf = std::path::Path::new("/tmp/reaper-missing-files-finder.myrpf");
        eprintln!(
            "Creating diagnostic file at {} and launching comparison",
            myrpf.display()
        );

        let mut file = fs::File::create(myrpf).unwrap();
        file.write_all(filtered.as_bytes()).unwrap();
        drop(file);
    */

    let project = match reaper::parse_element(&filtered) {
        Ok(project) => project,
        Err(parse_error) => {
            eprintln!("ERROR parsing project file: {parse_error}");
            let myrpf = std::path::Path::new("/tmp/reaper-missing-files-finder.myrpf");
            eprintln!(
                "Creating diagnostic file at {} and launching comparison",
                myrpf.display()
            );

            let mut file = fs::File::create(myrpf).unwrap();
            file.write_all(filtered.as_bytes()).unwrap();
            drop(file); // Ensure the file is closed before launching the comparison.

            match Command::new("bcompare")
                .arg(path)
                .arg(myrpf)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(_child) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    // diff exits with status 1 when files differ; that's normal.
                    Command::new("diff")
                        .arg("-u")
                        .arg(path)
                        .arg(myrpf)
                        .status()
                        .expect("Could not launch diff");
                }
                Err(e) => panic!("Could not launch bcompare: {e}"),
            }

            panic!("Could not parse project: {parse_error}");
        }
    };
    println!(
        "{:?} {:?} {:?}",
        project.tag,
        project.attr,
        project.children.len()
    );

    //walk(&project, 0);
    let mut tracks = Vec::new();

    for child in &project.children {
        if let reaper::Child::Element(track) = child {
            if track.tag == "TRACK" {
                let track_name = find_reaper_line_tagged(&track.children, "NAME")
                    .expect("Could not find track name!");

                /*
                let mut items = Vec::new();
                                track
                                    .children
                                    .iter()
                                    .filter(|el| el.tag == "ITEM")
                                    .map(|item| {
                                        let item_name = item
                                            .children
                                            .iter()
                                            .find(|x| matches!(x, reaper::Child::Line(line) if line.tag == "NAME"));
                                        let source = item
                                            .children
                                            .iter()
                                            .find(|x| matches!(x, reaper::Child::Element(s) if s.tag == "SOURCE"));
                                    })
                                    .collect();
                */
                tracks.push(ReaperTrack {
                    name: track_name,
                    items: Vec::new(),
                });
            }
        }
    }

    println!("{:?}", tracks);
}

fn filter_rpp_projects(fs_entries: &[FsEntry]) -> Vec<PathBuf> {
    fs_entries
        .iter()
        .filter(|entry| {
            entry.ftype == FsFileType::File
                && entry
                    .path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("rpp"))
        })
        .map(|entry| entry.path.clone())
        .collect()
}

fn main() -> std::io::Result<()> {
    let args = Args::parse();

    let mut file = io::BufWriter::new(
        fs::File::create(match args.output {
            Some(path) => path,
            None => PathBuf::from("reaper-scanner.log"),
        })
        .expect("Cannot write out file"),
    );

    let exclude_globs = match &args.exclude_paths_file {
        Some(path) => read_exclude_paths(path).unwrap(),
        None => GlobSetBuilder::new().build().unwrap(),
    };

    let mut fs_entries = vec![];

    let root_type = fs::symlink_metadata(&args.root)
        .expect("Cannot inspect root dir")
        .file_type();
    if !root_type.is_dir() {
        eprintln!("Root path is not a dir: {}", args.root.display());
        std::process::exit(2);
    };

    let ti = Instant::now();
    visit(
        &args.root,
        &mut fs_entries,
        //args.follow_links,
        &exclude_globs,
    );
    let elapsed = ti.elapsed();
    println!("Found {} entries in {elapsed:?}", fs_entries.len());

    for entry in &filter_rpp_projects(&fs_entries) {
        println!("{}", entry.display());

        parse_reaper_project_media_files(entry);
    }

    println!("Writing listing to disk...");

    let ti = Instant::now();
    for entry in fs_entries {
        writeln!(file, "{} {}", entry.ftype, entry.path.display()).unwrap();
    }
    let elapsed = ti.elapsed();
    println!("Writing completed in {elapsed:?}");

    Ok(())
}
