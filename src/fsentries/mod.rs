//! Scan filesystem and present an efficient in-memory
//! `FsEntriesIndex` for querying files and folders.  This compact
//! representation can be written/read from disk for future use.

mod format;
mod index_remappings;
pub mod merge;
mod model;
mod scan;

pub use index_remappings::FsEntriesRemappings;
pub use model::{FsEntriesIndex, FsEntry, FsEntryKind, FsEntryRef};
pub use scan::scan;
