//! JSON files that a crash or a power cut leaves either in the old or in the new version.

use crate::log;
use serde::Serialize;
use std::fs::{self, File};
use std::hash::BuildHasher;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The same path with something added at its end.
pub fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    name.into()
}

/// Letters and digits that nobody had before: twelve of them.
pub fn new_id() -> String {
    // Its keys come from the random numbers of Windows, and no two of them are the same.
    let keys = std::hash::RandomState::new();
    let number = keys.hash_one((SystemTime::now(), std::process::id()));
    format!("{:012x}", number >> 16)
}

/// Writes a new file, waits until it is on the disk, and swaps it in. Returns where the version before it is now, if there was one:
/// at `old` or at a similar place.
pub fn save(path: &Path, value: &impl Serialize, old: &Path) -> io::Result<Option<PathBuf>> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = beside(path, ".tmp");
    write(File::create(&new)?, value)?;
    if !path.exists() {
        return fs::rename(new, path).map(|()| None);
    }

    let mut old = old.to_owned();
    if remove(&old).is_err() {
        old = beside(&old, &format!(".{}", new_id()));
    }
    // A second name for the same file. A drive that knows none (FAT) gets a copy.
    fs::hard_link(path, &old).or_else(|_| fs::copy(path, &old).map(|_| ()))?;
    if let Err(error) = fs::rename(new, path) {
        if let Err(error) = remove(&old) {
            log::warn(format_args!("Could not delete {}: {error}", old.display()));
        }
        return Err(error);
    }
    Ok(Some(old))
}

/// Gives a file another name, or a similar one if something is there that cannot be replaced.
pub fn set_aside(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to).or_else(|_| fs::rename(from, beside(to, &format!(".{}", new_id()))))
}

/// For a folder the user picked, where a ".bak" has no place.
pub fn export(path: &Path, value: &impl Serialize) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = beside(path, &format!(".{}.tmp", new_id()));
    let result = File::create_new(&new)
        .and_then(|file| write(file, value))
        .and_then(|()| fs::rename(&new, path));
    if result.is_err()
        && let Err(error) = remove(&new)
    {
        log::warn(format_args!("Could not delete {}: {error}", new.display()));
    }
    result
}

fn write(mut file: File, value: &impl Serialize) -> io::Result<()> {
    file.write_all(&serde_json::to_vec_pretty(value)?)?;
    file.sync_all()
}

/// That there is none is fine.
fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
