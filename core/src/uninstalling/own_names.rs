//! Which folder names can only mean one app. Names are compared whole, reduced to letters and digits.

use crate::chars;
use crate::discovery::{NameKey, fold, is_structural_folder};
use crate::library::rules::unique_by;
use crate::pattern::Pattern;

const SHORTEST_NAME: usize = 4;

/// The names worth looking for, out of an app's name, its folder and its program file.
pub fn telling<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let both = names
        .into_iter()
        .flat_map(|n| [fold(n), NameKey::of(n).base]);
    unique_by(both.filter(|n| is_telling(n)), String::clone).collect()
}

pub fn is_telling(folded: &str) -> bool {
    chars::length(folded) >= SHORTEST_NAME
        && !GENERIC.contains(&folded)
        && !folded.chars().all(chars::is_digit)
        && !is_structural_folder(folded)
}

/// "Discord Inc." and "Discord": a company with and without its legal form.
pub fn of_vendors<'a>(vendors: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let both = vendors
        .into_iter()
        .flat_map(|v| [fold(v), fold(&LEGAL_FORM.replace(v, ""))]);
    unique_by(both.filter(|v| chars::length(v) > 1), String::clone).collect()
}

static LEGAL_FORM: Pattern = Pattern::new(&[
    r"[\s,]+(?:inc|llc|ltd|limited|gmbh|ag|corp|corporation|company|co|s\.?r\.?o|s\.?a|b\.?v|pty|foundation|software|technologies|technology|the)\b\.?(?=[\s,.]|$)|\(.*\)|\.$",
]);

/// Names that many programs give to their files and folders, and names of companies with more than one product.
#[rustfmt::skip]
const GENERIC: [&str; 144] = [
    "application", "applications", "programs", "program", "launcher", "setup", "install", "installer",
    "uninstall", "uninstaller", "update", "updater", "client", "player", "studio", "games", "game", "common",
    "data", "appdata", "cache", "temp", "logs", "config", "settings", "backup", "backups", "user", "users",
    "public", "system", "tools", "tool", "utility", "utilities", "test", "desktop", "service", "services",
    "server", "manager", "helper", "main", "start", "home", "code", "editor", "browser", "viewer", "agent",
    "assistant", "music", "video", "photos", "pictures", "documents", "downloads", "projects", "files", "file",
    "help", "info", "monitor", "control", "remote", "driver", "drivers", "runtime", "engine", "portable",
    "portableapps", "software", "freeware", "misc", "stuff", "utils", "shared", "suite", "chocolatey",
    "python", "pythonw", "java", "javaw", "node", "nodejs", "electron", "perl", "ruby", "unity",
    "unrealengine", "packages", "programdata", "desktopapp", "default", "local", "roaming", "microsoft",
    "windows", "google", "apple", "adobe", "nvidia", "nvidiacorporation", "intel", "autodesk", "corsair",
    "logitech", "logi", "razer", "asus", "gigabyte", "realtek", "mozilla", "oracle", "jetbrains", "github",
    "valve", "electronicarts", "ubisoft", "epic", "epicgames", "riotgames", "rockstargames", "blizzard",
    "blizzardentertainment", "samsung", "sony", "lenovo", "dell", "amazon", "meta", "facebook", "tencent",
    "netease", "bytedance", "openai", "anthropic", "programfiles", "onedrive", "startmenu", "fonts", "history",
    "identities", "connecteddevicesplatform",
];

#[cfg(test)]
pub const PATTERNS: &[&Pattern] = &[&LEGAL_FORM];
