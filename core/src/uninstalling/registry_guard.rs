//! May this key or value ever be removed? Same idea as `path_guard`.

use super::{Leftover, LeftoverKind};
use crate::chars::{is_blank, rest_ignoring_case, same_ignoring_case};
use crate::own_name;

/// The keys that may hold something of a single app. Given from outside, so tests use keys of their own.
#[derive(Clone, Debug)]
pub struct RegistryPlaces {
    pub uninstall: Vec<String>,
    pub app_paths: Vec<String>,
    /// Run and RunOnce.
    pub run: Vec<String>,
    /// The user's "Software" key. The one of the PC is not looked at: it is shared by all accounts.
    pub software: String,
}

const NEVER_SOFTWARE: [&str; 13] = [
    "Microsoft",
    "Classes",
    "Policies",
    "Wow6432Node",
    "RegisteredApplications",
    "Clients",
    "ODBC",
    "Windows",
    "WindowsRuntime",
    "AppDataLow",
    "Netscape",
    "Khronos",
    "OpenSSH",
];

pub fn allows(item: &Leftover, places: &RegistryPlaces) -> bool {
    let is_child_of = |keys: &[String]| keys.iter().any(|key| is_child(&item.path, key));
    match (item.kind, item.value_name.as_deref()) {
        (LeftoverKind::UninstallRecord, None) => is_child_of(&places.uninstall),
        (LeftoverKind::AppPath, None) => is_child_of(&places.app_paths),
        (LeftoverKind::SoftwareKey, None) => is_software_key(&item.path, &places.software),
        (LeftoverKind::RunEntry, Some(name)) => {
            !is_blank(Some(name))
                && !name.contains(char::is_control)
                && places.run.iter().any(|k| same_ignoring_case(k, &item.path))
        }
        _ => false,
    }
}

fn inside<'a>(path: &'a str, parent: &str) -> Option<&'a str> {
    rest_ignoring_case(path, parent)?.strip_prefix('\\')
}

/// Software\Name or Software\Vendor\Name, neither of them a part of Windows.
fn is_software_key(path: &str, software: &str) -> bool {
    let is_allowed = |name: &str| {
        !name.is_empty()
            && !NEVER_SOFTWARE.iter().any(|n| same_ignoring_case(n, name))
            && !own_name::is(name)
    };
    is_plain(path)
        && inside(path, software).is_some_and(|names| {
            names.split('\\').count() <= 2 && names.split('\\').all(is_allowed)
        })
}

fn is_child(path: &str, parent: &str) -> bool {
    is_plain(path)
        && inside(path, parent).is_some_and(|name| !is_blank(Some(name)) && !name.contains('\\'))
}

/// Key names go into .reg files line by line, where a line break or bracket would start something else.
fn is_plain(path: &str) -> bool {
    !path.contains(|c: char| c.is_control() || matches!(c, '[' | ']'))
}
