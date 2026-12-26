use super::candidates::{SHORTCUTS, read};
use super::listing::{DEEPEST, add_files, files};
use super::localized::LocalizedNames;
use super::{Found, State, go_on};
use crate::system::{Folder, own_language};
use nara_core::Cancellation;
use nara_core::catalog::{AppSource, ScanOptions};
use nara_core::discovery::{Digest, is_under};
use nara_core::model::Source;

/// Shortcuts in the Start menus of the user and of the PC.
#[derive(Default)]
pub struct StartMenu {
    /// Only this folder, as if it were the source of that kind.
    only: Option<(String, Source)>,
}

impl StartMenu {
    pub fn only(folder: &str, kind: Source) -> Self {
        Self {
            only: Some((folder.to_owned(), kind)),
        }
    }

    fn folders(&self) -> Vec<String> {
        let only = self.only.as_ref();
        only.map_or_else(Folder::start_menus, |(folder, _)| vec![folder.clone()])
    }
}

impl AppSource for StartMenu {
    fn kind(&self) -> Source {
        let only = self.only.as_ref();
        only.map_or(Source::StartMenu, |(_, kind)| *kind)
    }

    fn fingerprint(&self, _: &ScanOptions, _: &Cancellation) -> State {
        // The names of Windows' own tools follow the language.
        let digest = Digest::default().text(Some(&own_language()));
        let endings = [&SHORTCUTS[..], &["desktop.ini"]].concat();
        let folders = self.folders();
        let digest = folders.iter().fold(digest, |digest, folder| {
            add_files(digest, folder, &files(folder, DEEPEST, &endings))
        });
        Ok(Some(digest.finish()))
    }

    fn scan(&self, _: &ScanOptions, cancellation: &Cancellation) -> Found {
        let mut names = LocalizedNames::default();
        // What merely starts with Windows is no entry of the menu, although its folder is in there.
        let startup = [Folder::Startup.path(), Folder::CommonStartup.path()];
        let mut found = Vec::new();
        for folder in self.folders() {
            for file in files(&folder, DEEPEST, &SHORTCUTS) {
                go_on(cancellation)?;
                if !startup.iter().flatten().any(|s| is_under(&file.path, s)) {
                    found.extend(read(&file, self.kind(), names.name_of(&file.path)));
                }
            }
        }
        Ok(found)
    }
}
