//! Remap .fsentries entries from one machine to the next with
//! user-chosen path remapping. This allows viewing of multiple
//! indices gathered locally on each machine on a network, and then
//! merging them onto a single local index visible from one of those
//! machines that has network mounts of the others. That is much
//! faster than remotely scanning those network mounts.

use serde::Deserialize;
use std::{
    fs::File,
    io::{self, BufReader},
    path::{Path, PathBuf},
};

/// Holds all user-chosen remapping rules of multiple
/// [`crate::fsentries::FsEntriesIndex`] indices' paths across any
/// number of machine pairs in a network.
///
/// This allows merging multiple remote indices onto a single one as
/// if it had been captured from a single machine and a scan conducted
/// of it and its network mounts, but much faster.
#[derive(Debug, Deserialize)]
pub struct FsEntriesRemappings {
    host_pairs: Vec<HostPairMappings>,
}

/// Holds all path remapping rules from one  machine to the other.
#[derive(Debug, Deserialize)]
pub struct HostPairMappings {
    /// Source machine hostname where the index was locally created
    /// through a [`super::scan::scan`].
    pub(super) from: String,
    /// Target machine hostname where the index was locally created
    /// through a [`super::scan::scan`].
    pub(super) to: String,
    /// Remapping path rules when porting paths from local paths in
    /// machine `from`'s [`super::FsEntriesIndex`] to paths that would
    /// be visible instead under machine `to` through network mounts.
    pub(super) remaps: PathRemappings,
}

/// List of path mappings.
#[derive(Debug, Deserialize, Clone)]
#[serde(transparent)]
pub struct PathRemappings {
    remaps: Vec<PathRemapping>,
}

/// A single path remapping.
#[derive(Debug, Deserialize, Clone)]
pub struct PathRemapping {
    /// Source path.
    pub(super) from: PathBuf,
    /// Target path.
    pub(super) to: PathBuf,
}

impl FsEntriesRemappings {
    /// Parses [`FsEntriesRemappings`] from a .yaml configuration file.
    pub fn read_from_yaml(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        serde_yaml_ng::from_reader(BufReader::new(file))
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
    }

    /// Returns the remappings applicable between two machines. If
    /// none, an empty but valid one is returned to simplify usage.
    pub fn find_host_pair(&self, from: &str, to: &str) -> PathRemappings {
        for entry in &self.host_pairs {
            if entry.from == from && entry.to == to {
                return entry.remaps.clone();
            }
        }
        PathRemappings { remaps: Vec::new() }
    }
}

impl PathRemappings {
    /// Returns a [`PathBuf`] after remapping.
    ///
    /// Result is present if remapping occurred. If not, [`None`] is
    /// returned instead.
    pub fn remapped(&self, path: &Path) -> Option<PathBuf> {
        for entry in &self.remaps {
            if path.starts_with(&entry.from) {
                let suffix = path
                    .strip_prefix(&entry.from)
                    .expect("Should not fail. Starts_with was checked before.");
                let mut new_path = entry.to.clone();
                new_path.push(&suffix);
                return Some(new_path);
            }
        }
        None
    }
}
