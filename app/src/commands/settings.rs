use super::commands;
use crate::host::{Host, own_folder};
use crate::{actions, hotkey, scanning, windows};
use nara_core::language::{Language, Value};
use nara_core::model::{DesktopMode, Hotkey, Settings, Source, Sources, UiLanguage};
use nara_core::{chars, lock};
use nara_windows::integration::{
    StartupState, accent_color, are_desktop_icons_visible, has_mica, show_desktop_icons,
};
use nara_windows::system::{compare_names, own_language};
use serde::Serialize;
use serde_json::{Map, Value as Json};
use std::env;
use std::sync::Arc;

/// The settings, and what the page shows beside them.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    settings: Settings,
    /// #RRGGBB of Windows.
    windows_accent: Option<String>,
    has_mica: bool,
    hotkey_error: Option<String>,
    /// Another language was chosen, and it takes a restart.
    waits_for_restart: bool,
    can_update: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct More {
    /// "Off", "On" or "Blocked".
    startup: &'static str,
    are_icons_visible: bool,
    sources: Vec<SourceRow>,
    archived: usize,
    documents: String,
    removed: Vec<(String, String)>,
    last_backup: Option<String>,
    status: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceRow {
    id: String,
    name: String,
    is_on: bool,
}

#[derive(Serialize)]
pub struct Shortcut {
    name: String,
    path: String,
    #[serde(rename = "isPublic")]
    is_public: bool,
}

pub fn shown(host: &Host) -> Shown {
    let settings = Settings::clone(&host.settings.current());
    let hotkey_error = lock(&host.state).hotkey_error.clone();
    let wants_arabic = match settings.language {
        UiLanguage::Arabic => true,
        UiLanguage::English => false,
        UiLanguage::System => chars::starts_ignoring_case(&own_language(), "ar"),
    };
    Shown {
        windows_accent: accent_color(),
        has_mica: has_mica(),
        hotkey_error,
        waits_for_restart: wants_arabic != (host.language == Language::Arabic),
        can_update: host.can_update(),
        settings,
    }
}

fn set_startup(host: &Arc<Host>, on: bool) {
    let program = env::current_exe().unwrap_or_else(|_| own_folder());
    let is_done = if on {
        host.startup
            .switch_on(&program.display().to_string(), "--autostart")
    } else {
        host.startup.switch_off()
    };
    if is_done {
        host.settings.update(|s| s.start_with_windows = on);
    } else {
        host.fail(
            host.language
                .text("Windows didn't allow the startup change.")
                .to_owned(),
        );
    }
}

commands! {
    fn settings(host) -> Shown { shown(host) }

    fn settings_more(host) -> More {
        let language = host.language;
        let settings = host.settings.current();
        let reports = lock(&host.state).reports.clone();
        let sources = Source::ALL.iter().filter(|&&source| source != Source::Manual).map(|&source| {
            let name = Value::Text(language.text(scanning::title_of(source)));
            let report = reports.iter().find(|report| report.source == source);
            SourceRow {
                id: format!("{source:?}"),
                name: match report {
                    None => language.text(scanning::title_of(source)).to_owned(),
                    Some(report) if report.error.is_some() => language.fill("{0} (couldn't be read last time)", &[name]),
                    Some(report) => {
                        let found = i64::try_from(report.found).unwrap_or(i64::MAX);
                        language.fill("{0} ({1} found)", &[name, Value::Number(found)])
                    }
                },
                is_on: settings.sources.has(source),
            }
        });
        let library = host.library.data();
        let catalog = host.catalog.current();
        let known_name = |id: &str| catalog.entries.iter().find(|e| e.id == id).map(|e| e.name.clone());
        let mut removed: Vec<_> = library.apps.iter().filter(|(_, user)| user.removed).map(|(id, user)| {
            let name = user.name.clone().or_else(|| known_name(id)).or_else(|| user.last_known_name.clone());
            (id.clone(), name.unwrap_or_else(|| language.text("Unknown app").to_owned()))
        }).collect();
        removed.sort_by(|a, b| compare_names(&a.1, &b.1));
        More {
            startup: match host.startup.state() {
                StartupState::Off => "Off",
                StartupState::On => "On",
                StartupState::BlockedInWindows => "Blocked",
            },
            are_icons_visible: are_desktop_icons_visible(),
            sources: sources.collect(),
            archived: library.archived_shortcuts.len(),
            documents: actions::documents_name(host),
            removed,
            last_backup: host.backups.list().first().map(|b| language.day_and_month(b.when.on_this_pc().day())),
            status: host.shown().status,
        }
    }

    /// Only what is in `wanted` changes.
    fn change_settings(host, wanted: Map<String, Json>) { host.settings.change(&wanted); }

    fn set_part(host, part: String, visible: bool) {
        host.settings.update(|s| {
            s.hidden_parts.retain(|hidden| !chars::same_ignoring_case(hidden, &part));
            if !visible {
                s.hidden_parts.push(part);
            }
        });
    }

    /// With a way back, for the menu in the sidebar.
    fn hide_part(host, part: String, name: String) {
        host.settings.update(|s| {
            if s.shows(&part) {
                s.hidden_parts.push(part.clone());
            }
        });
        let text = host.say("{0} is no longer in the sidebar.", &name);
        host.offer(crate::notices::Kind::Info, &text, host.language.text("Undo"), move |host| {
            host.settings.update(|s| s.hidden_parts.retain(|hidden| !chars::same_ignoring_case(hidden, &part)));
        });
    }

    fn show_all_parts(host) { host.settings.update(|s| s.hidden_parts.clear()); }

    fn set_source(host, id: String, on: bool) {
        let Some(&source) = Source::ALL.iter().find(|source| format!("{source:?}") == id) else { return };
        host.settings.update(|s| {
            let others = Source::ALL.iter().copied().filter(|&other| other != source && s.sources.has(other));
            let mut sources: Sources = others.collect();
            if on {
                sources |= source;
            }
            s.sources = sources;
        });
    }

    fn start_with_windows(host, on: bool) { set_startup(host, on); }

    fn set_desktop_icons(host, visible: bool) {
        if !show_desktop_icons(visible) {
            host.fail(host.language.text("Windows didn't switch the desktop icons.").to_owned());
        }
        host.on_library();
    }

    fn set_desktop_mode(host, replace: bool) {
        let mode = if replace { DesktopMode::Replace } else { DesktopMode::Supplement };
        host.settings.update(|s| s.desktop_mode = mode);
        // A desktop only makes sense if it is there after every sign-in.
        if replace && host.startup.state() != StartupState::On {
            set_startup(host, true);
        }
    }

    // ---- The shortcut ----

    /// While a new one is being recorded, the old one must not do anything.
    fn record_hotkey(host, on: bool) {
        if on {
            hotkey::release(host);
        } else {
            hotkey::apply(host);
        }
    }

    /// Whether it can be used. If so, it is from now on.
    fn set_hotkey(host, text: String) -> bool {
        let Some(hotkey) = Hotkey::parse(&text) else { return false };
        let text = hotkey.to_string();
        if host.settings.current().hotkey == text {
            hotkey::apply(host);
        } else {
            host.settings.update(|s| s.hotkey = text);
        }
        true
    }

    // ---- The desktop ----

    fn find_shortcuts(host) -> Vec<Shortcut> {
        let found = actions::find_shortcuts(host).into_iter();
        found.map(|s| Shortcut { name: s.name, path: s.path, is_public: s.is_public }).collect()
    }

    fn tidy(host, paths: Vec<String>) { actions::tidy(host, &paths); }

    fn put_back(host) {
        let all = host.library.data().archived_shortcuts.clone();
        actions::restore(host, &all);
    }

    // ---- Folders ----

    fn remove_folder(host, folder: String) {
        host.settings.update(|s| s.extra_folders.retain(|other| *other != folder));
    }

    fn clear_history(host) { host.library.clear_history(); }

    fn open_data(host) { actions::open_data(host); }

    fn show_window(host) { windows::show_main(host); }
}
