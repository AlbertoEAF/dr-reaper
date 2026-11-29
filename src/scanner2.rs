mod scanner2 {}

use globset::GlobSet;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fmt::Display,
    fs::{self, File},
    io::Error,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    str::FromStr,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FsEntryRef(u64);

impl FsEntryRef {
    pub fn new(id: u64) -> Self {
        Self(id)
    }

    pub fn has(self) -> bool {
        self.0 > 0
    }
}

#[derive(Eq, Hash, PartialEq)]
#[allow(dead_code)]
pub struct FsEntry {
    parent_id: FsEntryRef,
    path_chunk: PathBuf,
    kind: FsEntryKind,
}

impl FsEntry {
    /// Only safe for dirs. Aborts otherwise.
    #[allow(dead_code)]
    fn _get_dir_id(&self) -> io::Result<FsEntryRef> {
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

    fn path(&self, dirs_index: &HashMap<FsEntryRef, FsEntry>) -> io::Result<PathBuf> {
        let mut chunks = Vec::<&PathBuf>::new();
        let mut entry = self;
        while entry.parent_id.has() {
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

#[derive(Eq, Hash, PartialEq)]
#[allow(dead_code)]
pub enum FsEntryKind {
    File,
    Dir { id: FsEntryRef },
    Symlink, // TODO: { target_path: PathBuf },
    Other,
}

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

#[allow(dead_code)]
pub struct FsEntriesIndex {
    pub hostname: String,
    pub dirs_index: HashMap<FsEntryRef, FsEntry>,
    pub files_index: HashSet<FsEntry>,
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

impl FsEntriesIndex {
    pub fn write_to_file(&self, path: &Path) -> io::Result<()> {
        let mut fs_entries_file = io::BufWriter::new(File::create(&path)?);

        writeln!(fs_entries_file, "hostname:{}", self.hostname.clone())?;

        // Output sorted dirs
        let mut dirs: Vec<_> = self.dirs_index.iter().collect();
        dirs.sort_by_key(|(id, _entry)| (**id).0);

        for (id, entry) in dirs {
            writeln!(
                fs_entries_file,
                "D\0{}\0{}\0{}\0",
                id.0,
                entry.parent_id.0,
                entry.path_chunk.to_str().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("path is not valid UTF-8: {}", path.display()),
                    )
                })?
            )?;
        }

        let mut files: Vec<_> = self.files_index.iter().collect();
        files.sort_by(|a, b| {
            a.parent_id
                .0
                .cmp(&b.parent_id.0)
                .then_with(|| a.path_chunk.cmp(&b.path_chunk))
        });

        for entry in files {
            writeln!(
                fs_entries_file,
                "{}\0{}\0{}\0",
                match &entry.kind {
                    FsEntryKind::File => "F",
                    FsEntryKind::Symlink => "S",
                    _ => continue,
                },
                entry.parent_id.0,
                entry.path_chunk.to_str().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("path is not valid UTF-8: {}", path.display()),
                    )
                })?
            )?;
        }

        fs_entries_file.flush()?;
        Ok(())
    }
}

fn read_until_nul<'a>(
    reader: &mut impl BufRead,
    buf: &'a mut Vec<u8>,
) -> io::Result<Option<&'a str>> {
    buf.clear();
    let n = reader.read_until(b'\0', buf)?;

    if n == 0 {
        return Ok(None);
    }

    if buf.last() == Some(&b'\0') {
        buf.pop();
    }

    let text = str::from_utf8(buf).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(Some(text))
}

fn parse_value<T>(text: &str) -> io::Result<T>
where
    T: FromStr,
    T::Err: Display,
{
    text.parse::<T>()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))
}

fn read_value<'a, T>(reader: &mut impl BufRead, buf: &'a mut Vec<u8>) -> io::Result<T>
where
    T: FromStr,
    T::Err: Display,
{
    let text = read_until_nul(reader, buf)?;
    match text {
        Some(text) => parse_value::<T>(text),
        None => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "fsentries file ended prematurely",
        )),
    }
}

fn parse_fsentries_hostname_header(header: String) -> io::Result<String> {
    let parts: Vec<&str> = header.trim().split(':').collect();
    if parts.len() != 2 || parts[0] != "hostname" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid hostname header",
        ));
    }
    Ok(parts[1].to_owned())
}

pub fn read_fs_entries_from_file(path: &Path) -> io::Result<FsEntriesIndex> {
    let mut dirs_index = HashMap::<FsEntryRef, FsEntry>::new();
    let mut files_index = HashSet::<FsEntry>::new();
    let mut reader = BufReader::new(File::open(path)?);
    let mut buf = Vec::new();

    {
        let mut magic_file_line = String::new();
        reader.read_line(&mut magic_file_line)?;
        if magic_file_line.trim() != "FSENTRIES v1" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("'{}' is not a valid fsentries file", path.display()),
            ));
        }
    }

    let mut hostname_header = String::new();
    reader.read_line(&mut hostname_header)?;
    let hostname = parse_fsentries_hostname_header(hostname_header)?;

    while let Some(text_kind_letter) = read_until_nul(&mut reader, &mut buf)? {
        let entry: FsEntry = match text_kind_letter {
            "D" => {
                let id = FsEntryRef(read_value::<u64>(&mut reader, &mut buf)?);

                let parent_id = FsEntryRef(read_value::<u64>(&mut reader, &mut buf)?);
                let path_chunk = PathBuf::from(read_value::<String>(&mut reader, &mut buf)?);

                FsEntry {
                    parent_id,
                    path_chunk,
                    kind: FsEntryKind::Dir { id },
                }
            }
            "F" => {
                let parent_id = FsEntryRef(read_value::<u64>(&mut reader, &mut buf)?);
                let path_chunk = PathBuf::from(read_value::<String>(&mut reader, &mut buf)?);

                FsEntry {
                    parent_id,
                    path_chunk,
                    kind: FsEntryKind::File,
                }
            }
            "S" => {
                let parent_id = FsEntryRef(read_value::<u64>(&mut reader, &mut buf)?);
                let path_chunk = PathBuf::from(read_value::<String>(&mut reader, &mut buf)?);

                FsEntry {
                    parent_id,
                    path_chunk,
                    kind: FsEntryKind::Symlink,
                }
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "unexpected payload at start of .fsentry line",
                ));
            }
        };

        buf.clear();
        if reader.read_until(b'\n', &mut buf)? != 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected payload at end of .fsentry line",
            ));
        }

        match &entry.kind {
            FsEntryKind::Dir { id } => {
                dirs_index.insert(*id, entry);
            }
            FsEntryKind::File | FsEntryKind::Symlink => {
                files_index.insert(entry);
            }
            FsEntryKind::Other => {}
        }

        buf.clear();
    }

    Ok(FsEntriesIndex {
        hostname,
        dirs_index,
        files_index,
    })
}
