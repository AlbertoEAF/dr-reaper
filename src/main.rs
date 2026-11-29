#![allow(unused)]

use reaper_doctor::{
    colors,
    fsentries::{self, scan, FsEntriesIndex},
    reaper::ReaperProject,
    scanner_legacy::{self, FsEntry, FsFileType},
};

use clap::Parser;
use colors::bold;
use globset::{Glob, GlobSet, GlobSetBuilder};

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;
use std::{
    error::Error,
    fs,
    fs::File,
    io::{self, BufRead, BufReader, Write},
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

fn choose_path(candidates: &[&Path]) -> io::Result<Option<PathBuf>> {
    if candidates.is_empty() {
        return Ok(None);
    }

    println!("Choose a file to use:");
    for (i, path) in candidates.iter().enumerate() {
        println!("  {}) {}", i + 1, path.display());
    }

    loop {
        print!(
            "Selection [1-{}, 0 to skip, e to abort]: ",
            candidates.len()
        );
        io::stdout().flush()?;

        let mut input = String::new();
        io::stdin().read_line(&mut input)?;

        if input.trim() == "e" {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "User aborted"));
        }

        match input.trim().parse::<usize>() {
            Ok(0) => return Ok(None),
            Ok(n) if n <= candidates.len() => {
                return Ok(Some(candidates[n - 1].to_path_buf()));
            }
            _ => println!("Please enter a number from 0 to {}.", candidates.len()),
        }
    }
}

fn scan_missing_rpp_media(rpp: &ReaperProject, fs_entries: &[FsEntry]) -> io::Result<Vec<PathBuf>> {
    println!("> Scanning missing media in {}", rpp.path.display());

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
                log::error!(
                    "Missing media: '{}' \n Track: {} Item: {}",
                    item.source_path.display(),
                    track.name,
                    item.name,
                );

                let file_name = item_media_path.file_name();
                let candidates: Vec<&Path> = path_set
                    .iter()
                    .copied()
                    .filter(|p| p.file_name() == file_name)
                    .collect();

                if candidates.len() == 0 {
                    missing_nonfixable.push(item_media_path);
                } else {
                    let Some(chosen_src_path) = choose_path(&candidates)? else {
                        continue; // User skipped.
                    };
                    let chosen_src_path = chosen_src_path
                        .canonicalize()
                        .expect("Could not find src media file to copy.");

                    let destination_dir = item_media_path
                        .parent()
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidInput,
                                "Destination path has no parent directory",
                            )
                        })?
                        .canonicalize()?;

                    let destination_name = item_media_path.file_name().ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::InvalidInput,
                            "Destination path has no filename",
                        )
                    })?;

                    let destination = destination_dir.join(destination_name);

                    let project_dir = rpp
                        .path
                        .parent()
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidInput,
                                "Project path has no parent directory",
                            )
                        })?
                        .canonicalize()?;

                    if !destination.starts_with(&project_dir) {
                        log::error!(
                            "WARNING: the destination path '{}' is outside the project folder '{}'",
                            item_media_path.display(),
                            project_dir.display()
                        );
                    }
                    println!(
                        "INFO: Will copy '{}' to '{}'",
                        item_media_path.display(),
                        project_dir.display()
                    );
                    println!("Copy file to project [y/N]? ");
                    io::stdout().flush().unwrap();

                    let mut input = String::new();
                    io::stdin().read_line(&mut input).unwrap();
                    if input.trim().eq_ignore_ascii_case("y") {
                        fs::copy(chosen_src_path, item_media_path)?;
                        println!("Item copied successfuly");
                    } else {
                        println!("User skipped copy.");
                    }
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

    Ok(missing_nonfixable)
}

fn read_or_rescan_fs_entries(args: &Args, root: &Path, exclude_globs: &GlobSet) -> Vec<FsEntry> {
    if let Some(fs_entries_infile) = args.input_fs_entries_path.as_deref() {
        println!(
            "Reading fs_entries from input file {}",
            fs_entries_infile.display()
        );
        scanner_legacy::read_fs_entries_from_file(fs_entries_infile).expect(&format!(
            "Could not find fs_entries file '{}'",
            fs_entries_infile.display()
        ))
    } else {
        let mut fs_entries = vec![];
        let ti = Instant::now();
        scanner_legacy::scan(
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

fn read_or_rescan_fs_entries_2(
    args: &Args,
    root: &Path,
    exclude_globs: &GlobSet,
) -> FsEntriesIndex {
    if let Some(fs_entries_infile) = args.input_fs_entries_path.as_deref() {
        println!(
            "Reading fs_entries from input file {}",
            fs_entries_infile.display()
        );

        return FsEntriesIndex::read_from_file(fs_entries_infile).expect(&format!(
            "Could not find fs_entries file '{}'",
            fs_entries_infile.display()
        ));
    } else {
        let ti = Instant::now();
        let fs_entries = fsentries::scan(&root, &exclude_globs).unwrap();
        let elapsed = ti.elapsed();
        println!(
            "Found {} fs_entries in {elapsed:?}",
            fs_entries.dirs_index.len()
        );

        let fs_entries_write_path = match &args.output {
            Some(path) => path.clone(),
            None => PathBuf::from("reaper-scanner.fsentries2"),
        };

        println!(
            "Writing fs_entries to disk at {}",
            fs_entries_write_path.display()
        );
        fs_entries.write_to_file(&fs_entries_write_path).unwrap();
        println!("Writing fs_entries completed");

        fs_entries
    }
}

fn main() -> std::io::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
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
        log::error!("Root path is not a dir: {}", root.display());
        std::process::exit(2);
    };

    //let fs_entries = read_or_rescan_fs_entries(&args, &root, &exclude_globs);

    let fs_entries2 = read_or_rescan_fs_entries_2(&args, &root, &exclude_globs);

    /*
    for entry in &filter_rpp_projects(&fs_entries) {
        println!("{}", entry.display());

        let rpp = reaper::parse_reaper_project_media_files(&std::path::absolute(entry).unwrap());

        scan_missing_rpp_media(&rpp, &fs_entries)?;
    }
    */

    Ok(())
}
