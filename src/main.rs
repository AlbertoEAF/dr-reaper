mod colors;
mod reaper;
mod scanner;
use clap::Parser;
use colors::bold;
use globset::{Glob, GlobSet, GlobSetBuilder};
use reaper::ReaperProject;
use scanner::{FsEntry, FsFileType};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;
use std::{
    error::Error,
    fs,
    fs::File,
    io,
    io::{BufRead, BufReader, Write},
    path::Path,
};

#[derive(Parser)]
struct Args {
    /// Directory to scan
    root: PathBuf,

    /// Do NOT follow symlinks
    #[arg(short = 'l', long)]
    exclude_symlinks: bool,

    /// Write output to a file
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Choose paths to ignore
    #[arg(short, long)]
    exclude_paths_file: Option<PathBuf>,

    /// Read fs-entries from a prior listing
    #[arg(long)]
    input_fs_entries_path: Option<PathBuf>,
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

fn scan_missing_rpp_media(rpp: &ReaperProject, fs_entries: &[FsEntry]) -> Vec<PathBuf> {
    println!("Scanning missing media in {}", rpp.path.display());

    let path_set: HashSet<&Path> = fs_entries.iter().map(|f| f.path.as_path()).collect();

    let mut items_count = 0;
    let mut missing_nonfixable = Vec::new();
    for track in &rpp.tracks {
        for item in &track.items {
            items_count += 1;
            let item_media_path = rpp.get_item_media_path(item);

            if !item_media_path.exists() {
                // needs media online, but is what we want! todo change back.
                //if !path_set.contains(&item_media_path.as_path()) {
                eprintln!(
                    "Missing project media '{}' @ track='{}' item='{}'",
                    item.source_path.display(),
                    track.name,
                    item.name,
                );

                let file_name = item_media_path.file_name();
                let mut candidate_num = 0;
                for candidate_path in &path_set {
                    if candidate_path.file_name() == file_name {
                        println!(
                            " >> Possible alternative path {}: {}",
                            candidate_num,
                            candidate_path.display()
                        );
                        candidate_num += 1;
                    }
                }

                if candidate_num == 0 {
                    missing_nonfixable.push(item_media_path);
                }
            }
        }
    }

    let emoji = if missing_nonfixable.len() > 0 {
        "❌"
    } else {
        "✅"
    };

    println!(
        "{}",
        bold(&format!(
            "{} {} missing non-fixable / {} missing fixable / {} total items",
            emoji,
            missing_nonfixable.len(),
            items_count - missing_nonfixable.len(),
            items_count
        ))
    );

    missing_nonfixable
}

fn read_or_rescan_fs_entries(args: &Args, root: &Path, exclude_globs: &GlobSet) -> Vec<FsEntry> {
    if let Some(fs_entries_infile) = args.input_fs_entries_path.as_deref() {
        println!(
            "Reading fs_entries from input file {}",
            fs_entries_infile.display()
        );
        scanner::read_fs_entries_from_file(fs_entries_infile).expect(&format!(
            "Could not find fs_entries file '{}'",
            fs_entries_infile.display()
        ))
    } else {
        let mut fs_entries = vec![];
        let ti = Instant::now();
        scanner::scan(
            &root,
            &mut fs_entries,
            //args.follow_links,
            &exclude_globs,
        );
        let elapsed = ti.elapsed();
        println!("Found {} fs_entries in {elapsed:?}", fs_entries.len());

        let fs_entries_write_path = match &args.output {
            Some(path) => path.clone(),
            None => PathBuf::from("reaper-scanner.fsentries"),
        };

        let mut fs_entries_file = io::BufWriter::new(
            fs::File::create(&fs_entries_write_path).expect("Cannot write out fs_entries_file"),
        );
        println!(
            "Writing fs_entries to disk at {}",
            fs_entries_write_path.display()
        );
        for entry in &fs_entries {
            writeln!(fs_entries_file, "{} {}", entry.ftype, entry.path.display()).unwrap();
        }
        println!("Writing fs_entries completed");

        fs_entries
    }
}

fn main() -> std::io::Result<()> {
    let args = Args::parse();

    let exclude_globs = match &args.exclude_paths_file {
        Some(path) => read_exclude_paths(path).unwrap(),
        None => GlobSetBuilder::new().build().unwrap(),
    };

    let root = std::path::absolute(&args.root)?;

    let root_type = fs::symlink_metadata(&root)
        .expect("Cannot inspect root dir")
        .file_type();
    if !root_type.is_dir() {
        eprintln!("Root path is not a dir: {}", root.display());
        std::process::exit(2);
    };

    let fs_entries = read_or_rescan_fs_entries(&args, &root, &exclude_globs);

    for entry in &filter_rpp_projects(&fs_entries) {
        println!("{}", entry.display());

        let rpp = reaper::parse_reaper_project_media_files(&std::path::absolute(entry).unwrap());

        scan_missing_rpp_media(&rpp, &fs_entries);
    }

    Ok(())
}
