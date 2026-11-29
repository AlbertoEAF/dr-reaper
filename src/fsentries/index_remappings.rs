#![allow(unused)]

use serde::Deserialize;
use std::{
    fs::File,
    io::{self, BufReader},
    path::{Path, PathBuf},
};

#[derive(Debug, Deserialize)]
pub struct FsEntriesRemappings {
    pub(super) host_pairs: Vec<HostPair>,
}

#[derive(Debug, Deserialize)]
pub struct HostPair {
    pub(super) from: String,
    pub(super) to: String,
    pub(super) remaps: Vec<PathRemapping>,
}

#[derive(Debug, Deserialize)]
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
}
