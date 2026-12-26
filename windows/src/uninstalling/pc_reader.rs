//! Reads what the rules need to know. Changes nothing.

use super::UninstallPlaces;
use crate::discovery::{UrlFile, icon_file, is_cloud_only, shortcut_files};
use crate::system::{Hive, Key, as_path, expand_variables, installer_product, read_link};
use nara_core::chars::upper;
use nara_core::discovery::extension;
use nara_core::log;
use nara_core::model::AppEntry;
use nara_core::uninstalling::{
    PcFacts, RegisteredProgram, ShortcutFact, UninstallRecord, program_of,
};
use std::collections::HashSet;
use std::fs;

/// Needs an [`Apartment`](crate::system::Apartment), because the shell reads the shortcuts.
pub fn read(places: &UninstallPlaces, entries: Vec<AppEntry>) -> PcFacts {
    PcFacts {
        entries,
        records: records(places),
        app_paths: app_paths(places),
        run_entries: run_entries(places),
        shortcuts: shortcuts(places),
    }
}

/// One that is there but cannot be read is left out, and written down.
fn open(path: &str) -> Option<Key> {
    let (hive, rest) = Hive::split(path)?;
    Key::find(hive, rest).unwrap_or_else(|error| {
        log::warn(format_args!("Could not read {path}: {error}"));
        None
    })
}

/// Every key directly below, with its full path.
fn keys_below(root: &str) -> impl Iterator<Item = (String, Key)> {
    let parent = open(root);
    let names = parent.as_ref().map(Key::sub_key_names);
    let names = names.unwrap_or_default().into_iter();
    names.filter_map(move |name| {
        let key = parent.as_ref()?.sub_key(&name)?;
        Some((format!(r"{root}\{name}"), key))
    })
}

pub fn records(places: &UninstallPlaces) -> Vec<UninstallRecord> {
    let is_set = |key: &Key, name| key.number(name).is_some_and(|number| number != 0);
    let command = |key: &Key, name| key.text(name).map(|text| expand_variables(&text));
    let keys = places.registry.uninstall.iter().flat_map(|r| keys_below(r));
    let records = keys.map(|(path, key)| UninstallRecord {
        key: path,
        name: key.text("DisplayName"),
        publisher: key.text("Publisher"),
        install_location: key
            .text("InstallLocation")
            .map(|location| as_path(&location).unwrap_or(location)),
        icon: icon_file(key.text("DisplayIcon").as_deref()).0,
        uninstall_string: command(&key, "UninstallString"),
        quiet_uninstall_string: command(&key, "QuietUninstallString"),
        is_hidden: is_set(&key, "SystemComponent"),
        no_remove: is_set(&key, "NoRemove"),
    });
    let says_something = |record: &UninstallRecord| {
        record.name.is_some()
            || record.install_location.is_some()
            || record.uninstall_string.is_some()
    };
    records.filter(says_something).collect()
}

fn app_paths(places: &UninstallPlaces) -> Vec<RegisteredProgram> {
    let keys = places.registry.app_paths.iter().flat_map(|r| keys_below(r));
    keys.filter_map(|(path, key)| {
        Some(RegisteredProgram {
            key: path,
            value_name: None,
            program: as_path(&key.text("")?)?,
        })
    })
    .collect()
}

fn run_entries(places: &UninstallPlaces) -> Vec<RegisteredProgram> {
    let keys = places.registry.run.iter();
    let keys = keys.filter_map(|path| Some((path, open(path)?)));
    keys.flat_map(|(path, key)| {
        let names = key.value_names().into_iter();
        names.filter_map(move |name| {
            let program = program_of(&expand_variables(&key.text(&name)?))?;
            Some(RegisteredProgram {
                key: path.clone(),
                value_name: Some(name),
                program,
            })
        })
    })
    .collect()
}

fn shortcuts(places: &UninstallPlaces) -> Vec<ShortcutFact> {
    let whole = places.shortcut_folders.iter().map(|f| (f, true));
    let flat = places.flat_shortcut_folders.iter().map(|f| (f, false));
    let files = whole
        .chain(flat)
        .flat_map(|(folder, is_deep)| shortcut_files(folder, is_deep));
    let mut seen = HashSet::new();
    files
        .filter(|file| seen.insert(upper(file)))
        .filter_map(|file| shortcut(&file))
        .collect()
}

/// `None` for a file that is no readable shortcut, is a link itself, or is only in the cloud.
pub fn shortcut(path: &str) -> Option<ShortcutFact> {
    let details = fs::symlink_metadata(path).ok()?;
    // Files in OneDrive carry the attribute of links too, but only a real one is no file.
    if !details.is_file() || is_cloud_only(&details) {
        return None;
    }
    match extension(path).as_str() {
        ".url" => Some(ShortcutFact {
            path: path.to_owned(),
            target: Some(UrlFile::read(path)?.url),
            ..ShortcutFact::default()
        }),
        ".lnk" => {
            let link = read_link(path)?;
            Some(ShortcutFact {
                path: path.to_owned(),
                target: link.target.or(link.uri),
                arguments: link.arguments,
                product_code: installer_product(path),
            })
        }
        _ => None,
    }
}
