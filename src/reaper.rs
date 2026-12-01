//! Read and parse reaper projects in detail.
//! Implemented internally with the library `rpp_parser`, it adds some
//! niceties on top as well as stronger types.

mod reaper {
    pub use rpp_parser::parser::parse_element;
    pub use rpp_parser::parser::Child;
    pub use rpp_parser::parser::Element;
}

use crate::colors::bold;
use std::path::PathBuf;
use std::{
    fmt::Display,
    fs, io,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

#[derive(Debug)]
pub struct ReaperItem {
    pub name: String,
    pub source_path: PathBuf,
}

#[derive(Debug)]
pub struct ReaperTrack {
    pub name: String,
    pub items: Vec<ReaperItem>,
}

#[derive(Debug)]
pub struct ReaperProject {
    pub name: String,
    pub path: PathBuf,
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

fn is_element_tagged<'a>(
    child: &'a reaper::Child<'a>,
    tag: &str,
) -> Option<&'a reaper::Element<'a>> {
    match child {
        reaper::Child::Element(element) if element.tag == tag => Some(element),
        _ => None,
    }
}

fn find_reaper_line_tagged(children: &[reaper::Child], tag: &str) -> Option<String> {
    children.iter().find_map(|c| match c {
        reaper::Child::Line(line) if line.first() == Some(&tag) => {
            line.get(1).copied().map(str::to_owned)
        }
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

fn dev_dump_and_diff_failed_rpp_file(path: &Path, filtered: &str, parse_error: &impl Display) -> ! {
    eprintln!("ERROR parsing project file: {parse_error}");
    let myrpf = std::path::Path::new("/tmp/reaper-missing-files-finder.myrpf");
    eprintln!(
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

pub fn parse_reaper_project_media_files(path: &Path) -> ReaperProject {
    println!(
        "{}",
        bold(&format!("\n### Parsing .rpp {}", path.display()))
    );

    let text: String = fs::read_to_string(path).unwrap();
    let filtered: String = strip_useless_blocks(&text);
    let project = match reaper::parse_element(&filtered) {
        Ok(project) => project,
        Err(parse_error) => dev_dump_and_diff_failed_rpp_file(path, &filtered, &parse_error),
    };
    println!(
        "{:?} {:?} {:?}",
        project.tag,
        project.attr,
        project.children.len()
    );

    let mut tracks = Vec::new();

    for child in &project.children {
        if let reaper::Child::Element(track) = child {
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

    ReaperProject {
        name: path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("Path has no valid UTF-8 file stem")
            .to_owned(),
        path: path.to_path_buf(),
        tracks: tracks,
    }
}
