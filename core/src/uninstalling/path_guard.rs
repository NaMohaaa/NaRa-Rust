//! May this path ever be offered for removal? Every answer that is not a clear yes is a no: a folder left behind costs disk space, a
//! wrong one costs somebody's files. The functions return the reason for a no.

use super::PcView;
use crate::chars;
use crate::discovery::{file_name, fold, folder, is_under, is_windows_path, normalize, same_path};
use crate::language::Language;

/// Folders that belong to Windows, to the user or to several programs. Given from outside, so tests never see the real ones.
#[derive(Clone, Debug, Default)]
pub struct ProtectedPlaces {
    /// Where installers put programs: Program Files, Program Files (x86), AppData\Local\Programs.
    pub program_roots: Vec<String>,
    /// Where programs keep their data: Roaming, Local, LocalLow, ProgramData.
    pub data_roots: Vec<String>,
    /// Never offered themselves, nor any folder above them. What is inside may be.
    pub shared: Vec<String>,
    /// Like `shared`, and nothing inside is offered either.
    pub sealed: Vec<String>,
    /// The user's own folders: Desktop, Documents, OneDrive and so on. Sealed as well.
    pub personal: Vec<String>,
    /// The folder with all user profiles.
    pub users: Option<String>,
    pub profile: Option<String>,
    pub app_data: Option<String>,
}

impl ProtectedPlaces {
    fn all(&self) -> impl Iterator<Item = &String> {
        [
            &self.program_roots,
            &self.data_roots,
            &self.shared,
            &self.sealed,
            &self.personal,
        ]
        .into_iter()
        .flatten()
        .chain(&self.users)
        .chain(&self.profile)
        .chain(&self.app_data)
    }
}

impl ProtectedPlaces {
    /// Such a place, or a folder that has one in it.
    pub(super) fn has(&self, path: &str) -> bool {
        self.all().any(|p| same_path(p, path) || is_under(p, path))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Unclear,
    Windows,
    SharedFolder,
    Yours,
    Drive,
    Link,
    TooHigh,
}

impl Reason {
    /// The end of a sentence.
    pub fn text(self, language: Language) -> &'static str {
        match self {
            Self::Unclear => language.text("its location is not clear"),
            Self::Windows => language.text("it belongs to Windows"),
            Self::SharedFolder => language.text("other programs use that folder too"),
            Self::Yours => language.text("it is among your own files"),
            Self::Drive => language
                .text("it is on a removable or network drive, or on one that is not connected"),
            Self::Link => language.text("it is a link to another place, or in the cloud"),
            Self::TooHigh => {
                language.text("the folder is directly on the drive, where anything could be in it")
            }
        }
    }
}

const WINDOWS_FOLDERS: [&str; 12] = [
    "windowsapps",
    "modifiablewindowsapps",
    "windowspowershell",
    "internet explorer",
    "reference assemblies",
    "msbuild",
    "dotnet",
    "microsoft.net",
    "uninstall information",
    "installshield installation information",
    "microsoft update health tools",
    "common files",
];

const NEVER_INSIDE: [&str; 8] = [
    "windowsapps",
    "$recycle.bin",
    "system volume information",
    "package cache",
    "windows.old",
    "$windows.~bt",
    "$windows.~ws",
    "winsxs",
];

