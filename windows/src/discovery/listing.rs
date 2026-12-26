use nara_core::chars;
use nara_core::discovery::Digest;
use nara_core::model::Moment;
use std::fs::{self, Metadata};
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_REPARSE_POINT,
};

pub const DEEPEST: usize = 8;

/// A file with what the listing of its folder says about it, which costs nothing more.
#[derive(Clone, Debug)]
pub struct Listed {
    pub path: String,
    pub size: u64,
    /// In steps of 100 nanoseconds, as Windows counts them.
    pub written: u64,
    pub created: u64,
    pub created_at: Option<Moment>,
}

/// Something in a folder. Junctions count as neither files nor folders: they lead out of it or in circles.
pub struct Entry {
    pub name: String,
    pub is_folder: bool,
    pub is_link: bool,
    pub details: Metadata,
}

/// What Windows says when a drive, a server or the way there has gone away in the middle of something.
const LOST: [i32; 15] = [
    21, 31, 51, 53, 55, 59, 64, 67, 121, 433, 1117, 1167, 1222, 1231, 1232,
];

/// Nothing for a folder that is missing or may not be read. Names that are no text cannot be started and are left out. An error means
/// that the drive or the server went away: what was there before must not count as gone.
pub fn entries(folder: &str) -> Result<Vec<Entry>, String> {
    let failure = |error: &io::Error| format!("Cannot list {folder}: {error}");
    let listing = match fs::read_dir(folder) {
        Ok(listing) => listing,
        Err(error) if error.raw_os_error().is_some_and(|e| LOST.contains(&e)) => {
            return Err(failure(&error));
        }
        Err(_) => return Ok(Vec::new()),
    };
    let mut entries = Vec::new();
    for entry in listing {
        // To be left at the first one: the same error would come again for ever.
        let entry = entry.map_err(|error| failure(&error))?;
        let (Ok(details), Ok(name)) = (entry.metadata(), entry.file_name().into_string()) else {
            continue;
        };
        entries.push(Entry {
            name,
            is_folder: has(&details, 0x10),
            is_link: has(&details, FILE_ATTRIBUTE_REPARSE_POINT.0),
            details,
        });
    }
    Ok(entries)
}

pub fn join(folder: &str, name: &str) -> String {
    format!(r"{}\{name}", folder.trim_end_matches('\\'))
}

fn has(details: &Metadata, attribute: u32) -> bool {
    details.file_attributes() & attribute != 0
}

/// Only in the cloud: whoever reads it downloads it.
pub fn is_cloud_only(details: &Metadata) -> bool {
    has(
        details,
        FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0,
    )
}

/// Files with one of the endings, in a fixed order. What the user or OneDrive has hidden counts too.
pub fn files(folder: &str, depth: usize, endings: &[&str]) -> Result<Vec<Listed>, String> {
    let mut found = Vec::new();
    collect(folder, depth, endings, &mut found)?;
    found.sort_by(|a, b| chars::compare(&a.path, &b.path));
    Ok(found)
}

/// Shortcuts to programs and to addresses.
pub fn shortcut_files(folder: &str, is_deep: bool) -> Vec<String> {
    let depth = if is_deep { usize::MAX } else { 0 };
    let found = files(folder, depth, &[".lnk", ".url"]).unwrap_or_default();
    found.into_iter().map(|file| file.path).collect()
}

fn collect(
    folder: &str,
    depth: usize,
    endings: &[&str],
    found: &mut Vec<Listed>,
) -> Result<(), String> {
    for entry in entries(folder)? {
        let path = join(folder, &entry.name);
        if entry.is_folder {
            if depth > 0 && !entry.is_link {
                collect(&path, depth - 1, endings, found)?;
            }
        } else if endings
            .iter()
            .any(|e| chars::ends_ignoring_case(&entry.name, e))
        {
            found.push(listed(path, &entry.details));
        }
    }
    Ok(())
}

pub fn listed(path: String, details: &Metadata) -> Listed {
    Listed {
        path,
        size: details.len(),
        written: details.last_write_time(),
        created: details.creation_time(),
        created_at: created(details),
    }
}

/// Drives that do not know it say 1980 or 1601.
pub fn created(details: &Metadata) -> Option<Moment> {
    let time = Moment::of_file(details.created().ok()?)?;
    (time.wall().year() > 1990).then_some(time)
}

pub fn created_at(path: &str) -> Option<Moment> {
    created(&fs::metadata(path).ok()?)
}

pub fn is_folder(path: &str) -> bool {
    Path::new(path).is_dir()
}

pub fn is_file(path: &str) -> bool {
    Path::new(path).is_file()
}

pub fn add_files(digest: Digest, folder: &str, files: &[Listed]) -> Digest {
    let digest = digest.text(Some(folder)).number(files.len() as i64);
    files.iter().fold(digest, |digest, file| {
        digest
            .text(Some(&file.path))
            .number(file.size.cast_signed())
            .number(file.written.cast_signed())
    })
}
