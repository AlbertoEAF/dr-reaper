use std::{
    collections::{HashMap, HashSet},
    fmt::Display,
    fs::File,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    str::FromStr,
};

use super::{FsEntriesIndex, FsEntry, FsEntryKind, FsEntryRef};

impl FsEntriesIndex {
    pub fn write_to_file(&self, path: &Path) -> io::Result<()> {
        let mut fs_entries_file = io::BufWriter::new(File::create(&path)?);

        writeln!(fs_entries_file, "FSENTRIES v1")?;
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

fn read_until_sep<'a>(
    reader: &mut impl BufRead,
    buf: &'a mut Vec<u8>,
    sep: u8,
) -> io::Result<Option<&'a str>> {
    buf.clear();
    let n = reader.read_until(sep, buf)?;

    if n == 0 {
        return Ok(None);
    }

    if buf.last() == Some(&sep) {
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

fn read_value<'a, T>(reader: &mut impl BufRead, buf: &'a mut Vec<u8>, sep: u8) -> io::Result<T>
where
    T: FromStr,
    T::Err: Display,
{
    let text = read_until_sep(reader, buf, sep)?;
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

impl FsEntriesIndex {
    pub fn read_from_file(path: &Path) -> io::Result<FsEntriesIndex> {
        log::info!("Reading fsentries from '{}'", path.display());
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

        let sep = b'\0';

        while let Some(text_kind_letter) = read_until_sep(&mut reader, &mut buf, sep)? {
            let entry: FsEntry = match text_kind_letter {
                "D" => {
                    let id = FsEntryRef(read_value::<u64>(&mut reader, &mut buf, sep)?);

                    let parent_id = FsEntryRef(read_value::<u64>(&mut reader, &mut buf, sep)?);
                    let path_chunk =
                        PathBuf::from(read_value::<String>(&mut reader, &mut buf, sep)?);

                    FsEntry {
                        parent_id,
                        path_chunk,
                        kind: FsEntryKind::Dir { id },
                    }
                }
                "F" => {
                    let parent_id = FsEntryRef(read_value::<u64>(&mut reader, &mut buf, sep)?);
                    let path_chunk =
                        PathBuf::from(read_value::<String>(&mut reader, &mut buf, sep)?);

                    FsEntry {
                        parent_id,
                        path_chunk,
                        kind: FsEntryKind::File,
                    }
                }
                "S" => {
                    let parent_id = FsEntryRef(read_value::<u64>(&mut reader, &mut buf, sep)?);
                    let path_chunk =
                        PathBuf::from(read_value::<String>(&mut reader, &mut buf, sep)?);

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
}
