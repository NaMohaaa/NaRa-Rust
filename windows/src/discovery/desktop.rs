use super::candidates::{LAUNCHABLE, read};
use super::listing::{add_files, files};
use super::{Found, State, go_on};
use crate::system::{Folder, distinct};
use nara_core::Cancellation;
use nara_core::catalog::{AppSource, ScanOptions};
use nara_core::discovery::Digest;
use nara_core::model::Source;

/// Shortcuts and programs on the desktops, and those that "Tidy desktop" has put away. Folders and documents are no apps.
pub struct Desktop;

fn folders(options: &ScanOptions) -> Vec<String> {
    distinct([
        Folder::Desktop.path(),
        Folder::PublicDesktop.path(),
        options.shortcut_archive.clone(),
    ])
}

impl AppSource for Desktop {
    fn kind(&self) -> Source {
        Source::Desktop
    }

    fn fingerprint(&self, options: &ScanOptions, _: &Cancellation) -> State {
        let folders = folders(options);
        let mut digest = Digest::default();
        for folder in &folders {
            digest = add_files(digest, folder, &files(folder, 0, &LAUNCHABLE)?);
        }
        Ok(Some(digest.finish()))
    }

    fn scan(&self, options: &ScanOptions, cancellation: &Cancellation) -> Found {
        let mut found = Vec::new();
        for folder in folders(options) {
            for file in files(&folder, 0, &LAUNCHABLE)? {
                go_on(cancellation)?;
                found.extend(read(&file, self.kind(), None));
            }
        }
        Ok(found)
    }
}
