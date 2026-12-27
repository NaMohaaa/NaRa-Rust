//! What the user can do with apps, wherever it was asked for: in the window, in the quick search or next to the clock.

use crate::host::{Host, ask_for_update, open_folder};
use crate::notices::Kind;
use crate::{scanning, windows};
use nara_core::language::Value;
use nara_core::launching::LaunchError;
use nara_core::model::{AppEntry, LaunchKind, LaunchSpec, ManualApp, Moment, Source, Sources};
use nara_core::packs;
use nara_core::{discovery, log};
use nara_windows::integration::DesktopShortcut;
use nara_windows::system::parent;
use std::path::Path;
use std::sync::Arc;

const STORE: &str = "ms-windows-store://pdp/?ProductId=";
const STORE_ON_THE_WEB: &str = "https://apps.microsoft.com/detail/";

/// Waits until Windows is done with it, also with a question to the user.
pub fn launch(host: &Arc<Host>, id: &str, as_admin: bool) {
    // From the tray or the quick search. The window asks for the update.
    if host.is_update_required() {
        return ask_for_update(host);
    }
    let app = host.with_app(id, |app| {
        (app.name().to_owned(), app.launch(), app.user.always_admin)
    });
    let Some((name, spec, always_admin)) = app else {
        return;
    };
    if !host.may_launch(id) {
        return;
    }
    host.tell("launching", id);
    match host.launcher.launch(&spec, as_admin || always_admin) {
        Ok(()) => {
            host.library.record_launch(id, Moment::now());
            let settings = host.settings.current();
            if settings.hide_after_launch && !windows::is_desktop(&settings) {
                windows::hide_main(host, true);
            }
        }
        Err(LaunchError::Cancelled) => {}
        Err(error) => {
            let text = error
                .text(host.language)
                .unwrap_or_else(|| host.say("{0} didn't start.", &name));
            let rescan = host.language.text("Rescan");
            host.offer(Kind::Error, &text, rescan, |host| {
                scanning::rescan(host, true)
            });
        }
    }
}

fn report(host: &Arc<Host>, result: Result<Option<String>, LaunchError>) {
    match result {
        Ok(Some(text)) => host.succeed(text),
        Ok(None) => {}
        Err(error) => {
            if let Some(text) = error.text(host.language) {
                host.fail(text);
            }
        }
    }
}

pub fn open_location(host: &Arc<Host>, id: &str) {
    if let Some(entry) = host.entry(id) {
        report(host, host.launcher.open_location(&entry).map(|()| None));
    }
}

pub fn make_shortcut(host: &Arc<Host>, id: &str) {
    let app = host.with_app(id, |app| {
        (app.entry.clone(), app.name().to_owned(), app.launch())
    });
    if let Some((entry, name, spec)) = app {
        let made = host.launcher.create_desktop_shortcut(&entry, &name, &spec);
        let text = host.say("Shortcut to {0} is on your desktop.", &name);
        report(host, made.map(|_| Some(text)));
    }
}

/// Both hiding and removing can be taken back, and the notice offers the way back at once.
pub fn set_hidden(host: &Arc<Host>, ids: &[String], hidden: bool) {
    let names: Vec<_> = ids.iter().map(|id| host.name_of(id)).collect();
    for id in ids {
        host.library.set_hidden(id, hidden);
    }
    if hidden && !ids.is_empty() {
        let text = host.say_of(&names, "{0} is hidden.", "{0} apps are hidden.");
        let ids = ids.to_vec();
        let undo = host.language.text("Undo");
        host.offer(Kind::Info, &text, undo, move |host| {
            set_hidden(host, &ids, false)
        });
    }
}

/// The apps that the user added by hand and that are this one: several when the same program was added more than once.
fn manual_of(host: &Host, entry: &AppEntry) -> Vec<ManualApp> {
    let is_this = |manual: &&ManualApp| entry.keys.contains(&format!("manual:{}", manual.id));
    host.library
        .data()
        .manual_apps
        .iter()
        .filter(is_this)
        .cloned()
        .collect()
}

/// An app that is gone from the PC, so that nothing would find it again.
pub fn forget_manual(host: &Host, entry: &AppEntry) {
    for manual in manual_of(host, entry) {
        host.library.remove_manual(&manual.id);
    }
}

