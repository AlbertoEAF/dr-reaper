use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::PathBuf,
};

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

#[derive(Eq, Hash, PartialEq, Debug, Clone)]
#[allow(dead_code)]
pub enum FsEntryKind {
    File,
    Dir { id: FsEntryRef },
    Symlink, // TODO: { target_path: PathBuf },
    Other,
}

#[derive(Eq, Hash, PartialEq, Debug)]
#[allow(dead_code)]
pub struct FsEntry {
    pub(super) parent_id: FsEntryRef,
    pub(super) path_chunk: PathBuf,
    pub(super) kind: FsEntryKind,
}

impl FsEntry {
    /// Only safe for dirs. Aborts otherwise.
    #[allow(dead_code)]
    pub(super) fn _get_dir_id(&self) -> io::Result<FsEntryRef> {
        match &self.kind {
            FsEntryKind::Dir { id } => Ok(*id),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "expected a directory",
                ))
            }
        }
    }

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

pub trait FsEntries {
    fn path(&self, entry: &FsEntry) -> io::Result<PathBuf>;
}

#[derive(Debug)]
#[allow(dead_code)]
pub struct FsEntriesIndex {
    pub hostname: String,
    pub dirs_index: HashMap<FsEntryRef, FsEntry>,
    pub files_index: HashSet<FsEntry>,
}

impl FsEntriesIndex {
    pub(super) fn new_id(&self) -> u64 {
        self.dirs_index.keys().map(|id| id.0).max().unwrap_or(0) + 1u64
    }

    pub(super) fn new_ref(&self) -> FsEntryRef {
        FsEntryRef(self.new_id())
    }

    pub(super) fn path(&self, entry: &FsEntry) -> io::Result<PathBuf> {
        Ok(entry.path(&self.dirs_index)?)
    }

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
}
