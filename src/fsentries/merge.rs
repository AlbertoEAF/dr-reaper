use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use super::FsEntriesRemappings;
use super::{FsEntriesIndex, FsEntry, FsEntryKind, FsEntryRef};

use crate::colors::bold;

struct CachedFsIndex {
    index: FsEntriesIndex,
    inverse_dir_index: HashMap<PathBuf, FsEntryRef>,
    next_id: u64,
}

impl CachedFsIndex {
    fn new(index: FsEntriesIndex) -> io::Result<Self> {
        let inverse_dir_index = index.inverse_dir_paths()?;
        let next_id = index.new_id();
        Ok(Self {
            index,
            inverse_dir_index,
            next_id,
        })
    }

    fn into_inner(self) -> FsEntriesIndex {
        self.index
    }

    fn add_dir(&mut self, parent_id: FsEntryRef, path_chunk: &Path) -> io::Result<FsEntryRef> {
        let id = FsEntryRef(self.next_id);
        let dir_entry = FsEntry {
            parent_id,
            path_chunk: path_chunk.to_path_buf(),
            kind: FsEntryKind::Dir { id: id },
        };

        let full_path = self.index.path(&dir_entry)?;
        self.index.dirs_index.insert(id, dir_entry);
        self.next_id += 1;
        self.inverse_dir_index.insert(full_path, id);
        Ok(id)
    }

    fn find_dir_longest_partial_match(&self, path: &Path) -> Option<&FsEntry> {
        let mut search_path = path.to_path_buf();
        loop {
            if let Some(lookup_id) = self.inverse_dir_index.get(&search_path) {
                return Some(self.index.dirs_index.get(lookup_id)?);
            }
            if !search_path.pop() {
                break;
            };
        }
        None
    }

    fn find_or_create_dir_id(&mut self, path: &Path) -> io::Result<FsEntryRef> {
        let longest_partial_match = self.find_dir_longest_partial_match(path);

        let mut dir_id: FsEntryRef;
        let missing_path_suffix: PathBuf;
        if longest_partial_match.is_some() {
            dir_id = longest_partial_match.unwrap()._get_dir_id()?;
            let match_dir_path = self.index.path(longest_partial_match.unwrap())?;
            log::debug!(
                "find_or_create_dir_id: Found partial match dir D{} '{}'",
                dir_id.0,
                match_dir_path.display()
            );
            missing_path_suffix = path
                .strip_prefix(&match_dir_path)
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?
                .to_path_buf()
        } else {
            log::debug!("find_or_create_dir_id: No matching dir found!");
            dir_id = FsEntryRef(0);
            missing_path_suffix = path.to_path_buf();
        }

        let missing_components = missing_path_suffix.components();

        let mut path_chunk = PathBuf::new();
        for component in missing_components {
            match component {
                Component::Normal(_) | Component::RootDir => path_chunk.push(component),
                Component::CurDir | Component::Prefix(_) | Component::ParentDir => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("Cannot add to dir index any paths with {:?}", component),
                    ));
                }
            }

            let parent_dir_id = dir_id;
            dir_id = self.add_dir(parent_dir_id, path_chunk.as_path())?;
            log::debug!(
                "find_or_create_dir_id: Added dir D{} with path_chunk='{}' under D{}",
                dir_id.0,
                path_chunk.display(),
                parent_dir_id.0
            );
            path_chunk.clear();
        }

        Ok(dir_id)
    }
}

pub fn merge_index_files(
    inputs: &Vec<PathBuf>,
    remappings: &FsEntriesRemappings,
) -> io::Result<FsEntriesIndex> {
    let mut index = CachedFsIndex::new(FsEntriesIndex::read_from_file(&inputs[0])?)?;
    for other_path in &inputs[1..] {
        let other = FsEntriesIndex::read_from_file(other_path)?;

        let start = std::time::Instant::now();
        log::info!("Merging...");
        merge(&mut index, other, remappings)?;
        log::info!("Merged in {:.2?}", start.elapsed());
    }
    Ok(index.into_inner())
}

fn merge(
    index: &mut CachedFsIndex,
    other: FsEntriesIndex,
    remappings: &FsEntriesRemappings,
) -> io::Result<()> {
    let remappings = remappings.find_host_pair(&other.hostname, &index.index.hostname);

    let mut id_remappings = HashMap::<FsEntryRef, FsEntryRef>::new();

    for (dir_ref, dir_entry) in other.dirs_index.iter() {
        let dir_path = other.path(&dir_entry)?;

        let (target_path, was_path_remapped) = match remappings.remapped(&dir_path)? {
            Some(mapped_path) => (mapped_path, true),
            None => (dir_path.clone(), false),
        };
        let remapped_dir_ref = index.find_or_create_dir_id(&target_path)?;
        if remapped_dir_ref != *dir_ref {
            log::debug!(
                "merge: Remapped dir D{} '{}' -> D{} {}",
                dir_ref.0,
                dir_path.display(),
                remapped_dir_ref.0,
                if was_path_remapped {
                    target_path.display()
                } else {
                    Path::new("").display()
                }
            );
            id_remappings.insert(*dir_ref, remapped_dir_ref);
        } else if was_path_remapped {
            log::debug!(
                "merge: Remapped dir D{} from '{}' -> '{}'",
                dir_ref.0,
                dir_path.display(),
                target_path.display()
            );
        }
    }

    for mut file in other.files_index {
        file.parent_id = *id_remappings
            .get(&file.parent_id)
            .unwrap_or(&file.parent_id);
        index.index.files_index.insert(file);
    }

    Ok(())
}
