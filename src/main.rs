use clap::Parser;
use colors::bold;
use globset::{Glob, GlobSet, GlobSetBuilder};
use sha2::{Digest, Sha256};
use std::{
    error::Error,
    fs,
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    path::PathBuf,
    time::Instant,
};

use dr_reaper::{
    colors,
    fsentries::{self, FsEntriesIndex, FsEntryKind},
    reaper::{self, ReaperProject},
};

fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];

    loop {
        let bytes_read = file.read(&mut buffer)?;
        if bytes_read == 0 {
            break;
        }
        hasher.update(&buffer[..bytes_read]);
    }

    Ok(hex::encode(hasher.finalize()))
}

#[derive(Parser)]
struct Args {
    /// Directory to scan
    root: PathBuf,

    /// Write output to a file
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Choose paths to ignore
    #[arg(short, long)]
    exclude_paths_file: Option<PathBuf>,

    /// Read fs-entries from a prior listing
    #[arg(long)]
    input_fs_entries_path: Option<PathBuf>,

    /// Skip processing rpp projects with multiple matching source
    /// candidate files with different hashes.
    ///
    /// This is useful to skip handling projects whose files have to
    /// be manually reviewed carefully.
    #[arg(long)]
    skip_multiple_source_groups: bool,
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

fn filter_rpp_projects(fs_entries: &FsEntriesIndex) -> io::Result<Vec<PathBuf>> {
    let mut rpp_paths = Vec::<PathBuf>::new();

    for entry in &fs_entries.files_index {
        if entry.kind != FsEntryKind::File {
            continue; // Ignore links.
        }

        let path = fs_entries.path(&entry)?;
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("rpp"))
        {
            rpp_paths.push(path);
        }
    }

    rpp_paths.sort();
    Ok(rpp_paths)
}

fn choose_path(
    candidates: &[PathBuf],
    skip_multiple_source_groups: bool,
) -> io::Result<Option<PathBuf>> {
    if candidates.is_empty() {
        return Ok(None);
    }

    println!("Hashing candidates...");
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    let mut missing_candidates = Vec::new();
    for path in candidates {
        match sha256_file(path) {
            Ok(hash) => entries.push((hash, path.clone())),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                missing_candidates.push(path.display());
            }
            Err(err) => return Err(err),
        }
    }
    entries.sort_by(|(hash_a, path_a), (hash_b, path_b)| {
        hash_a.cmp(hash_b).then_with(|| path_a.cmp(path_b))
    });
    if skip_multiple_source_groups && entries.windows(2).any(|pair| pair[0].0 != pair[1].0) {
        log::info!("Detected multiple source groups with different hashes. Skipping.");
        return Ok(None); // Use `return None;` if the function doesn't return a Result.
    }
    if !missing_candidates.is_empty() {
        log::warn!("Skipping missing candidates {:?}", missing_candidates);
    }

    println!("\n\nChoose a file to use:");
    let mut last_different_hash = "";
    for (i, (hash, path)) in entries.iter().enumerate() {
        if hash != last_different_hash {
            println!("\n -- group of files with same sha256 hash=[{}] --", hash);
            last_different_hash = hash;
        }
        println!("  {}) {}", i + 1, path.display());
    }
    println!("");

    loop {
        print!("Selection [1-{}, s to skip, e to abort]: ", entries.len());
        io::stdout().flush()?;
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;

        if input.trim() == "e" {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "User aborted"));
        } else if input.trim() == "s" {
            return Ok(None);
        }

        match input.trim().parse::<usize>() {
            Ok(n) if n <= entries.len() => {
                return Ok(Some(entries[n - 1].1.to_path_buf()));
            }
            _ => println!("Please enter a valid option."),
        }
    }
}

