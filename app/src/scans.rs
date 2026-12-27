//! What a scan has to tell the user.

use nara_core::catalog::CatalogChange;
use nara_core::language::{Language, Value};
use nara_core::library::query;
use nara_core::model::{AppEntry, LibraryData, Source};

/// At the end of a scan that the user asked for.
pub fn describe(change: &CatalogChange, language: Language) -> String {
    if !change.has_changes() {
        return language.text("Everything is up to date.").to_owned();
    }
    let count = |number: usize| i64::try_from(number).unwrap_or(i64::MAX);
    let mut parts = Vec::with_capacity(3);
    if !change.added.is_empty() {
        parts.push(language.count(count(change.added.len()), "{0} added", "{0} added", &[]));
    }
    if !change.removed.is_empty() {
        parts.push(language.count(
            count(change.removed.len()),
            "{0} removed",
            "{0} removed",
            &[],
        ));
    }
    if !change.updated.is_empty() {
        parts.push(language.count(
            count(change.updated.len()),
            "{0} updated",
            "{0} updated",
            &[],
        ));
    }
    let parts = parts.join(language.text(", "));
    language.text("Scan finished: {0}.").replace("{0}", &parts)
}

/// Those that are news. An app that was used before and comes back, or that the user keeps out of sight, is not.
pub fn news<'a>(added: &'a [AppEntry], library: &LibraryData) -> Vec<&'a AppEntry> {
    let is_news = |entry: &&AppEntry| {
        let user = library.get(&entry.id);
        !entry.kind.is_helper()
            && !query::is_nara(entry)
            && !entry.sources.has(Source::Manual)
            && !(user.hidden || user.removed || user.launch_count > 0)
    };
    added.iter().filter(is_news).collect()
}

pub fn announce(new: &[&AppEntry], language: Language) -> Option<String> {
    Some(match new {
        [] => return None,
        [one] => language.fill("{0} is ready to launch.", &[Value::Text(&one.name)]),
        [one, two] => language.fill(
            "{0} and {1} are ready to launch.",
            &[Value::Text(&one.name), Value::Text(&two.name)],
        ),
        [first, more @ ..] => language.count(
            i64::try_from(more.len()).unwrap_or(i64::MAX),
            "{1} and {0} more are ready to launch.",
            "{1} and {0} more are ready to launch.",
            &[Value::Text(&first.name)],
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nara_core::model::{AppUserData, EntryKind, LaunchKind, LaunchSpec};

    fn app(name: &str) -> AppEntry {
        AppEntry::new(name, name, LaunchSpec::new(LaunchKind::ShellItem, name))
    }

    #[test]
    fn a_scan_says_only_what_there_was() {
        let mut change = CatalogChange {
            catalog: Default::default(),
            added: vec![],
            removed: vec![],
            updated: vec![],
            reports: vec![],
            time: Default::default(),
        };
        assert_eq!(
            describe(&change, Language::English),
            "Everything is up to date."
        );
        change.added = vec![app("A"), app("B")];
        change.updated = vec![app("C")];
        assert_eq!(
            describe(&change, Language::English),
            "Scan finished: 2 added, 1 updated."
        );
    }

    #[test]
    fn hidden_used_and_helping_apps_are_no_news() {
        let mut library = LibraryData::default();
        let used = AppUserData {
            launch_count: 1,
            ..Default::default()
        };
        let hidden = AppUserData {
            hidden: true,
            ..Default::default()
        };
        library.apps.insert("Used".into(), used);
        library.apps.insert("Hidden".into(), hidden);
        let mut helper = app("Manual");
        helper.kind = EntryKind::Document;
        let added = [app("Used"), app("Hidden"), helper, app("New")];
        let new = news(&added, &library);
        assert_eq!(
            new.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["New"]
        );
    }

    #[test]
    fn two_are_named_and_of_more_the_first() {
        let (a, b, c) = (app("A"), app("B"), app("C"));
        let say = |new: &[&AppEntry]| announce(new, Language::English);
        assert_eq!(say(&[]), None);
        assert_eq!(say(&[&a]).as_deref(), Some("A is ready to launch."));
        assert_eq!(
            say(&[&a, &b]).as_deref(),
            Some("A and B are ready to launch.")
        );
        assert_eq!(
            say(&[&a, &b, &c]).as_deref(),
            Some("A and 2 more are ready to launch.")
        );
    }
}
