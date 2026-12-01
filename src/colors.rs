//! Simple wrappers to provide a better API for colored terminal output.

mod colors {}

pub use colored::Colorize;
use std::io;
pub use std::io::IsTerminal;

/// Present the string in bold, if inside a terminal.
pub fn bold(s: &str) -> String {
    if io::stdout().is_terminal() {
        s.bold().to_string()
    } else {
        s.to_string()
    }
}
