use crate::model::AppEntry;
use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct Difference<'a> {
    pub added: Vec<&'a AppEntry>,
    pub removed: Vec<&'a AppEntry>,
    pub updated: Vec<&'a AppEntry>,
}

pub fn compare<'a>(before: &'a [AppEntry], after: &'a [AppEntry]) -> Difference<'a> {
    let mut old: HashMap<&str, &AppEntry> = before.iter().map(|e| (e.id.as_str(), e)).collect();
    let mut difference = Difference::default();
    for entry in after {
        match old.remove(entry.id.as_str()) {
            None => difference.added.push(entry),
            Some(known) if !looks_same(known, entry) => difference.updated.push(entry),
            Some(_) => {}
        }
    }
    difference.removed = before
        .iter()
        .filter(|e| old.contains_key(e.id.as_str()))
        .collect();
    difference
}

/// Nothing the user sees and nothing about launching differs. Where the entry was found, its keys and dates are bookkeeping.
/// The version counts: it is shown, and a new one means that the icon may have changed.
pub fn looks_same(a: &AppEntry, b: &AppEntry) -> bool {
    a.name == b.name
        && a.launch == b.launch
        && a.kind == b.kind
        && a.auto_category == b.auto_category
        && a.publisher == b.publisher
        && a.version == b.version
        && a.description == b.description
        && a.target_path == b.target_path
        && a.arguments == b.arguments
        && a.working_directory == b.working_directory
        && a.icon_path == b.icon_path
        && a.icon_index == b.icon_index
        && a.package_family_name == b.package_family_name
}

/// Equal in everything that is stored, so there is nothing to save.
pub fn identical(a: &[AppEntry], b: &[AppEntry]) -> bool {
    a == b
}
