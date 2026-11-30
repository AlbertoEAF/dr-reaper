#![allow(unused)]

use serde::Deserialize;
use std::{
    fs::File,
    io::{self, BufReader},
    path::{Path, PathBuf},
};

#[derive(Debug, Deserialize)]
pub struct FsEntriesRemappings {
    host_pairs: Vec<HostPairMappings>,
}

#[derive(Debug, Deserialize)]
pub struct HostPairMappings {
    pub(super) from: String,
    pub(super) to: String,
    pub(super) remaps: PathRemappings,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(transparent)]
pub struct PathRemappings {
    remaps: Vec<PathRemapping>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct PathRemapping {
    pub(super) from: PathBuf,
    pub(super) to: PathBuf,
}

impl FsEntriesRemappings {
    pub fn read_from_yaml(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        serde_yaml_ng::from_reader(BufReader::new(file))
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
    }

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
    pub fn remapped(&self, path: &Path) -> io::Result<Option<PathBuf>> {
        for entry in &self.remaps {
            if path.starts_with(&entry.from) {
                let suffix = path
                    .strip_prefix(&entry.from)
                    .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;
                let mut new_path = entry.to.clone();
                new_path.push(&suffix);
                return Ok(Some(new_path));
            }
        }
        Ok(None)
    }
}
