//! Read and parse reaper projects in detail.
//! Implemented internally with the library `rpp_parser`, it adds some
//! niceties on top as well as stronger types.

use crate::colors::bold;
use rpp_parser::parser::{parse_element, Child, Element};
use std::ffi::OsStr;
use std::path::PathBuf;
use std::{
    fmt::Display,
    fs, io,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

/// [`ReaperTrack`] item. Usually media item.
#[derive(Debug)]
pub struct ReaperItem {
    pub name: String,
    pub source_path: PathBuf,
    pub is_win_path_format: bool,
}

impl ReaperItem {
    pub fn get_media_filename(&self) -> &OsStr {
        self.source_path
            .file_name()
            .expect("Reaper item source filename is always defined.")
    }
}

/// [`ReaperProject`] track.
#[derive(Debug)]
pub struct ReaperTrack {
    pub name: String,
    pub items: Vec<ReaperItem>,
}

/// Wrapper of a parsed Reaper project (.rpp).
#[derive(Debug)]
pub struct ReaperProject {
    /// Reaper project name.
    pub name: String,
    /// Path of the .rpp file.
    pub path: PathBuf,
    /// Tracks in the project.
    pub tracks: Vec<ReaperTrack>,
}

impl ReaperProject {
    pub fn get_item_media_path(&self, item: &ReaperItem) -> PathBuf {
        let project_dir = self
            .path
            .parent()
            .expect("BUG: Reaper project must have parent directory.");
        project_dir.join(&item.source_path)
    }
}

/// Whether a given [`Element`] bears a given tag.
fn is_element_tagged<'a>(child: &'a Child<'a>, tag: &str) -> Option<&'a Element<'a>> {
    match child {
        Child::Element(element) if element.tag == tag => Some(element),
        _ => None,
    }
}

/// Finds the line with a gievn tag, and if it finds it returns the String at position 1 out of an array of possibly more strings.
fn find_reaper_line_tagged(children: &[Child], tag: &str) -> Option<String> {
    children.iter().find_map(|c| match c {
        Child::Line(line) if line.first() == Some(&tag) => line.get(1).copied().map(str::to_owned),
        _ => None,
    })
}

/// Makes things faster and skips the bug in parsing extensions in rpp-parser e.g. with mcu_klinke
fn strip_useless_blocks(text: &str) -> String {
    let mut skip_depth = 0;

    text.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if skip_depth == 0 {
                if trimmed == "<EXTENSIONS"
                    || trimmed.starts_with("<VST ")
                    || trimmed.starts_with("<SOURCE MIDI")
                {
                    skip_depth = 1;
                    return None;
                }
            } else {
                if trimmed == ">" {
                    skip_depth -= 1;
                } else if trimmed.starts_with("<") {
                    skip_depth += 1;
                }
                return None;
            }

            Some(line)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// For dev. Opens a diff between two .rpp files.
fn dev_dump_and_diff_failed_rpp_file(path: &Path, filtered: &str, parse_error: &impl Display) -> ! {
    log::error!("Error parsing project file: {parse_error}");
    let myrpf = std::path::Path::new("/tmp/reaper-missing-files-finder.myrpf");
    log::error!(
        "Creating diagnostic file at {} and launching comparison",
        myrpf.display()
    );

    let mut file = fs::File::create(myrpf).unwrap();
    file.write_all(filtered.as_bytes()).unwrap();
    drop(file); // Ensure the file is closed before launching the comparison.

    match Command::new("bcompare")
        .arg(path)
        .arg(myrpf)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(_child) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // diff exits with status 1 when files differ; that's normal.
            Command::new("diff")
                .arg("-u")
                .arg(path)
                .arg(myrpf)
                .status()
                .expect("Could not launch diff");
        }
        Err(e) => panic!("Could not launch bcompare: {e}"),
    }

    panic!("Could not parse project: {parse_error}");
}

/// Parses an .rpp path into a [`ReaperProject`], with all its [`ReaperTrack`] and their media items [`ReaperItem`].
pub fn parse_reaper_project_media_files(path: &Path) -> io::Result<ReaperProject> {
    println!("{}", bold(&format!("\n# Parsing .rpp {}", path.display())));

    let text: String = fs::read_to_string(path)?;
    let filtered: String = strip_useless_blocks(&text);
    let project = match parse_element(&filtered) {
        Ok(project) => project,
        Err(parse_error) => dev_dump_and_diff_failed_rpp_file(path, &filtered, &parse_error),
    };
    log::debug!(
        "{:?} {:?} {:?}",
        project.tag,
        project.attr,
        project.children.len()
    );

    let mut tracks = Vec::new();

    for child in &project.children {
        if let Child::Element(track) = child {
            if track.tag == "TRACK" {
                let track_name = find_reaper_line_tagged(&track.children, "NAME")
                    .expect("Could not find track name!");

                let items = track
                    .children
                    .iter()
                    .filter_map(|child| is_element_tagged(child, "ITEM"))
                    .filter_map(|item| {
                        let item_name = find_reaper_line_tagged(&item.children, "NAME")?;

                        let source = item
                            .children
                            .iter()
                            .filter_map(|child| is_element_tagged(child, "SOURCE"))
                            .find_map(|src| find_reaper_line_tagged(&src.children, "FILE"))?;

                        Some(ReaperItem {
                            name: item_name,
                            source_path: PathBuf::from(source.replace('\\', "/")),
                            is_win_path_format: source.contains('\\'),
                        })
                    })
                    .collect();

                tracks.push(ReaperTrack {
                    name: track_name,
                    items: items,
                });
            }
        }
    }

    Ok(ReaperProject {
        name: path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("Path has no valid UTF-8 file stem")
            .to_owned(),
        path: path.to_path_buf(),
        tracks: tracks,
    })
}
