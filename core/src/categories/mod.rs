//! Picks a category from what identifies an app most reliably down to what merely hints at it. Names are compared by whole words,
//! so "Codename" is not "Code".

mod table;

use crate::chars;
use crate::model::{AppEntry, Category, EntryKind, LaunchKind};
use crate::search::fold::FoldedText;
use std::sync::LazyLock;
use table::{RuleTable, program_name};

static TABLE: LazyLock<RuleTable> = LazyLock::new(|| RuleTable::new(include_str!("rules.txt")));

/// Programs that only run something else, given as arguments; they say nothing about what the shortcut is.
const HOSTS: [&str; 24] = [
    "cmd",
    "conhost",
    "powershell",
    "pwsh",
    "wt",
    "wscript",
    "cscript",
    "mshta",
    "rundll32",
    "explorer",
    "msiexec",
    "control",
    "mmc",
    "notepad",
    "python",
    "pythonw",
    "py",
    "java",
    "javaw",
    "node",
    "update",
    "appvlp",
    "wsl",
    "bash",
];

/// With "--app" on the command line these show one web site as if it were an app.
const BROWSERS: [&str; 11] = [
    "chrome",
    "chrome_proxy",
    "brave",
    "brave_proxy",
    "msedge",
    "msedge_proxy",
    "vivaldi",
    "vivaldi_proxy",
    "comet",
    "comet_proxy",
    "opera",
];

pub fn categorize(entry: &AppEntry) -> Category {
    match entry.kind {
        EntryKind::Game => return Category::Games,
        EntryKind::SystemTool => return Category::Windows,
        _ => {}
    }
    let words = |text: &str| FoldedText::new(text).words();
    let table = &*TABLE;
    let name = words(&entry.name);
    let program = program_path(entry);
    let own_program = program.filter(|p| !is_hosted(p, entry.arguments.as_deref()));
    let has_own_program = own_program.is_some() || program.is_none();
    let publisher = entry.publisher.as_deref().filter(|_| has_own_program);
    let ids = [
        entry.package_family_name.as_deref(),
        entry.aumid.as_deref(),
        Some(entry.launch.target.as_str()),
    ];

    table
        .by_id(ids.into_iter().flatten())
        .or_else(|| table.by_program(own_program?))
        .or_else(|| table.by_whole_name(&name))
        .or_else(|| table.by_name_phrase(&name))
        .or_else(|| table.by_folder(own_program?))
        .or_else(|| table.by_folder(entry.install_location.as_deref()?))
        .or_else(|| table.by_publisher(&words(publisher?)))
        .or_else(|| table.by_hint(&name))
        .or_else(|| table.by_hint(&words(entry.description.as_deref()?)))
        .unwrap_or_default()
}

/// Entries of shell:AppsFolder often have no resolved target, but an AppUserModelID that is a path.
fn program_path(entry: &AppEntry) -> Option<&str> {
    let target = entry
        .target_path
        .as_deref()
        .filter(|t| !chars::is_blank(Some(t)));
    let started = Some(entry.launch.target.as_str()).filter(|t| {
        entry.launch.kind == LaunchKind::ShellItem && chars::ends_ignoring_case(t, ".exe")
    });
    target
        .or(started)
        .or(entry.aumid.as_deref().filter(|id| id.contains('\\')))
}

fn is_hosted(program: &str, arguments: Option<&str>) -> bool {
    let Some(arguments) = arguments.filter(|a| !chars::is_blank(Some(a))) else {
        return false;
    };
    let name = program_name(program);
    let is_one_of = |names: &[&str]| names.iter().any(|n| chars::same_ignoring_case(n, name));
    is_one_of(&HOSTS) || is_one_of(&BROWSERS) && chars::contains_ignoring_case(arguments, "--app")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_do_not_contradict_each_other() {
        assert_eq!(TABLE.mistakes, Vec::<String>::new());
    }
}
