#![allow(clippy::unwrap_used)]

use crate::system::{Apartment, LinkWriter};
use nara_core::storage::Paths;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

/// A temporary folder that removes itself. Its name has a space and Arabic in it, because real ones do.
pub struct TestFolder(PathBuf);

impl TestFolder {
    pub fn new() -> Self {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let name = format!("{} {number} اختبار", std::process::id());
        let folder = std::env::temp_dir().join("nara-rust-tests").join(name);
        // What an earlier run with the same number may have left.
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        // The place for temporary files can be written in the short form of old programs.
        let folder = fs::canonicalize(&folder).unwrap();
        Self(folder.to_str().unwrap().trim_start_matches(r"\\?\").into())
    }

    pub fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }

    pub fn at(&self, name: &str) -> String {
        format!(r"{}\{name}", self.path())
    }

    pub fn folder(&self, name: &str) -> String {
        fs::create_dir_all(self.at(name)).unwrap();
        self.at(name)
    }

    /// No real program: enough for everything that only looks whether the file is there.
    pub fn file(&self, name: &str) -> String {
        self.write(name, b"x")
    }

    pub fn write(&self, name: &str, content: &[u8]) -> String {
        let path = PathBuf::from(self.at(name));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        self.at(name)
    }

    pub fn link(&self, name: &str, target: &str) -> String {
        let plain = LinkWriter {
            target,
            arguments: None,
            working_directory: None,
            description: None,
            icon: None,
        };
        self.link_as(name, &plain)
    }

    pub fn link_as(&self, name: &str, link: &LinkWriter<'_>) -> String {
        let path = self.at(&format!("{name}.lnk"));
        on_shell_thread(|| link.save(&path).unwrap());
        path
    }

    /// The shell asks the server while it writes a link, which takes most of a minute when there is none. So this one is put together
    /// by hand: the header, and then the target in a block of its own.
    pub fn link_to_server(&self, name: &str, target: &str) -> String {
        let mut data = vec![0; 76 + 0x314 + 4];
        let mut put = |at: usize, bytes: &[u8]| data[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, &76u32.to_le_bytes());
        let id = [1, 0x14, 2, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
        put(4, &id);
        // Unicode, with a block for variables; a normal window.
        put(20, &0x280u32.to_le_bytes());
        put(60, &1u32.to_le_bytes());
        put(76, &0x314u32.to_le_bytes());
        put(80, &0xA000_0001u32.to_le_bytes());
        put(84, target.as_bytes());
        let wide: Vec<u8> = target.encode_utf16().flat_map(u16::to_le_bytes).collect();
        put(84 + 260, &wide);
        self.write(&format!("{name}.lnk"), &data)
    }

    pub fn paths(&self) -> Paths {
        Paths::new(self.at("data"), self.at("archive"))
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        // Somebody may still hold it for a moment; Windows cleans up there anyway.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// On a thread like the ones the sources get.
pub fn on_shell_thread<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    let work = || {
        let _apartment = Apartment::enter().unwrap();
        work()
    };
    thread::scope(|scope| scope.spawn(work).join().unwrap())
}
