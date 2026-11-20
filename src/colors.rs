mod colors {}

pub use colored::Colorize;
use std::io;
pub use std::io::IsTerminal;

pub fn bold(s: &str) -> String {
    if io::stdout().is_terminal() {
        s.bold().to_string()
    } else {
        s.to_string()
    }
}
