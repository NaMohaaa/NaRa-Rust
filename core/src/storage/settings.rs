use super::document::Document;
use super::reading::Reader;
use crate::chars;
use crate::library::rules::{hex_color, unique_by};
use crate::log;
use crate::model::{Hotkey, Settings, WindowPlacement};
use crate::sync::{Listeners, Shared, lock};
use crate::updates::Version;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

type Object = serde_json::Map<String, Value>;

const LONGEST_RESCAN: i32 = 7 * 24 * 60;

/// settings.json in memory.
pub struct SettingsService {
    file: Document<Settings>,
    current: Shared<Settings>,
    changing: Mutex<()>,
    listeners: Listeners<Settings>,
}

impl SettingsService {
    pub fn open(path: PathBuf) -> Self {
        let defaults = Settings::default();
        let (file, found) = Document::open(path, Settings::CURRENT_SCHEMA, |reader, root| {
            reader.settings(root, &Settings::default())
        });
        Self {
            file,
            current: Shared::new(found.map_or(defaults, |s| sanitize(s, &Settings::default()))),
            changing: Mutex::default(),
            listeners: Listeners::new("settings"),
        }
    }

    pub fn current(&self) -> Arc<Settings> {
        self.current.get()
    }

    /// Called on the thread that changed something, always with the newest settings: nobody is left with an old one when two
    /// threads change something at once, or when a listener does.
    pub fn on_change(&self, listener: impl Fn(&Arc<Settings>) + Send + Sync + 'static) {
        self.listeners.add(listener);
    }

    /// A value that cannot be used stays what it was. `change` must not call `update` itself.
    pub fn update(&self, change: impl FnOnce(&mut Settings)) {
        {
            let _changing = lock(&self.changing);
            let before = self.current.get();
            let mut after = Settings::clone(&before);
            change(&mut after);
            let after = sanitize(after, &before);
            if after == *before {
                return;
            }
            let after = Arc::new(after);
            self.current.set(Arc::clone(&after));
            self.file.save(after);
        }
        self.listeners.tell(|| self.current.get());
    }

    /// Takes over what a page wants, by the names of the file. What means nothing stays as it is, and what NaRa notes down for itself
    /// is not for pages at all.
    pub fn change(&self, wanted: &Object) {
        self.update(|settings| *settings = merged(settings, wanted));
    }

    pub fn flush(&self) {
        self.file.flush();
    }

    /// Writes what is not on the disk yet, and from now on everything at once.
    pub fn close(&self) {
        self.file.close();
    }
}

/// The settings that somebody else may change.
const OPEN: [&str; 29] = [
    "language",
    "theme",
    "accent",
    "sidebarColor",
    "headingColor",
    "backdrop",
    "animations",
    "iconScale",
    "layout",
    "sort",
    "hiddenParts",
    "flameFollowsPc",
    "flameOnDesktop",
    "gridClick",
    "hotkeyEnabled",
    "hotkey",
    "hotkeyAction",
    "startMinimized",
    "closeToTray",
    "minimizeToTray",
    "hideAfterLaunch",
    "desktopMode",
    "watchForChanges",
    "rescanMinutes",
    "sources",
    "showHelpers",
    "showSystemTools",
    "notifyNewApps",
    "updateCheck",
];

fn merged(current: &Settings, wanted: &Object) -> Settings {
    let Ok(Value::Object(mut all)) = serde_json::to_value(current) else {
        return current.clone();
    };
    for (name, value) in wanted {
        let is_color = matches!(name.as_str(), "sidebarColor" | "headingColor");
        let fits = if is_color {
            value.is_null() || value.is_string()
        } else {
            // The same kind of value as there is now.
            let is_known = OPEN.contains(&name.as_str());
            let now = all.get(name).filter(|_| is_known);
            now.is_some_and(|now| std::mem::discriminant(now) == std::mem::discriminant(value))
        };
        if fits {
            all.insert(name.clone(), value.clone());
        } else {
            log::warn(format_args!("A page wants to change the setting {name:?}"));
        }
    }
    Reader::default().settings(&all, current)
}

pub(super) fn sanitize(s: Settings, fallback: &Settings) -> Settings {
    Settings {
        schema: Settings::CURRENT_SCHEMA,
        accent: accent(&s.accent).unwrap_or_else(|| fallback.accent.clone()),
        sidebar_color: s.sidebar_color.as_deref().and_then(hex_color),
        heading_color: s.heading_color.as_deref().and_then(hex_color),
        hotkey: Hotkey::parse(&s.hotkey).map_or_else(|| fallback.hotkey.clone(), |h| h.to_string()),
        rescan_minutes: if s.rescan_minutes < 0 {
            fallback.rescan_minutes
        } else {
            s.rescan_minutes.min(LONGEST_RESCAN)
        },
        extra_folders: distinct(s.extra_folders.iter()),
        hidden_parts: {
            let mut parts = distinct(s.hidden_parts.iter().filter(|p| chars::length(p) <= 200));
            parts.truncate(1000);
            parts
        },
        placement: s.placement.and_then(placement),
        announced_update: s
            .announced_update
            .as_deref()
            .and_then(Version::parse)
            .map(|v| v.to_string()),
        ..s
    }
}

fn accent(text: &str) -> Option<String> {
    let text = text.trim();
    if chars::same_ignoring_case(text, "system") {
        return Some("system".into());
    }
    hex_color(text)
}

/// Without spaces around them and without empty ones.
fn distinct<'a>(texts: impl Iterator<Item = &'a String>) -> Vec<String> {
    let texts = texts.map(|t| t.trim()).filter(|t| !t.is_empty());
    unique_by(texts, |t| chars::upper(t))
        .map(String::from)
        .collect()
}

fn placement(p: WindowPlacement) -> Option<WindowPlacement> {
    const LIMIT: i32 = 100_000;
    let is_size = |length| (1..=LIMIT).contains(&length);
    let is_place = |at| (-LIMIT..=LIMIT).contains(&at);
    let is_usable = is_size(p.width) && is_size(p.height) && is_place(p.x) && is_place(p.y);
    is_usable.then_some(WindowPlacement {
        dpi: if p.dpi > 0 { p.dpi } else { 96 },
        ..p
    })
}
