//! What a path says about where Windows software lives. Never asks the disk.

use crate::chars;
use crate::pattern::Pattern;

const DRIVE_CONTAINERS: [&str; 11] = [
    "program files",
    "program files (x86)",
    "programdata",
    "xboxgames",
    "games",
    "apps",
    "tools",
    "portable",
    "portableapps",
    "epic games",
    "gog games",
];

const USER_CONTAINERS: [&str; 7] = [
    "desktop",
    "documents",
    "downloads",
    "onedrive",
    "apps",
    "tools",
    "games",
];

/// Folders that hold the binaries of one product rather than separate products.
const STRUCTURAL_FOLDERS: [&str; 37] = [
    "app",
    "apps",
    "application",
    "applications",
    "bin",
    "bin32",
    "bin64",
    "binaries",
    "build",
    "cef",
    "client",
    "common",
    "core",
    "current",
    "data",
    "dist",
    "lib",
    "main",
    "portal",
    "production",
    "program",
    "release",
    "resources",
    "root",
    "runtime",
    "system_tray",
    "webdeploy",
    "win32",
    "win64",
    "x64",
    "x86",
    "32bit",
    "64bit",
    "amd64",
    "arm64",
    "_retail_",
    "production_",
];

/// Lower case, backslashes, no quotes, no doubled or trailing separators, so that equal files compare equal.
pub fn normalize(path: &str) -> String {
    let text = chars::lower(path.trim().trim_matches('"')).replace('/', "\\");
    // The two at the beginning say that a server follows; anywhere else one is enough.
    let server = if text.starts_with("\\\\") { 2 } else { 0 };
    let mut previous = None;
    let single = text[server..]
        .chars()
        .filter(|&c| previous.replace(c) != Some('\\') || c != '\\');
    let mut text = text[..server].chars().chain(single).collect::<String>();
    if text.contains("\\.") && text.split('\\').any(|s| s == "." || s == "..") {
        let mut kept: Vec<&str> = Vec::new();
        for part in text.split('\\') {
            match part {
                "." => {}
                ".." if kept.len() > 1 => {
                    kept.pop();
                }
                ".." => {}
                _ => kept.push(part),
            }
        }
        text = kept.join("\\");
    }
    if chars::length(&text) > 3 {
        text.truncate(text.trim_end_matches('\\').len());
    }
    text
}

pub fn is_under(path: &str, folder: &str) -> bool {
    starts_with_folder(&normalize(path), &normalize(folder))
}

/// The same for two paths that `normalize` made, or a part of one. The C# version normalizes them again here, which only matters
/// when one ends in a space, as a folder name cut out of the middle can.
pub(super) fn is_below(path: &str, folder: &str) -> bool {
    let is_clean = |text: &str| text.trim().trim_matches('"').len() == text.len();
    if is_clean(path) && is_clean(folder) {
        starts_with_folder(path, folder)
    } else {
        is_under(path, folder)
    }
}

fn starts_with_folder(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| !rest.is_empty() && (folder.ends_with('\\') || rest.starts_with('\\')))
}

pub fn same_path(a: &str, b: &str) -> bool {
    normalize(a) == normalize(b)
}

/// In the Windows directory of any drive.
pub fn is_windows_path(path: &str) -> bool {
    let path = normalize(path);
    let mut rest = path.chars();
    rest.next();
    rest.as_str()
        .strip_prefix(":\\windows\\")
        .is_some_and(|inside| !inside.is_empty())
}

/// Named by its server, in any spelling Windows accepts: `\\server\share`, `//server/share`, `\??\UNC\server\share`. Even asking
/// whether such a file exists signs in there, which gives whoever runs the server the user's name and a hash of the password. So
/// a path that comes from a file somebody else may have made is not asked about.
pub fn is_on_server(path: &str) -> bool {
    matches!(path.as_bytes(), [b'\\' | b'/', b'\\' | b'/' | b'?', ..])
}

pub fn file_name(path: &str) -> &str {
    path.rfind(['\\', '/']).map_or(path, |cut| &path[cut + 1..])
}

