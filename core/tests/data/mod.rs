//! A folder of its own for every test, gone afterwards.

#![allow(clippy::unwrap_used)]
#![allow(dead_code)] // every test file uses only a part

use nara_core::language::Language;
use nara_core::library::LibraryService;
use nara_core::model::{AppEntry, LaunchKind, LaunchSpec, Moment};
use nara_core::packs::PackLibrary;
use nara_core::storage::{Paths, SettingsService};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

pub struct TestData {
    pub folder: PathBuf,
    pub paths: Paths,
}

impl TestData {
    pub fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("nara-test-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let paths = Paths::new(folder.join("data"), folder.join("archive"));
        fs::create_dir_all(paths.backups()).unwrap();
        Self { folder, paths }
    }

    pub fn settings(&self) -> SettingsService {
        SettingsService::open(self.paths.settings())
    }

    pub fn library(&self) -> LibraryService {
        LibraryService::open(self.paths.library(), Language::English)
    }

    pub fn packs(&self) -> PackLibrary {
        PackLibrary::new(self.paths.packs(), Language::English)
    }
}

impl Drop for TestData {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

pub fn beside(path: &Path, ending: &str) -> PathBuf {
    PathBuf::from(format!("{}{ending}", path.display()))
}

pub fn json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

pub fn eventually(is_so: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(15);
    let mut is_so = is_so;
    while Instant::now() < end {
        if is_so() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}

pub fn entry(id: &str, name: &str, keys: &[&str]) -> AppEntry {
    AppEntry {
        keys: texts(keys),
        ..AppEntry::new(
            id,
            name,
            LaunchSpec::new(LaunchKind::ShellItem, r"C:\x.lnk"),
        )
    }
}

pub fn texts(list: &[&str]) -> Vec<String> {
    list.iter().map(|t| t.to_string()).collect()
}

pub fn at(text: &str) -> Moment {
    Moment::parse(text).unwrap()
}
