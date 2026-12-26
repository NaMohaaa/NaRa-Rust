use super::pc_view::is_link;
use crate::discovery::is_cloud_only;
use nara_core::Cancellation;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_RECALL_ON_OPEN;

/// Links lead to something else, and what exists only in the cloud takes no room here.
fn is_elsewhere(details: &fs::Metadata) -> bool {
    is_link(details)
        || is_cloud_only(details)
        || details.file_attributes() & FILE_ATTRIBUTE_RECALL_ON_OPEN.0 != 0
}

/// Adds up a file or folder, and says whether that is all of it. It gives up after a while, because some folders hold millions of files.
pub fn measure(path: &str, limit: Duration, cancellation: &Cancellation) -> (u64, bool) {
    let Ok(details) = fs::metadata(path) else {
        return (0, false);
    };
    if details.is_file() {
        return (details.len(), true);
    }
    let start = Instant::now();
    let mut bytes: u64 = 0;
    let mut folders = vec![PathBuf::from(path)];
    while let Some(folder) = folders.pop() {
        if start.elapsed() >= limit {
            return (bytes, false);
        }
        // What may not be read is passed over.
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            if cancellation.is_cancelled() || start.elapsed() >= limit {
                return (bytes, false);
            }
            match entry.metadata() {
                Ok(details) if is_elsewhere(&details) => {}
                Ok(details) if details.is_dir() => folders.push(entry.path()),
                Ok(details) => bytes = bytes.saturating_add(details.len()),
                Err(_) => {}
            }
        }
    }
    (bytes, true)
}