/// Out of NaRa. The apps themselves stay as they are.
pub fn remove(host: &Arc<Host>, ids: &[String]) {
    let names: Vec<_> = ids.iter().map(|id| host.name_of(id)).collect();
    let mut taken = Vec::new();
    for entry in ids.iter().filter_map(|id| host.entry(id)) {
        let manual = manual_of(host, &entry);
        for one in &manual {
            host.library.remove_manual(&one.id);
        }
        // One that NaRa also finds by itself would come straight back, so it is marked as removed too.
        if manual.is_empty() || entry.sources != Sources::from(Source::Manual) {
            host.library.set_removed(&entry.id, true);
        }
        taken.extend(manual);
    }
    if names.is_empty() {
        return;
    }
    let text = host.say_of(
        &names,
        "{0} was removed from NaRa. The app itself is untouched.",
        "{0} apps were removed from NaRa.",
    );
    let has_manual = !taken.is_empty();
    let ids = ids.to_vec();
    host.offer(Kind::Info, &text, host.language.text("Undo"), move |host| {
        for id in &ids {
            host.library.set_removed(id, false);
        }
        for manual in taken {
            host.library.update_manual(manual);
        }
        if has_manual {
            scanning::rescan(host, false);
        }
    });
    if has_manual {
        scanning::rescan(host, false);
    }
}

pub fn add_manual(
    host: &Arc<Host>,
    name: &str,
    target: &str,
    arguments: Option<&str>,
    folder: Option<&str>,
) {
    let Some(app) = host.library.add_manual(name, target, arguments, folder) else {
        return;
    };
    host.succeed(host.say("{0} was added.", name));
    scanning::rescan(host, false);
    // NaRa may know the program already, as one that was hidden or removed. Whoever adds it by hand wants to see it.
    let key = format!("manual:{}", app.id);
    let catalog = host.catalog.current();
    if let Some(entry) = catalog
        .entries
        .iter()
        .find(|entry| entry.keys.contains(&key))
    {
        host.library.set_removed(&entry.id, false);
        host.library.set_hidden(&entry.id, false);
    }
}

/// Files from Explorer, dropped on the window.
pub fn add_dropped(host: &Arc<Host>, paths: &[String]) {
    if host.is_update_required() {
        return ask_for_update(host);
    }
    if let Some(pack) = paths.iter().find(|path| packs::is_pack(path)) {
        return windows::open_pack(host, pack);
    }
    let files: Vec<_> = paths
        .iter()
        .filter(|path| Path::new(path).is_file())
        .collect();
    if files.is_empty() && !paths.is_empty() {
        let text = "Drop programs, shortcuts or files here. A folder with portable apps can be added in Settings, under Finding apps.";
        host.inform(host.language.text(text).to_owned());
    }
    for file in files {
        add_manual(
            host,
            discovery::file_name_without_extension(file),
            file,
            None,
            None,
        );
    }
}

/// Whether an address is a page of the web, and nothing that Windows would start a program for.
pub fn is_web(address: &str) -> bool {
    let scheme = address
        .split_once("://")
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    matches!(scheme.as_deref(), Some("https" | "http")) && !address.contains(char::is_whitespace)
}

/// In the browser, or in the Microsoft Store.
pub fn open_link(host: &Arc<Host>, address: &str) {
    if !is_web(address) && !address.starts_with(STORE) {
        return log::warn(format_args!("Not a link to follow: {address}"));
    }
    let spec = LaunchSpec::new(LaunchKind::Uri, address);
    match host.launcher.launch(&spec, false) {
        Ok(()) | Err(LaunchError::Cancelled) => {}
        // Without the Microsoft Store on this PC, its page on the web says the same.
        Err(_) if address.starts_with(STORE) => {
            open_link(host, &address.replacen(STORE, STORE_ON_THE_WEB, 1));
        }
        Err(_) => host.fail(host.say("Your browser didn't open. The address is {0}", address)),
    }
}

pub fn open_store_page(host: &Arc<Host>, product: &str) {
    open_link(host, &format!("{STORE}{product}"));
}

// ---- The desktop -------------------------------------------------------------------------------

