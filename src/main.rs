mod reaper;
mod scanner;

use clap::Parser;
use globset::{Glob, GlobSet, GlobSetBuilder};
use scanner::{FsEntry, FsFileType};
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

    let root = std::path::absolute(&args.root)?;

    let root_type = fs::symlink_metadata(&root)
        .expect("Cannot inspect root dir")
        .file_type();
    if !root_type.is_dir() {
        eprintln!("Root path is not a dir: {}", root.display());
        std::process::exit(2);
    };

    let ti = Instant::now();
    scanner::scan(
        &root,
        &mut fs_entries,
        //args.follow_links,
        &exclude_globs,
    );
    let elapsed = ti.elapsed();
    println!("Found {} entries in {elapsed:?}", fs_entries.len());

    for entry in &filter_rpp_projects(&fs_entries) {
        println!("{}", entry.display());

        reaper::parse_reaper_project_media_files(&std::path::absolute(entry).unwrap());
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
