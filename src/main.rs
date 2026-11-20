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
};

fn wait_for_enter() -> std::io::Result<()> {
    print!("Press Enter to continue...");
    io::stdout().flush()?; // Show the prompt before waiting
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(())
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
    follow_symlinks: bool,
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
                Ok(file_type) => file_type,
                Err(err) => {
                    eprintln!("Cannot get type for {}: {err}", path.display());
                    continue;
                }
            };
            let ftype = parse_file_type(entry.file_type().unwrap());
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
        args.follow_links,
        &exclude_globs,
    );
    let elapsed = ti.elapsed();
    println!("Found {} entries in {elapsed:?}", fs_entries.len());

    println!("Writing listing to disk...");

    let ti = Instant::now();
    for entry in fs_entries {
        writeln!(file, "{} {}", entry.ftype, entry.path.display()).unwrap();
    }
    let elapsed = ti.elapsed();
    println!("Writing completed in {elapsed:?}");

    Ok(())
}
