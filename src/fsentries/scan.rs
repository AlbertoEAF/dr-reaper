use globset::GlobSet;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::{self},
    io::Error,
    io::{self},
    path::{Path, PathBuf},
};

use super::{FsEntriesIndex, FsEntry, FsEntryKind, FsEntryRef};

fn read_dir_sorted(path: &Path) -> io::Result<Vec<fs::DirEntry>> {
    let entries = fs::read_dir(path)?;
    let mut successful = Vec::new();

    for entry in entries {
        match entry {
            Ok(entry) => successful.push(entry),
            Err(err) => log::error!("Cannot read an entry in {}: {err}", path.display()),
        }
    }

    successful.sort_by_key(|entry| entry.file_name());
    Ok(successful)
}

pub fn scan(path: &Path, exclude_globset: &GlobSet) -> Result<FsEntriesIndex, Error> {
    let mut dirs_index = HashMap::<FsEntryRef, FsEntry>::new();
    let mut files_index = HashSet::<FsEntry>::new();
    let mut dir_id_counter: u64 = 1;
    let root_id = FsEntryRef(dir_id_counter);
    let root = FsEntry {
        parent_id: FsEntryRef(0),
        path_chunk: path.to_path_buf(),
        kind: FsEntryKind::Dir { id: root_id },
    };
    dirs_index.insert(root_id, root);
    let mut dir_queue = VecDeque::<FsEntryRef>::new();
    dir_queue.push_back(root_id);

    while let Some(parent_dir_id) = dir_queue.pop_front() {
        let parent_dir_path = dirs_index
            .get(&parent_dir_id)
            .expect("queued dir must exist.")
            .path(&dirs_index)?;
        if exclude_globset.is_match(&parent_dir_path) {
            continue; // skipping.
        }
        let dir_entries = match read_dir_sorted(&parent_dir_path) {
            Ok(entries) => entries,
            Err(err) => {
                log::error!("Cannot read dir {}: {err}", &parent_dir_path.display());
                continue;
            }
        };
        for entry in dir_entries {
            if exclude_globset.is_match(&entry.path()) {
                continue; // skipping.
            }
            let path = entry.path();
            let file_name = path.file_name().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "path has no filename")
            })?;
            let path_chunk = PathBuf::from(file_name);

            let kind = match entry.file_type()? {
                kind if kind.is_symlink() => FsEntryKind::Symlink,
                kind if kind.is_dir() => {
                    dir_id_counter += 1;
                    FsEntryKind::Dir {
                        id: FsEntryRef(dir_id_counter),
                    }
                }
                kind if kind.is_file() => FsEntryKind::File,
                _ => continue,
            };
            let fs_entry = FsEntry {
                parent_id: parent_dir_id,
                path_chunk: path_chunk,
                kind: kind,
            };
            if let FsEntryKind::Dir { id: dir_id } = &fs_entry.kind {
                dir_queue.push_back(*dir_id);
                dirs_index.insert(*dir_id, fs_entry);
            } else {
                files_index.insert(fs_entry);
            }
        }
    }
    Ok({
        FsEntriesIndex {
            hostname: hostname::get()?.into_string().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "hostname is not valid UTF-8")
            })?,
            dirs_index,
            files_index,
        }
    })
}
