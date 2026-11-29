mod scanner_legacy {}

use globset::GlobSet;
use std::{
    fmt,
    fs::{self, File},
    io::{self, BufRead, BufReader, ErrorKind},
    path::{Path, PathBuf},
};

#[derive(PartialEq)]
pub enum FsFileType {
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

#[allow(dead_code)]
pub struct FsEntry {
    pub ftype: FsFileType,
    pub path: PathBuf,
}

pub fn scan(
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

pub fn read_fs_entries_from_file(path: &std::path::Path) -> io::Result<Vec<FsEntry>> {
    let reader = BufReader::new(File::open(path)?);
    let mut entries = Vec::new();

    for line in reader.lines() {
        let line = line?;
        let (kind, path) = line
            .split_once(' ')
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "invalid entry line"))?;

        let ftype = match kind {
            "S" => FsFileType::Symlink,
            "D" => FsFileType::Dir,
            "F" => FsFileType::File,
            "O" => FsFileType::Other,
            _ => return Err(io::Error::new(ErrorKind::InvalidData, "unknown file type")),
        };

        entries.push(FsEntry {
            ftype,
            path: PathBuf::from(path),
        });
    }

    Ok(entries)
}
