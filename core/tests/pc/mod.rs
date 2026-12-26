//! A PC that exists only in memory: a set of paths, where a folder exists when something is in it.

#![allow(clippy::unwrap_used)]
#![allow(dead_code)] // every test file uses only a part

use nara_core::discovery::{is_under, same_path};
use nara_core::uninstalling::*;

pub const ME: &str = r"C:\Users\me";
pub const LOCAL: &str = r"C:\Users\me\AppData\Local";
pub const ROAMING: &str = r"C:\Users\me\AppData\Roaming";
pub const FILES: &str = r"C:\Program Files";
pub const FILES_86: &str = r"C:\Program Files (x86)";
pub const MACHINE: &str = r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion";
pub const USER: &str = r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion";
pub const SOFTWARE: &str = r"HKEY_CURRENT_USER\Software";
pub const SYSTEM: &str = r"C:\Windows\system32";

#[derive(Clone, Debug)]
pub struct FakePc {
    pub paths: Vec<String>,
    pub keys: Vec<String>,
    pub real: Vec<(String, String)>,
    pub long: Vec<(String, String)>,
    pub links: Vec<String>,
    /// Folders that cannot be listed.
    pub closed: Vec<String>,
    pub fixed_drives: String,
}

impl FakePc {
    pub fn new() -> Self {
        Self {
            paths: Vec::new(),
            keys: Vec::new(),
            real: Vec::new(),
            long: Vec::new(),
            links: Vec::new(),
            closed: Vec::new(),
            fixed_drives: "CD".into(),
        }
    }

    pub fn add(&mut self, path: impl Into<String>) {
        self.paths.push(path.into());
    }

    pub fn remove(&mut self, path: &str) {
        self.paths.retain(|p| !same_ignoring_case(p, path));
    }
}

/// `None` in place of the next separator: the path ends there.
fn children(all: &[String], parent: &str, only_folders: bool) -> Vec<String> {
    let start = format!("{parent}\\");
    let mut found: Vec<String> = Vec::new();
    for path in all.iter().filter(|p| starts_ignoring_case(p, &start)) {
        let cut = path[start.len()..].find('\\').map(|c| start.len() + c);
        let child = &path[..cut.unwrap_or(path.len())];
        let is_new = !found.iter().any(|f| same_ignoring_case(f, child));
        if is_new && (cut.is_some() || !only_folders) {
            found.push(child.to_owned());
        }
    }
    found
}

impl PcView for FakePc {
    fn exists(&self, path: &str) -> bool {
        self.paths
            .iter()
            .any(|p| same_path(p, path) || is_under(p, path))
    }

    fn is_file(&self, path: &str) -> bool {
        let is_folder = self.paths.iter().any(|p| is_under(p, path));
        !is_folder && self.paths.iter().any(|p| same_path(p, path))
    }

    fn is_on_fixed_drive(&self, path: &str) -> bool {
        let drive = path.chars().next().unwrap().to_ascii_uppercase();
        self.fixed_drives.contains(drive)
    }

    fn long_path(&self, path: &str) -> String {
        let short = self
            .long
            .iter()
            .find(|(s, _)| starts_ignoring_case(path, s));
        short.map_or_else(
            || path.to_owned(),
            |(short, long)| format!("{long}{}", &path[short.len()..]),
        )
    }

    fn real_path(&self, path: &str) -> Option<String> {
        let real = self.real.iter().find(|(p, _)| same_ignoring_case(p, path));
        Some(real.map_or(path, |(_, real)| real).to_owned())
    }

    fn has_link(&self, path: &str) -> bool {
        self.links
            .iter()
            .any(|l| same_path(l, path) || is_under(path, l))
    }

    fn folders(&self, path: &str) -> Option<Vec<String>> {
        let is_closed = self.closed.iter().any(|c| same_path(c, path));
        (!is_closed).then(|| children(&self.paths, path, true))
    }

    fn sub_keys(&self, key: &str) -> Vec<String> {
        children(&self.keys, key, false)
    }
}

pub fn places() -> ProtectedPlaces {
    let list = |places: &[&str]| places.iter().map(|p| p.to_string()).collect();
    ProtectedPlaces {
        program_roots: list(&[FILES, FILES_86, r"C:\Users\me\AppData\Local\Programs"]),
        data_roots: list(&[
            ROAMING,
            LOCAL,
            r"C:\Users\me\AppData\LocalLow",
            r"C:\ProgramData",
        ]),
        shared: list(&[
            r"C:\Program Files\Common Files",
            r"D:\Games",
            r"D:\SteamLibrary\steamapps",
            r"D:\SteamLibrary\steamapps\common",
        ]),
        sealed: list(&[
            r"C:\Windows",
            r"C:\Users\me\AppData\Local\Microsoft",
            r"C:\Users\me\AppData\Roaming\Microsoft",
            r"C:\Users\me\AppData\Local\Packages",
            r"C:\Users\me\AppData\Local\Temp",
            r"C:\Users\me\AppData\Local\NaRa",
            r"C:\Users\me\AppData\Local\Programs\NaRa",
            r"C:\Users\me\Documents\NaRa",
        ]),
        personal: list(&[
            r"C:\Users\me\Desktop",
            r"C:\Users\me\Documents",
            r"C:\Users\me\OneDrive",
            r"D:\My Pictures",
        ]),
        users: Some(r"C:\Users".into()),
        profile: Some(ME.into()),
        app_data: Some(r"C:\Users\me\AppData".into()),
    }
}

pub fn registry() -> RegistryPlaces {
    let both = |name: &str| vec![format!(r"{MACHINE}\{name}"), format!(r"{USER}\{name}")];
    RegistryPlaces {
        uninstall: both("Uninstall"),
        app_paths: both("App Paths"),
        run: both("Run"),
        software: SOFTWARE.into(),
    }
}

fn same_ignoring_case(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn starts_ignoring_case(text: &str, start: &str) -> bool {
    text.to_lowercase().starts_with(&start.to_lowercase())
}
