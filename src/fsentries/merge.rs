use std::collections::HashMap;
use std::io;
use std::path::PathBuf;

use super::FsEntriesRemappings;
use super::{FsEntriesIndex, FsEntry, FsEntryKind, FsEntryRef};

pub fn merge_index_files(
    inputs: &Vec<PathBuf>,
    remappings: &FsEntriesRemappings,
) -> io::Result<FsEntriesIndex> {
    let mut index = FsEntriesIndex::read_from_file(&inputs[0])?;
    let mut dir_index = index.dir_paths()?;
    for other_path in &inputs[1..] {
        let other = FsEntriesIndex::read_from_file(other_path)?;
        merge(&mut index, &mut dir_index, &other, remappings)?;
    }
    Ok(index)
}

fn merge(
    index: &mut FsEntriesIndex,
    dir_index: &mut HashMap<FsEntryRef, PathBuf>,
    other: &FsEntriesIndex,
    remappings: &FsEntriesRemappings,
) -> io::Result<()> {
    todo!();
}
