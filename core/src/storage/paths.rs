use std::path::{Path, PathBuf};

/// Where NaRa keeps its files.
#[derive(Clone, Debug)]
pub struct Paths {
    root: PathBuf,
    /// Below the documents of the user on purpose: their own shortcuts must be easy to find without NaRa.
    pub shortcut_archive: PathBuf,
}

impl Paths {
    pub fn new(root: impl Into<PathBuf>, shortcut_archive: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            shortcut_archive: shortcut_archive.into(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn catalog(&self) -> PathBuf {
        self.root.join("catalog.json")
    }

    pub fn scan_cache(&self) -> PathBuf {
        self.root.join("scan-cache.json")
    }

    pub fn library(&self) -> PathBuf {
        self.root.join("library.json")
    }

    pub fn settings(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn diary(&self) -> PathBuf {
        self.root.join("diary.json")
    }

    pub fn packs(&self) -> PathBuf {
        self.root.join("packs.json")
    }

    pub fn updates(&self) -> PathBuf {
        self.root.join("updates")
    }

    pub fn icons(&self) -> PathBuf {
        self.root.join("icons")
    }

    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub fn backups(&self) -> PathBuf {
        self.root.join("backups")
    }
}