/// CON, NUL, COM1 and so on, which are no files in any folder.
fn is_device(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    let is_port = |kind| {
        name.strip_prefix(kind)
            .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
    };
    matches!(
        name.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || is_port("COM")
        || is_port("LPT")
}

/// The path in its one plain spelling, or `None` when Windows could read it in more than one way: relative, on a server, with "..",
/// with dots or spaces at the end of a name (Windows drops them, which leads to another folder), with a stream or a variable in it.
pub fn canonical(path: &str) -> Option<String> {
    let text = path.replace('/', "\\");
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let mut start = text.chars();
    let drive = start.next().filter(char::is_ascii_alphabetic)?;
    let names = start.as_str().strip_prefix(":\\")?;
    let is_unclear = |c| c < ' ' || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|');
    if names.contains(is_unclear) || names.matches('%').count() > 1 {
        return None;
    }
    let names: Vec<_> = names.split('\\').filter(|n| !n.is_empty()).collect();
    let is_plain = |name: &&str| {
        let stem = name.split('.').next().unwrap_or("").trim_end();
        !name.ends_with(['.', ' ']) && !name.starts_with(' ') && !is_device(stem)
    };
    let drive = drive.to_ascii_uppercase();
    names
        .iter()
        .all(is_plain)
        .then(|| format!("{drive}:\\{}", names.join("\\")))
}

/// Whether this is part of Windows, so that the app itself is not one to uninstall.
pub fn is_windows(path: &str, places: &ProtectedPlaces) -> bool {
    let is_in_windows_folder = |root: &String| {
        if !is_under(path, root) {
            return false;
        }
        let path = normalize(path);
        let inside = path.get(normalize(root).len() + 1..).unwrap_or("");
        let child = inside.split('\\').next().unwrap_or("");
        child.starts_with("windows ") || WINDOWS_FOLDERS.contains(&child)
    };
    is_windows_path(path)
        || places.program_roots.iter().any(is_in_windows_folder)
        || normalize(path).split('\\').any(|n| n == "windowsapps")
}

/// The limits for everything that is not a shortcut.
pub fn refuse(path: &str, places: &ProtectedPlaces, pc: &dyn PcView) -> Option<Reason> {
    refuse_text(path, places, &places.personal).or_else(|| refuse_on_disk(path, pc))
}

/// The program file of an app that has no folder of its own. It is exactly what the user pointed at, so it may be in a personal
/// folder. A folder there would be the user's work, so it is never one.
pub fn refuse_program_file(
    path: &str,
    places: &ProtectedPlaces,
    pc: &dyn PcView,
) -> Option<Reason> {
    let refusal = refuse_text(path, places, &[]).or_else(|| refuse_on_disk(path, pc));
    refusal.or_else(|| (!pc.is_file(path)).then_some(Reason::Unclear))
}

pub fn refuse_install_folder(
    path: &str,
    places: &ProtectedPlaces,
    pc: &dyn PcView,
) -> Option<Reason> {
    refuse_install_folder_name(path, places).or_else(|| refuse_on_disk(path, pc))
}

/// The same limits for a folder that is gone already, as far as its name goes: what pointed into it may be offered.
pub fn refuse_gone_folder(path: &str, places: &ProtectedPlaces, pc: &dyn PcView) -> Option<Reason> {
    refuse_install_folder_name(path, places)
        .or_else(|| (!pc.is_on_fixed_drive(path)).then_some(Reason::Drive))
}

/// "C:\Program Files\App" and "D:\Games\App", but not "D:\Games".
fn refuse_install_folder_name(path: &str, places: &ProtectedPlaces) -> Option<Reason> {
    let is_too_high = || path.split('\\').count() < 3;
    refuse_text(path, places, &places.personal).or_else(|| is_too_high().then_some(Reason::TooHigh))
}

/// Directly in a data root under one of the names, or one level deeper below a vendor.
pub fn refuse_data_folder(
    path: &str,
    names: &[String],
    vendors: &[String],
    places: &ProtectedPlaces,
    pc: &dyn PcView,
) -> Option<Reason> {
    let refusal = refuse(path, places, pc);
    if refusal.is_some() {
        return refusal;
    }
    let is_root = |folder: &str| places.data_roots.iter().any(|r| same_path(r, folder));
    let is_own = || {
        let parent = folder(path)?;
        let is_vendors =
            || Some(vendors.contains(&fold(file_name(parent))) && is_root(folder(parent)?));
        let is_named = names.contains(&fold(file_name(path)));
        Some(is_named && (is_root(parent) || is_vendors()?))
    };
    (is_own() != Some(true)).then_some(Reason::Unclear)
}

fn refuse_text(path: &str, places: &ProtectedPlaces, personal: &[String]) -> Option<Reason> {
    if canonical(path).as_deref() != Some(path) {
        return Some(Reason::Unclear);
    }
    if chars::length(path) <= 3 {
        return Some(Reason::TooHigh);
    }
    let normal = normalize(path);
    let parts: Vec<_> = normal.split('\\').collect();
    let first = parts.get(1).copied().unwrap_or("");
    if is_windows(path, places)
        || matches!(first, "windows" | "recovery" | "perflogs" | "boot")
        || parts.iter().any(|part| NEVER_INSIDE.contains(part))
    {
        return Some(Reason::Windows);
    }
    // The library itself. The games below "common" are fine.
    if normal.ends_with(r"\steamapps") || normal.ends_with(r"\steamapps\common") {
        return Some(Reason::SharedFolder);
    }
    let is_inside = |place: &String| is_under(path, place);
    if places.has(path) {
        return Some(Reason::SharedFolder);
    }
    if places.sealed.iter().any(is_inside) {
        return Some(Reason::Windows);
    }
    if personal.iter().any(is_inside) {
        return Some(Reason::Yours);
    }
    if places.users.as_ref().is_some_and(is_inside) {
        // Somebody else's account, or loose in the user's own. Programs live in AppData.
        let is_in_profile = places.profile.as_ref().is_some_and(is_inside);
        let is_in_app_data = places.app_data.as_ref().is_some_and(is_inside);
        if !is_in_profile || !personal.is_empty() && !is_in_app_data {
            return Some(Reason::Yours);
        }
    }
    None
}

fn refuse_on_disk(path: &str, pc: &dyn PcView) -> Option<Reason> {
    if !pc.is_on_fixed_drive(path) {
        return Some(Reason::Drive);
    }
    if !same_path(&pc.long_path(path), path) {
        return Some(Reason::Unclear);
    }
    let is_real = pc
        .real_path(path)
        .is_some_and(|real| same_path(&real, path));
    (pc.has_link(path) || !is_real).then_some(Reason::Link)
}
