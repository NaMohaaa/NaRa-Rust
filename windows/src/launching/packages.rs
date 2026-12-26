//! What the shell does not say about apps from the Store.

use crate::system::Buffer;
use nara_core::chars::{same_ignoring_case, upper};
use nara_core::log;
use nara_core::pattern::Pattern;
use roxmltree::Document;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{LazyLock, Mutex, PoisonError};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use windows::Win32::Storage::Packaging::Appx::{
    GetPackagePathByFullName, GetPackagesByPackageFamily,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

const MANIFEST: &str = "AppxManifest.xml";

/// `Name_13signs!App`. Desktop programs in the Apps folder have ids of any other form.
pub fn is_packaged(id: &str) -> bool {
    static PACKAGED: Pattern =
        Pattern::new(&[r"^[A-Za-z0-9.\-]{3,50}_[0-9a-hjkmnp-tv-z]{13}![^\s!\\/]+$"]);
    PACKAGED.is_match(id)
}

fn has_manifest(folder: &str) -> bool {
    Path::new(folder).join(MANIFEST).is_file()
}

/// Where the package is installed for this user.
pub fn find_folder(family: &str) -> Option<String> {
    full_names(family)
        .iter()
        .find_map(|name| folder_of(name).filter(|f| has_manifest(f)))
}

/// Whether the app runs like a normal program instead of in a container. Only then can it run as administrator.
pub fn is_full_trust(id: &str, folder: Option<&str>) -> bool {
    static KNOWN: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Mutex::default);
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let key = upper(id);
    if let Some(&answer) = known().get(&key) {
        return answer;
    }
    let Some((family, app)) = id.split_once('!') else {
        return false;
    };
    let folder = folder
        .filter(|folder| has_manifest(folder))
        .map(String::from);
    let Some(folder) = folder.or_else(|| find_folder(family)) else {
        return false;
    };
    match fs::read_to_string(Path::new(&folder).join(MANIFEST)) {
        Ok(manifest) => {
            let answer = reads_as_full_trust(&manifest, app);
            known().insert(key, answer);
            answer
        }
        Err(error) => {
            log::warn(format_args!("Cannot read the manifest of {id}: {error}"));
            false
        }
    }
}

pub fn reads_as_full_trust(manifest: &str, app: &str) -> bool {
    // Some begin with an invisible mark.
    let Ok(document) = Document::parse(manifest.trim_start_matches('\u{FEFF}')) else {
        return false;
    };
    let mut apps = document
        .descendants()
        .filter(|node| node.tag_name().name() == "Application");
    let Some(app) = apps.find(|a| {
        a.attribute("Id")
            .is_some_and(|id| same_ignoring_case(id, app))
    }) else {
        return false;
    };
    // It stands in a namespace of its own, which changes with the version of Windows.
    let value = |name| {
        app.attributes()
            .find(|a| a.name() == name)
            .map(|a| a.value())
    };
    let is = |value: &str, wanted| same_ignoring_case(value, wanted);
    match value("TrustLevel") {
        Some(level) => is(level, "mediumIL"),
        None => value("EntryPoint").is_some_and(|e| is(e, "Windows.FullTrustApplication")),
    }
}

fn full_names(family: &str) -> Vec<String> {
    let family = HSTRING::from(family);
    let (mut count, mut length) = (0, 0);
    // SAFETY: without room it only says how much it needs.
    let result =
        unsafe { GetPackagesByPackageFamily(&family, &mut count, None, &mut length, None) };
    if result != ERROR_INSUFFICIENT_BUFFER || count == 0 {
        return Vec::new();
    }
    let mut names = vec![PWSTR::null(); count as usize];
    let mut buffer = Buffer::new(length as usize);
    // SAFETY: there is as much room as both numbers say. The names point into the buffer.
    let result = unsafe {
        let (names, buffer) = (Some(names.as_mut_ptr()), Some(buffer.pointer()));
        GetPackagesByPackageFamily(&family, &mut count, names, &mut length, buffer)
    };
    if result != ERROR_SUCCESS {
        return Vec::new();
    }
    let names = names.iter().take(count as usize);
    // SAFETY: each is a text in the buffer, with a zero at its end.
    names
        .filter_map(|name| unsafe { PCWSTR(name.0).to_string() }.ok())
        .collect()
}

fn folder_of(full_name: &str) -> Option<String> {
    let full_name = HSTRING::from(full_name);
    let mut length = 0;
    // SAFETY: without room it only says how much it needs.
    let _ = unsafe { GetPackagePathByFullName(&full_name, &mut length, None) };
    let mut buffer = Buffer::new(length as usize);
    // SAFETY: there is as much room as the number says.
    let result =
        unsafe { GetPackagePathByFullName(&full_name, &mut length, Some(buffer.pointer())) };
    (result == ERROR_SUCCESS).then(|| buffer.text()).flatten()
}
