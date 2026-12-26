use super::program_files::inspect;
use super::program_folders::from_program;
use super::{Found, State, go_on};
use crate::system::{Hive, Key, as_path, parent};
use nara_core::Cancellation;
use nara_core::catalog::{AppSource, ScanOptions};
use nara_core::chars::{ends_ignoring_case, upper};
use nara_core::discovery::{
    Digest, PROGRAM_FILES_THRESHOLD, clean_all_versions, display_name, file_name, install_root,
    is_windows_path, normalize, score,
};
use nara_core::model::Source;
use nara_core::pattern::Pattern;
use std::collections::{HashMap, HashSet};

const PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
const PATHS_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths";
pub const APP_PATHS: [(Hive, &str); 3] = [
    (Hive::LocalMachine, PATHS),
    (Hive::LocalMachine, PATHS_32),
    (Hive::CurrentUser, PATHS),
];

/// "App Paths" lets programs be started by the name of their file. Most of it is plumbing, so only convincing apps are taken, and the
/// merger drops those whose folder is known already.
pub struct AppPaths;

/// Path of the key, and the program.
fn entries() -> Vec<(String, String)> {
    let keys = APP_PATHS.into_iter();
    let keys = keys.filter_map(|(hive, path)| Key::open(hive, path));
    let entries = keys.flat_map(|key| {
        let names = key.sub_key_names().into_iter();
        names.filter_map(move |name| {
            let entry = key.sub_key(&name)?;
            let program = as_path(&entry.text("")?)?;
            Some((entry.path().to_owned(), program.trim().to_owned()))
        })
    });
    entries.collect()
}

impl AppSource for AppPaths {
    fn kind(&self) -> Source {
        Source::AppPaths
    }

    fn fingerprint(&self, _: &ScanOptions, _: &Cancellation) -> State {
        let entries = entries().into_iter();
        let digest = entries.fold(Digest::default(), |digest, (key, program)| {
            let is_there = super::listing::is_file(&program);
            digest
                .text(Some(&key))
                .text(Some(&program))
                .number(is_there.into())
        });
        Ok(Some(digest.finish()))
    }

    fn scan(&self, _: &ScanOptions, cancellation: &Cancellation) -> Found {
        let (mut found, mut seen) = (Vec::new(), HashSet::new());
        for (key, program) in entries() {
            go_on(cancellation)?;
            if !seen.insert(normalize(&program)) {
                continue;
            }
            let file = file_name(&program);
            // An alias such as mplayer2.exe.
            let is_alias = !ends_ignoring_case(&key, &format!(r"\{file}"));
            if is_alias || is_windows_path(&program) {
                continue;
            }
            let root = install_root(&program);
            let Some(root) =
                root.filter(|_| !SHARED.is_match(&program) && !PLUMBING.is_match(file))
            else {
                continue;
            };
            let Some(facts) = inspect(&program) else {
                continue;
            };
            let folder = file_name(&root);
            let inner = parent(&program).unwrap_or_default();
            let folders = [folder.to_owned(), file_name(&inner).to_owned()];
            if score(&facts, &folders).is_some_and(|score| score >= PROGRAM_FILES_THRESHOLD) {
                let name = display_name(&facts, Some(folder));
                found.push(from_program(facts, Source::AppPaths, key, name));
            }
        }
        // The programs of a suite share the name of the product. Then only the description tells them apart.
        let mut count = HashMap::new();
        for app in &found {
            *count.entry(upper(&app.name)).or_insert(0) += 1;
        }
        for app in &mut found {
            if let Some(description) = &app.description
                && count[&upper(&app.name)] > 1
            {
                app.name = clean_all_versions(description);
            }
        }
        Ok(found)
    }
}

/// Aliases of Store apps, which the Apps folder lists properly, and folders that belong to Windows.
static SHARED: Pattern = Pattern::new(&[
    r"\\(?:windowsapps|common files|internet explorer|windows (?:mail|media player|photo viewer|nt|defender))\\",
]);
static PLUMBING: Pattern = Pattern::new(&[
    r"^(?:mso\w*|sdxhelper|skypeserver|table30|tabtip|ie\w*|wab\w*|cmmgr32|fsquirt|setup|install)\.exe$",
]);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_patterns_compile() {
        assert!(SHARED.compiles() && PLUMBING.compiles());
    }
}
