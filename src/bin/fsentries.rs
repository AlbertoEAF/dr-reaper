use clap::{Parser, Subcommand};
use globset::{Glob, GlobSet, GlobSetBuilder};
use std::path::PathBuf;

use reaper_doctor::fsentries;

use std::collections::HashSet;
use std::time::Instant;
use std::{
    error::Error,
    fs,
    fs::File,
    io::{self, BufRead, BufReader, Write},
    path::Path,
};

#[derive(Parser)]
#[command(name = "fsentries", about = "Index and merge filesystem entries")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Scan a directory and write an .fsentries file
    Index {
        #[arg(long)]
        root: PathBuf,

        #[arg(long)]
        output: PathBuf,

        /// Choose paths to ignore
        #[arg(short, long)]
        exclude_paths_file: PathBuf, //Option<PathBuf>,
    },

    /// Merge .fsentries snapshots
    Merge {
        #[arg(long)]
        config: PathBuf,

        /// Snapshot to merge; may be provided more than once
        #[arg(long, required = true)]
        input: Vec<PathBuf>,

        #[arg(long)]
        output: PathBuf,
    },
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    match Cli::parse().command {
        Command::Index {
            root,
            exclude_paths_file,
            output,
        } => {
            run_index(root, exclude_paths_file, output)?;
        }
        Command::Merge {
            config,
            input,
            output,
        } => {
            run_merge(config, input, output)?;
        }
    }

    Ok(())
}

fn run_index(
    root: PathBuf,
    exclude_paths_file: PathBuf,
    output: PathBuf,
) -> Result<(), Box<dyn std::error::Error>> {
    // Call your scanner and write the resulting index.
    let exclude_globset = read_exclude_paths(&exclude_paths_file)?;

    log::info!("Scanning FS under {}", root.display());
    let start = Instant::now();
    let fs_entries = fsentries::scan(&root, &exclude_globset)?;
    let elapsed = start.elapsed();

    log::info!(
        "Scanned {} directories and {} files in {:.2?}",
        fs_entries.dirs_index.len(),
        fs_entries.files_index.len(),
        elapsed,
    );

    fs_entries.write_to_file(&output)?;
    log::info!("Index written in '{}'", output.display());
    Ok(())
}

fn run_merge(
    config: PathBuf,
    inputs: Vec<PathBuf>,
    output: PathBuf,
) -> Result<(), Box<dyn std::error::Error>> {
    let remappings = fsentries::FsEntriesRemappings::read_from_yaml(&config)?;
    let merged = fsentries::merge::merge_index_files(&inputs, &remappings)?;
    merged.write_to_file(&output)?;
    log::info!("Merged index written to '{}'", output.display());
    Ok(())
}
