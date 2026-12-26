use crate::discovery::is_cloud_only;
use crate::system::{Buffer, Hive, Key, is_there, parent};
use nara_core::uninstalling::{PcView, canonical};
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW, GetLongPathNameW,
};
use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;
use windows::core::HSTRING;

/// Answers from the real disk and registry. Whatever cannot be read counts as the answer that offers less.
pub struct WindowsPc;

pub(super) fn is_link(details: &fs::Metadata) -> bool {
    details.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}

impl PcView for WindowsPc {
    fn exists(&self, path: &str) -> bool {
        is_there(path)
    }

    fn is_file(&self, path: &str) -> bool {
        Path::new(path).is_file()
    }

    fn is_on_fixed_drive(&self, path: &str) -> bool {
        let Some(drive) = path.get(..2).filter(|drive| drive.ends_with(':')) else {
            return false;
        };
        let root = format!(r"{drive}\");
        // SAFETY: the text lives as long as the call.
        let kind = unsafe { GetDriveTypeW(&HSTRING::from(&root)) };
        kind == DRIVE_FIXED && Path::new(&root).is_dir()
    }

    fn long_path(&self, path: &str) -> String {
        let mut buffer = Buffer::new(4096);
        // SAFETY: the buffer knows its length, and the path lives as long as the call.
        let length = unsafe { GetLongPathNameW(&HSTRING::from(path), Some(buffer.space())) };
        if length == 0 || length >= buffer.length() {
            return path.to_owned();
        }
        buffer.untrimmed()
    }

    fn real_path(&self, path: &str) -> Option<String> {
        canonical(fs::canonicalize(path).ok()?.to_str()?)
    }

    fn has_link(&self, path: &str) -> bool {
        let up = |part: &String| parent(part);
        let mut parts = std::iter::successors(Some(path.to_owned()), up);
        let parts = parts.by_ref().take_while(|part| part.len() > 3);
        parts
            .map(fs::symlink_metadata)
            .any(|details| details.map_or(true, |d| is_link(&d) || is_cloud_only(&d)))
    }

    fn folders(&self, path: &str) -> Option<Vec<String>> {
        let mut folders = Vec::new();
        for entry in fs::read_dir(path).ok()? {
            let entry = entry.ok()?;
            // One that cannot be looked at is passed over, like those that may not be read.
            let details = entry.metadata().ok();
            if details.is_some_and(|d| d.is_dir() && !is_link(&d)) {
                folders.push(entry.path().into_os_string().into_string().ok()?);
            }
        }
        Some(folders)
    }

    fn sub_keys(&self, key: &str) -> Vec<String> {
        let opened = Hive::split(key).and_then(|(hive, path)| Key::open(hive, path));
        let names = opened.map(|key| key.sub_key_names()).unwrap_or_default();
        names.iter().map(|name| format!(r"{key}\{name}")).collect()
    }
}
