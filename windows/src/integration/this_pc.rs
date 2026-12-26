use crate::discovery::{DiskProbe, created_at, inspect, is_remote};
use crate::system::Folder;
use nara_core::chars::is_blank;
use nara_core::diary::ThisPc;
use nara_core::discovery::{PathProbe, PathState};
use nara_core::lock;
use nara_core::model::Moment;
use std::collections::HashMap;
use std::sync::Mutex;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumeInformationW};
use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
use windows::core::HSTRING;

/// What the diary asks about the disks. It remembers the answers, so there is a new one for each look.
#[derive(Default)]
pub struct DiaryPc {
    probe: DiskProbe,
    disks: Mutex<HashMap<char, Option<String>>>,
}

impl PathProbe for DiaryPc {
    fn check(&self, path: &str) -> PathState {
        self.probe.check(path)
    }
}

impl ThisPc for DiaryPc {
    fn created_at(&self, path: &str) -> Option<Moment> {
        created_at(path)
    }

    /// Programs on a server are not asked.
    fn describe(&self, program: &str) -> Option<String> {
        if is_remote(program) {
            return None;
        }
        let facts = inspect(program)?;
        let known = [facts.file_description, facts.product_name];
        known.into_iter().flatten().find(|n| !is_blank(Some(n)))
    }

    /// The number that a disk got when it was formatted: several get the same letter one after the other. `None` for the one with
    /// Windows, which stays, and for network drives, which are not asked.
    fn disk_of(&self, path: &str) -> Option<String> {
        let letter = letter(path)?;
        if letter == letter_of_windows() {
            return None;
        }
        let mut disks = lock(&self.disks);
        disks
            .entry(letter)
            .or_insert_with(|| serial(letter))
            .clone()
    }
}

fn letter(path: &str) -> Option<char> {
    match path.as_bytes() {
        [letter, b':', _, ..] if letter.is_ascii_alphabetic() => {
            Some(char::from(letter.to_ascii_uppercase()))
        }
        _ => None,
    }
}

fn letter_of_windows() -> char {
    let windows = Folder::Windows.path();
    windows.and_then(|path| letter(&path)).unwrap_or('C')
}

fn serial(letter: char) -> Option<String> {
    let root = HSTRING::from(format!(r"{letter}:\"));
    let mut serial = 0;
    // SAFETY: the text lives as long as the calls, and everything that is not wanted may be left out.
    unsafe {
        if !matches!(GetDriveTypeW(&root), DRIVE_FIXED | DRIVE_REMOVABLE) {
            return None;
        }
        GetVolumeInformationW(&root, None, Some(&mut serial), None, None, None).ok()?;
    }
    Some(format!("{serial:08X}"))
}
