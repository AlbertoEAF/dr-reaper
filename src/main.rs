use std::{env, fmt, fs, io, io::Write, path::Path, time::SystemTime};

enum FsFileType {
    Symlink,
    Dir,
    File,
    Other,
}

impl fmt::Display for FsFileType {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let s = match self {
            FsFileType::Symlink => "S",
            FsFileType::Dir => "D",
            FsFileType::File => "F",
            FsFileType::Other => "O",
        };
        write!(f, "{}", s)
    }
}

fn parse_file_type(ft: fs::FileType) -> FsFileType {
    match ft {
        ft if ft.is_symlink() => FsFileType::Symlink,
        ft if ft.is_dir() => FsFileType::Dir,
        ft if ft.is_file() => FsFileType::File,
        _ => FsFileType::Other,
    }
}

fn visit(path: &Path, out: &mut fs::File) {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta, // Reports the link itself, without following symlinks.
        Err(error) => {
            eprintln!("ERROR {}: {error}", path.display());
            return;
        }
    };

    let kind = parse_file_type(meta.file_type());

    writeln!(out, "{kind} {} | size={} bytes", path.display(), meta.len()).unwrap();

    if let FsFileType::Symlink = kind {
        match fs::read_link(path) {
            Ok(target) => print!(" => {}", target.display()),
            Err(error) => print!(" => <error: {error}>"),
        }
    }

    // Recurse into real directories only; don't traverse symlinks.
    if meta.is_dir() {
        let entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(error) => {
                eprintln!("ERROR reading {}: {error}", path.display());
                return;
            }
        };

        for entry in entries {
            match entry {
                Ok(entry) => visit(&entry.path(), out),
                Err(error) => eprintln!("ERROR reading entry in {}: {error}", path.display()),
            }
        }
    }
}

fn main() {
    let mut args = env::args_os();
    let program = args.next().unwrap_or_default();

    let mut file = fs::File::create("/home/alberto/code/reaper-scanner.log").unwrap();

    let Some(root) = args.next() else {
        eprintln!("Usage: {} <path>", Path::new(&program).display());
        std::process::exit(2);
    };

    if args.next().is_some() {
        eprintln!("Usage: {} <path>", Path::new(&program).display());
        std::process::exit(2);
    }

    visit(Path::new(&root), &mut file);
}
