use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    io,
    path::PathBuf,
};

/// A reference to a `FsEntry` of kind `FsEntryKind::Dir` in `FsEntriesIndex`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FsEntryRef(pub(super) u64);

impl FsEntryRef {
    pub fn new(id: u64) -> Self {
        Self(id)
    }

    pub fn is_some(self) -> bool {
        self.0 > 0
    }

    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

/// The type of FS entry (folder, file, symlink).
#[derive(Eq, Hash, PartialEq, Debug, Clone)]
pub enum FsEntryKind {
    /// A regular file.
    File,
    /// A directory.
    Dir { id: FsEntryRef },
    /// A symlink.
    Symlink, // TODO: { target_path: PathBuf },
    /// Any other special file.
    Other,
}

/// Represents an item in the FileSystem (directory, file, or symlink).
#[derive(Eq, Hash, PartialEq, Debug)]
pub struct FsEntry {
    /// The reference (`FsEntryRef`) of the directory within the `FsEntriesIndex` where this item is contained.
    pub parent_id: FsEntryRef,
    /// The name of this item.
    ///
    /// E.g. If this item's path is a path "/a/foo/bar", this is just "bar". Same if it was a directory.
    pub path_chunk: PathBuf,
    /// The type of entry.
    pub kind: FsEntryKind,
}

impl FsEntry {
    /// Guaranteed to work for dirs. Yields error for other entry types.
    pub(super) fn _get_dir_id(&self) -> io::Result<FsEntryRef> {
        match &self.kind {
            FsEntryKind::Dir { id } => Ok(*id),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "expected a directory",
                ));
            }
        }
    }

    /// Returns the actual path of this item.
    ///
    /// This requires following the chain of `parent_id` references to build the full path.
    pub(super) fn path(&self, dirs_index: &HashMap<FsEntryRef, FsEntry>) -> io::Result<PathBuf> {
        let mut chunks = Vec::<&PathBuf>::new();
        let mut entry = self;
        while entry.parent_id.is_some() {
            chunks.push(&entry.path_chunk);
            entry = dirs_index.get(&entry.parent_id).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "Could not compose path!")
            })?;
        }

        let mut path = entry.path_chunk.clone();
        for chunk in chunks.iter().rev() {
            path.push(chunk);
        }

        Ok(path)
    }
}

/// Queryable index that contains all files and folders resulting from a filesystem [`super::scan::scan`].
///
/// This can be queried, saved and written to disk for future use, and
/// even merged with indices from other scans and other machines,
/// while relocating them to provide a view that would be consistent
/// with a local scanning of entire remote machines as viewed from a
/// machine.
#[derive(Debug)]
pub struct FsEntriesIndex {
    /// The name of the machine where this scanning was done.
    ///
    /// This is relevant to `merge` indices across machines and relocate entries.
    pub hostname: String,
    /// All `FsEntry` objects of type `FsEntryKind::Dir`.
    pub dirs_index: HashMap<FsEntryRef, FsEntry>,
    /// All `FsEntry` objects of file types (files and symlinks).
    pub files_index: HashSet<FsEntry>,
}

impl FsEntriesIndex {
    pub(super) fn new_id(&self) -> u64 {
        self.dirs_index.keys().map(|id| id.0).max().unwrap_or(0) + 1u64
    }

    pub fn path(&self, entry: &FsEntry) -> io::Result<PathBuf> {
        Ok(entry.path(&self.dirs_index)?)
    }

    #[allow(dead_code)]
    pub(super) fn dir_paths(&self) -> io::Result<HashMap<FsEntryRef, PathBuf>> {
        self.dirs_index
            .iter()
            .map(|(id, entry)| Ok((*id, self.path(entry)?)))
            .collect()
    }

    pub(super) fn inverse_dir_paths(&self) -> io::Result<HashMap<PathBuf, FsEntryRef>> {
        self.dirs_index
            .iter()
            .map(|(id, entry)| Ok((self.path(entry)?, *id)))
            .collect()
    }

    pub fn get_file_paths_with_file_name(&self, filename: &OsStr) -> io::Result<Vec<PathBuf>> {
        let mut entries = Vec::<PathBuf>::new();
        for entry in self.files_index.iter() {
            if entry.path_chunk.file_name() == Some(filename) {
                entries.push(self.path(entry)?);
            }
        }
        entries.sort();
        Ok(entries)
    }
}