/// Shortcuts on the desktop whose apps NaRa has.
pub fn find_shortcuts(host: &Host) -> Vec<DesktopShortcut> {
    let catalog = host.catalog.current();
    let known: std::collections::HashSet<_> = catalog
        .entries
        .iter()
        .filter(|entry| !crate::host::is_own(entry))
        .flat_map(|entry| {
            entry
                .origin_paths
                .iter()
                .map(|path| nara_core::chars::upper(path))
        })
        .collect();
    host.tidy
        .find(|path| known.contains(&nara_core::chars::upper(path)))
}

fn count(number: usize) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

pub fn tidy(host: &Arc<Host>, paths: &[String]) {
    let mut chosen = find_shortcuts(host);
    chosen.retain(|shortcut| paths.contains(&shortcut.path));
    if chosen.is_empty() {
        return;
    }
    let result = host
        .tidy
        .archive(&chosen, &host.archive, windows::owner(host));
    let moved = result.moved.len();
    if moved > 0 {
        let mut all = host.library.data().archived_shortcuts.clone();
        all.extend(result.moved.iter().cloned());
        host.library.set_archived_shortcuts(all);
        host.beside(|host| scanning::rescan(host, false));
    }
    let language = host.language;
    if result.failed.is_empty() && !result.is_cancelled {
        let text = language.count(
            count(moved),
            "{0} shortcut moved off your desktop.",
            "{0} shortcuts moved off your desktop.",
            &[],
        );
        let moved = result.moved;
        host.offer(Kind::Success, &text, language.text("Undo"), move |host| {
            restore(host, &moved)
        });
    } else {
        let first = language.count(
            count(moved),
            "{0} shortcut moved.",
            "{0} shortcuts moved.",
            &[],
        );
        let stayed = "{0} stayed where they are: they are in use, or Windows didn't get permission to move them.";
        let second = language.count(count(chosen.len() - moved), stayed, stayed, &[]);
        host.inform(format!("{first} {second}"));
    }
}

pub fn restore(host: &Arc<Host>, items: &[nara_core::model::ArchivedShortcut]) {
    if items.is_empty() {
        return;
    }
    let result = host
        .tidy
        .restore(items, &host.archive, windows::owner(host));
    // Those that are back, and those whose file is gone from the archive, need not be remembered. Unless only its drive is away.
    let is_drive_there = |path: &str| {
        let root = Path::new(path)
            .components()
            .take(2)
            .collect::<std::path::PathBuf>();
        root.is_dir()
    };
    let mut left = host.library.data().archived_shortcuts.clone();
    left.retain(|shortcut| {
        nara_windows::integration::find_archived(shortcut, &host.archive).is_some()
            || !is_drive_there(&shortcut.archived_path)
    });
    host.library.set_archived_shortcuts(left);
    host.beside(|host| scanning::rescan(host, false));
    let language = host.language;
    if result.failed.is_empty() && !result.is_cancelled {
        host.succeed(language.count(
            count(result.moved.len()),
            "{0} shortcut is back on your desktop.",
            "{0} shortcuts are back on your desktop.",
            &[],
        ));
    } else {
        let values = [
            Value::Number(count(result.moved.len())),
            Value::Number(count(items.len())),
            Value::Text(&documents_name(host)),
        ];
        let text = "{0} of {1} shortcuts were put back. The rest are still in {2}.";
        host.fail(language.fill(text, &values));
    }
}

/// "Documents\NaRa Rust", the way the user finds it.
pub fn documents_name(host: &Host) -> String {
    let folder = parent(&host.archive).unwrap_or_else(|| host.archive.clone());
    let mut last: Vec<_> = folder.rsplit('\\').take(2).collect();
    last.reverse();
    last.join("\\")
}

pub fn open_data(host: &Host) {
    open_folder(&host.paths.root().display().to_string());
}

#[cfg(test)]
mod tests {
    use super::is_web;

    #[test]
    fn only_pages_of_the_web_are_links() {
        assert!(is_web("https://example.com/a?b=c") && is_web("HTTP://example.com"));
        for address in [
            "",
            "example.com",
            "file:///C:/a.exe",
            "javascript://x",
            "https://a b",
            "C://a",
        ] {
            assert!(!is_web(address), "{address}");
        }
    }
}