fn has_windows_drive_prefix(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

fn scan_missing_rpp_media(
    rpp: &ReaperProject,
    fs_entries: &FsEntriesIndex,
    skip_multiple_source_groups: bool,
) -> io::Result<Vec<PathBuf>> {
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

    //let path_set: HashSet<&Path> = fs_entries.iter().map(|f| f.path.as_path()).collect();

    // Updated by the user in case he wants all copies to be assumed on a given project after the first one.
    let mut accept_all_copies_in_project = false;

    let mut items_count = 0;
    let mut missing_nonfixable = Vec::new();
    for track in &rpp.tracks {
        for item in &track.items {
            items_count += 1;
            let reaper_media_source_path = item.source_path.clone();

            if reaper_media_source_path.exists() || rpp.get_item_media_path(item).exists() {
                continue; // No problem.
            }
            if cfg!(target_family = "windows") {
                todo!("Windows path remappings not supported yet!");
            }

            let reaper_media_item_dir = reaper_media_source_path.parent().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Destination path has no parent directory",
                )
            })?;
            let reaper_media_item_filename = item.get_media_filename();

            if project_dir.join(reaper_media_item_filename).exists() {
                continue; // Reaper can also find media files within
                          // the project root folder even if the
                          // described source path parent dir does not
                          // match.
            }

            println!(
                "Missing media file:\n Track name\t'{}'\n Item name\t'{}'\n Filepath\t'{}'",
                track.name,
                item.name,
                item.source_path.display(),
            );
            if missing_nonfixable.contains(&reaper_media_source_path) {
                log::warn!("Detected repeated non-fixable media item. Skipping.");
                continue;
            }

            let mut candidates: Vec<PathBuf> = Vec::new();
            let mut unavailable_candidates: Vec<PathBuf> = Vec::new();
            for value in fs_entries.get_file_paths_with_file_name(reaper_media_item_filename)? {
                if value.exists() {
                    candidates.push(value);
                } else {
                    unavailable_candidates.push(value);
                }
            }
            if !unavailable_candidates.is_empty() {
                log::warn!("Missing candidates in disk: {:?}", unavailable_candidates);
            }
            if candidates.len() == 0 {
                log::warn!("Non-fixable error! No candidates found.");
                missing_nonfixable.push(reaper_media_source_path);
            } else {
                let chosen_src_path = if candidates.len() == 1 {
                    println!(
                        "Single candidate replacement found:\n\t'{}'",
                        candidates[0].clone().display()
                    );
                    candidates[0].clone()
                } else {
                    let Some(path) = choose_path(&candidates, skip_multiple_source_groups)? else {
                        continue;
                    };
                    path
                };
                let chosen_src_path = chosen_src_path
                    .canonicalize()
                    .expect("Could not find src media file to copy.");

                let destination_dir = if item.is_win_path_format {
                    // We cannot use windows paths in linux unless they were relative to the folder. Use the project dir instead.
                    if reaper_media_item_dir.has_root()
                        || has_windows_drive_prefix(&reaper_media_item_dir.to_string_lossy())
                    {
                        log::info!(
                            "Detected Windows path with drive root that cannot be found on a Unix system. Using project dir instead (safest)."
                        );
                        project_dir.clone()
                    } else {
                        // Is relative path within project_dir in reaper .rpp format:
                        project_dir.join(reaper_media_item_dir.to_path_buf())
                    }
                } else {
                    if reaper_media_item_dir.has_root() {
                        log::info!(
                            "Target media item directory would be located outside project folder. Using project folder root instead (safest)."
                        );
                        project_dir.clone()
                    } else {
                        // Is relative path within project_dir in reaper .rpp format:
                        project_dir.join(reaper_media_item_dir.to_path_buf())
                    }
                };

                let destination = destination_dir.join(reaper_media_item_filename);

                println!(
                    "INFO: Will copy\n\tfrom\t'{}'\n\tto\t'{}'",
                    chosen_src_path.display(),
                    destination.display()
                );
                let mut input = String::new();
                if !accept_all_copies_in_project {
                    print!(
                        "Copy file to project [Y (yes, default) / n (no) / a (yes to all in this project)]? "
                    );
                    io::stdout().flush()?;
                    io::stdin().read_line(&mut input).unwrap();
                    input = input.trim().to_string();
                    if input.eq_ignore_ascii_case("a") {
                        println!("Accepting all future missing file copies in project");
                        accept_all_copies_in_project = true;
                    }
                }
                if accept_all_copies_in_project
                    || input.is_empty()
                    || input.eq_ignore_ascii_case("y")
                {
                    let parent = destination
                        .parent()
                        .expect("Must exist because we use absolute paths");

                    fs::create_dir_all(parent).map_err(|err| {
                        io::Error::new(
                            err.kind(),
                            format!(
                                "cannot create destination directory '{}': {err}",
                                parent.display()
                            ),
                        )
                    })?;

                    fs::copy(&chosen_src_path, &destination).map_err(|err| {
                        io::Error::new(
                            err.kind(),
                            format!(
                                "cannot copy '{}' to '{}': {err}",
                                chosen_src_path.display(),
                                destination.display()
                            ),
                        )
                    })?;

                    println!("Item copied successfuly");
                } else {
                    println!("User skipped copy.");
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

fn read_or_rescan_fs_entries(args: &Args, root: &Path, exclude_globs: &GlobSet) -> FsEntriesIndex {
    if let Some(fs_entries_infile) = args.input_fs_entries_path.as_deref() {
        log::info!(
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
        log::info!(
            "Found {} fs_entries in {elapsed:?}",
            fs_entries.dirs_index.len()
        );

        let fs_entries_write_path = match &args.output {
            Some(path) => path.clone(),
            None => PathBuf::from("reaper-scanner.fsentries2"),
        };

        log::info!(
            "Writing fs_entries to disk at {}",
            fs_entries_write_path.display()
        );
        fs_entries.write_to_file(&fs_entries_write_path).unwrap();
        log::info!("Writing fs_entries completed");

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

    let fs_entries = read_or_rescan_fs_entries(&args, &root, &exclude_globs);

    let mut missing_rpps = Vec::new();
    for entry in &filter_rpp_projects(&fs_entries)? {
        if !entry.exists() {
            missing_rpps.push(entry.clone());
            continue;
        }
        let rpp = reaper::parse_reaper_project_media_files(&std::path::absolute(entry)?)?;

        scan_missing_rpp_media(&rpp, &fs_entries, args.skip_multiple_source_groups)?;
    }
    log::warn!(
        "Could not find the following.rpp files in disk: {:?}",
        missing_rpps
    );

    log::info!("Finished scanning .rpp sessions");

    Ok(())
}