/// How much of a path is its root, as .NET sees it: `C:\`, `C:`, `\\server\share`, `\\?\C:\`, `\\?\UNC\server\share`.
pub(super) fn root_length(path: &str) -> usize {
    let text = path.as_bytes();
    let is_separator = |at: usize| matches!(text.get(at), Some(b'\\' | b'/'));
    let is_device = path.starts_with(r"\??\")
        || is_separator(0)
            && is_separator(1)
            && matches!(text.get(2), Some(b'.' | b'?'))
            && is_separator(3);
    let is_device_server = is_device && text.get(4..7) == Some(b"UNC") && is_separator(7);
    let next_separator = |from: usize| {
        (from..text.len())
            .find(|&at| is_separator(at))
            .unwrap_or(text.len())
    };
    if is_device_server || !is_device && is_separator(0) && is_separator(1) {
        let share = next_separator(if is_device_server { 8 } else { 2 });
        next_separator((share + 1).min(text.len()))
    } else if is_device {
        let end = next_separator(4);
        if end > 4 && end < text.len() {
            end + 1
        } else {
            end
        }
    } else if text.first().is_some_and(u8::is_ascii_alphabetic) && text.get(1) == Some(&b':') {
        2 + usize::from(is_separator(2))
    } else {
        usize::from(is_separator(0))
    }
}

/// As .NET cuts it: nothing of a drive or of a shared folder of a server is a name, and ".url" has none before its dot.
pub fn file_name_without_extension(path: &str) -> &str {
    let name = file_name(&path[root_length(path)..]);
    name.rfind('.').map_or(name, |dot| &name[..dot])
}

pub fn file_stem(path: &str) -> &str {
    let name = file_name(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    }
}

/// With the dot, in lower case. Empty when there is none.
pub fn extension(path: &str) -> String {
    let name = file_name(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 => chars::lower(&name[dot..]),
        _ => String::new(),
    }
}

pub fn folder(path: &str) -> Option<&str> {
    path.rfind(['\\', '/'])
        .filter(|&cut| cut > 0)
        .map(|cut| &path[..cut])
}

/// The folder an installer would have made for this file: `C:\Program Files\Vendor` for anything below it, `C:\PCSX2` at the root
/// of a drive, the folder of the game inside a Steam library. `None` for loose files.
pub fn install_root(file: &str) -> Option<String> {
    let path = normalize(file);
    let parts: Vec<_> = path.split('\\').collect();
    root(&parts, parts.len() - 1)
}

pub fn install_root_of_folder(folder: &str) -> Option<String> {
    let path = normalize(folder);
    let parts: Vec<_> = path.split('\\').collect();
    root(&parts, parts.len())
}

fn root(parts: &[&str], folders: usize) -> Option<String> {
    let container = container_length(parts);
    (container < folders).then(|| parts[..=container].join("\\"))
}

/// The folder of the product itself: like `install_root`, but one level deeper when that is the folder of a vendor with one folder
/// for each product (`C:\Program Files\Blackmagic Design\DaVinci Resolve`).
pub fn product_folder(file: &str) -> Option<String> {
    let path = normalize(file);
    let parts: Vec<_> = path.split('\\').collect();
    let folders = parts.len() - 1;
    let container = container_length(&parts);
    if container >= folders {
        return None;
    }
    let mut length = container + 1;
    if length < folders && !is_structural(parts[length]) {
        length += 1;
    }
    Some(parts[..length].join("\\"))
}

/// True when a part of the path changes with every update of the app.
pub fn is_versioned(path: &str) -> bool {
    normalize(path).split('\\').any(is_version_like)
}

pub fn is_structural_folder(name: &str) -> bool {
    is_structural(&chars::lower(name))
}

fn is_structural(lower: &str) -> bool {
    STRUCTURAL_FOLDERS.contains(&lower) || is_version_like(lower)
}

fn is_version_like(part: &str) -> bool {
    VERSION_SEGMENT.is_match(part)
}

/// How many parts at the beginning are shared by programs that have nothing to do with each other.
fn container_length(p: &[&str]) -> usize {
    if let Some(i) =
        (1..p.len().saturating_sub(1)).find(|&i| p[i] == "steamapps" && p[i + 1] == "common")
    {
        return i + 2;
    }
    if p.len() < 2 {
        return 1;
    }
    if p[0].is_empty() {
        return 4; // \\server\share splits into "", "", server, share
    }
    if p[1] == "windows" {
        return 1;
    }
    if DRIVE_CONTAINERS.contains(&p[1]) {
        return if p.get(2) == Some(&"windowsapps") {
            3
        } else {
            2
        };
    }
    if p[1] != "users" || p.len() < 4 {
        return 1;
    }
    if p[3] == "appdata" && p.len() > 5 {
        return match (p[4], p[5]) {
            ("local", "programs" | "temp") => 6,
            ("local", "microsoft") if p.get(6) == Some(&"windowsapps") => 7,
            _ => 5,
        };
    }
    if p[3] == "scoop" && p.get(4) == Some(&"apps") {
        return 5;
    }
    if USER_CONTAINERS.contains(&p[3]) || p[3].starts_with("onedrive") {
        4
    } else {
        3
    }
}

// 159.0.4402.78, app-1.0.9275, v2.1, 6a0c9611291d45bb9226980209917c3d, {guid}
static VERSION_SEGMENT: Pattern = Pattern::case_sensitive(&[
    r"^(?:(?:app-|v|version[ -]?)?\d+(?:\.\d+)+(?:[-+_].*)?|[0-9a-f]{16,}|\{[0-9a-f-]{36}\})$",
]);

#[cfg(test)]
pub const PATTERNS: &[&Pattern] = &[&VERSION_SEGMENT];
