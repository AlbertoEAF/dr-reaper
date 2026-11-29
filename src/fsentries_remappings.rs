mod fsentries_remappings {}

use serde::Deserialize;
use std::{
    fs::File,
    io::{self, BufReader},
    path::{Path, PathBuf},
};

#[derive(Debug, Deserialize)]
pub struct FsEntriesRemappings {
    pub host_pairs: Vec<HostPair>,
}

#[derive(Debug, Deserialize)]
pub struct HostPair {
    pub from: String,
    pub to: String,
    pub remaps: Vec<PathRemapping>,
}

#[derive(Debug, Deserialize)]
pub struct PathRemapping {
    pub from: PathBuf,
    pub to: PathBuf,
}

impl FsEntriesRemappings {
    pub fn read_yaml(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        serde_yaml_ng::from_reader(BufReader::new(file))
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
    }
}
