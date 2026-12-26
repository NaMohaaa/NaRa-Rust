//! Reads the values of a JSON file one by one. One that does not fit is left out and noted down, because the alternative is to lose
//! everything else in the file as well.

use crate::diary::{DiaryData, DiaryEntry, KnownApp, KnownStart};
use crate::model::{
    AppCollection, AppUserData, ArchivedShortcut, CategoryInfo, Choice, FlameSpot, LibraryData,
    ManualApp, Moment, Settings, Sources, WindowPlacement,
};
use crate::packs::{Pack, PackApp};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::sync::Arc;

type Object = Map<String, Value>;

/// A file with that many wrong values is not worth reading, and no more of them are noted down.
pub const MOST_DROPPED: usize = 500;
/// An id can be as long as the file.
const LONGEST_PLACE: usize = 100;

/// Stands for bytes that are no text.
const UNREADABLE: char = char::REPLACEMENT_CHARACTER;

#[derive(Default)]
pub struct Reader<'v> {
    place: Vec<Cow<'v, str>>,
    dropped: Vec<String>,
    /// The file was not valid UTF-8, and so is every text with a sign for that in it.
    has_unreadable_text: bool,
}

/// The JSON in a file, and a reader for it. `None` when it is cut off or none at all.
pub fn parse(bytes: &[u8]) -> Option<(Value, Reader<'static>)> {
    // Editors may put a byte order mark at the beginning.
    let text = String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes));
    let reader = Reader {
        has_unreadable_text: matches!(text, Cow::Owned(_)),
        ..Reader::default()
    };
    Some((serde_json::from_str(&text).ok()?, reader))
}

impl<'v> Reader<'v> {
    /// Where the values were that did not fit.
    pub fn dropped(&self) -> &[String] {
        &self.dropped
    }

    /// What is missing gets the default. A value that is there but means nothing gets the one of `fallback`.
    pub fn settings(&mut self, of: &'v Object, fallback: &Settings) -> Settings {
        let d = Settings::default();
        Settings {
            schema: self.schema(of, d.schema),
            language: self.choice(of, "language", d.language, fallback.language),
            theme: self.choice(of, "theme", d.theme, fallback.theme),
            accent: self.text_or(of, "accent", d.accent),
            sidebar_color: self.text(of, "sidebarColor"),
            heading_color: self.text(of, "headingColor"),
            backdrop: self.choice(of, "backdrop", d.backdrop, fallback.backdrop),
            animations: self.flag(of, "animations", d.animations),
            icon_scale: self.choice(of, "iconScale", d.icon_scale, fallback.icon_scale),
            layout: self.choice(of, "layout", d.layout, fallback.layout),
            sort: self.choice(of, "sort", d.sort, fallback.sort),
            hidden_parts: self.texts(of, "hiddenParts"),
            flame_follows_pc: self.flag(of, "flameFollowsPc", d.flame_follows_pc),
            flame_on_desktop: self.flag(of, "flameOnDesktop", d.flame_on_desktop),
            grid_click: self.choice(of, "gridClick", d.grid_click, fallback.grid_click),
            hotkey_enabled: self.flag(of, "hotkeyEnabled", d.hotkey_enabled),
            hotkey: self.text_or(of, "hotkey", d.hotkey),
            hotkey_action: self.choice(of, "hotkeyAction", d.hotkey_action, fallback.hotkey_action),
            start_with_windows: self.flag(of, "startWithWindows", d.start_with_windows),
            start_minimized: self.flag(of, "startMinimized", d.start_minimized),
            close_to_tray: self.flag(of, "closeToTray", d.close_to_tray),
            minimize_to_tray: self.flag(of, "minimizeToTray", d.minimize_to_tray),
            hide_after_launch: self.flag(of, "hideAfterLaunch", d.hide_after_launch),
            desktop_mode: self.choice(of, "desktopMode", d.desktop_mode, fallback.desktop_mode),
            watch_for_changes: self.flag(of, "watchForChanges", d.watch_for_changes),
            rescan_minutes: self.number(of, "rescanMinutes", d.rescan_minutes),
            sources: self
                .value(of, "sources", |_, v| sources(v))
                .map_or(d.sources, |found| found.unwrap_or(fallback.sources)),
            extra_folders: self.texts(of, "extraFolders"),
            show_helpers: self.flag(of, "showHelpers", d.show_helpers),
            show_system_tools: self.flag(of, "showSystemTools", d.show_system_tools),
            notify_new_apps: self.flag(of, "notifyNewApps", d.notify_new_apps),
            update_check: self.flag(of, "updateCheck", d.update_check),
            flame_spot: self.optional(of, "flameSpot", |r, v| {
                let of = v.as_object()?;
                Some(FlameSpot {
                    x: r.number(of, "x", 0),
                    y: r.number(of, "y", 0),
                })
            }),
            placement: self.optional(of, "placement", |r, v| {
                let of = v.as_object()?;
                Some(WindowPlacement {
                    x: r.number(of, "x", 0),
                    y: r.number(of, "y", 0),
                    width: r.number(of, "width", 0),
                    height: r.number(of, "height", 0),
                    maximized: r.flag(of, "maximized", false),
                    monitor: r.text(of, "monitor"),
                    dpi: r.number(of, "dpi", 0),
                })
            }),
            first_run_done: self.flag(of, "firstRunDone", d.first_run_done),
            last_update_check: self.optional(of, "lastUpdateCheck", |_, v| moment(v)),
            announced_update: self.text(of, "announcedUpdate"),
        }
    }

    /// A text that is missing where there has to be one is empty.
    pub fn library(&mut self, of: &'v Object) -> LibraryData {
        LibraryData {
            schema: self.schema(of, LibraryData::CURRENT_SCHEMA),
            apps: self
                .optional(of, "apps", |r, v| {
                    let apps = v.as_object()?.iter().filter(|(_, app)| !app.is_null());
                    Some(
                        apps.filter_map(|(id, app)| Some((id.clone(), r.app(id, app)?)))
                            .collect(),
                    )
                })
                .unwrap_or_default(),
            favorite_order: self.texts(of, "favoriteOrder"),
            custom_order: self.texts(of, "customOrder"),
            collections: self.list(of, "collections", |r, v| {
                let of = v.as_object()?;
                Some(AppCollection {
                    color: r.text_or(of, "color", String::new()),
                    glyph: r.text_or(of, "glyph", String::new()),
                    app_ids: r.texts(of, "appIds"),
                    name: r.required(of, "name")?,
                    id: r.required(of, "id")?,
                })
            }),
            custom_categories: self.list(of, "customCategories", |r, v| {
                let of = v.as_object()?;
                Some(CategoryInfo {
                    id: r.text_or(of, "id", String::new()),
                    name: r.text_or(of, "name", String::new()),
                    glyph: r.text_or(of, "glyph", String::new()),
                    built_in: r.flag(of, "builtIn", false),
                })
            }),
            manual_apps: self.list(of, "manualApps", |r, v| {
                let of = v.as_object()?;
                Some(ManualApp {
                    arguments: r.text(of, "arguments"),
                    working_directory: r.text(of, "workingDirectory"),
                    added_at: r.value(of, "addedAt", |_, v| moment(v)).unwrap_or_default(),
                    name: r.required(of, "name")?,
                    target: r.required(of, "target")?,
                    id: r.required(of, "id")?,
                })
            }),
            archived_shortcuts: self.list(of, "archivedShortcuts", |r, v| {
                let of = v.as_object()?;
                Some(ArchivedShortcut {
                    original_path: r.text_or(of, "originalPath", String::new()),
                    archived_path: r.text_or(of, "archivedPath", String::new()),
                    moved_at: r.value(of, "movedAt", |_, v| moment(v)).unwrap_or_default(),
                })
            }),
        }
    }

    pub fn diary(&mut self, of: &'v Object) -> DiaryData {
        let time = |r: &mut Self, of, name| r.optional(of, name, |_, v| moment(v));
        let found_by = |r: &mut Self, of, name| {
            let found = r.value(of, name, |_, v| sources(v));
            found.flatten().unwrap_or_default()
        };
        let entries = self.list(of, "entries", |r, v| {
            let of = v.as_object()?;
            Some(DiaryEntry {
                day_only: r.flag(of, "dayOnly", false),
                after: time(r, of, "after"),
                app_id: r.text(of, "appId"),
                publisher: r.text(of, "publisher"),
                from_version: r.text(of, "fromVersion"),
                to_version: r.text(of, "toVersion"),
                by_nara: r.flag(of, "byNaRa", false),
                when: r.value(of, "when", |_, v| moment(v))?,
                kind: r.value(of, "kind", |_, v| choice(v).flatten())?,
                name: r.required(of, "name")?,
            })
        });
        DiaryData {
            schema: self.schema(of, DiaryData::CURRENT_SCHEMA),
            since: time(self, of, "since"),
            last_scan: self
                .value(of, "lastScan", |_, v| moment(v))
                .unwrap_or_default(),
            sources: found_by(self, of, "sources"),
            folders: self.texts(of, "folders"),
            reader: self.text_or(of, "reader", String::new()),
            entries: Arc::new(entries),
            apps: self.list(of, "apps", |r, v| {
                let of = v.as_object()?;
                Some(KnownApp {
                    publisher: r.text(of, "publisher"),
                    version: r.text(of, "version"),
                    package_family: r.text(of, "packageFamily"),
                    sources: found_by(r, of, "sources"),
                    proof: r.text(of, "proof"),
                    disk: r.text(of, "disk"),
                    new: time(r, of, "new"),
                    came: time(r, of, "came"),
                    missing: time(r, of, "missing"),
                    after: time(r, of, "after"),
                    unlisted: time(r, of, "unlisted"),
                    is_removed: r.flag(of, "isRemoved", false),
                    name: r.required(of, "name")?,
                    id: r.required(of, "id")?,
                })
            }),
            startup: self.optional(of, "startup", |r, v| {
                v.as_array()?;
                Some(r.list(of, "startup", |r, v| {
                    let of = v.as_object()?;
                    Some(KnownStart {
                        app_id: r.text(of, "appId"),
                        path: r.text(of, "path"),
                        is_on: r.flag(of, "isOn", false),
                        changed: time(r, of, "changed"),
                        after: time(r, of, "after"),
                        name: r.required(of, "name")?,
                        key: r.required(of, "key")?,
                    })
                }))
            }),
        }
    }

    /// `None` when the file says nothing about packs.
    pub fn packs(&mut self, of: &'v Object) -> Option<Vec<Pack>> {
        if of.get("packs")?.is_null() {
            return None;
        }
        Some(self.list(of, "packs", |r, v| {
            let of = v.as_object()?;
            let id = r.text_or(of, "id", String::new());
            Some(r.pack(of, id))
        }))
    }

    /// Whatever is missing is empty, and gets a default when the pack is cleaned.
    pub fn pack(&mut self, of: &'v Object, id: String) -> Pack {
        let mut text = |name| self.text_or(of, name, String::new());
        Pack {
            id,
            name: text("name"),
            description: text("description"),
            glyph: text("glyph"),
            color: text("color"),
            apps: self.list(of, "apps", |r, v| {
                let of = v.as_object()?;
                Some(PackApp {
                    store_id: r.text_or(of, "id", String::new()),
                    name: r.text_or(of, "name", String::new()),
                })
            }),
        }
    }

    /// Only looked at, because what was read is always in the form of this version.
    pub fn schema(&mut self, of: &'v Object, current: i32) -> i32 {
        self.number(of, "schema", current);
        current
    }

    fn app(&mut self, id: &'v str, app: &'v Value) -> Option<AppUserData> {
        self.at(id, |r| {
            let of = app.as_object().filter(|_| r.is_readable(id))?;
            Some(AppUserData {
                favorite: r.flag(of, "favorite", false),
                hidden: r.flag(of, "hidden", false),
                removed: r.flag(of, "removed", false),
                name: r.text(of, "name"),
                category_id: r.text(of, "categoryId"),
                icon_path: r.text(of, "iconPath"),
                name_color: r.text(of, "nameColor"),
                target: r.text(of, "target"),
                arguments: r.text(of, "arguments"),
                working_directory: r.text(of, "workingDirectory"),
                always_admin: r.flag(of, "alwaysAdmin", false),
                launch_count: r.number(of, "launchCount", 0).try_into().unwrap_or(0),
                last_launched: r.optional(of, "lastLaunched", |_, v| moment(v)),
                recent_launches: r.items(of, "recentLaunches", |_, v| moment(v)),
                keys: r.texts(of, "keys"),
                last_known_name: r.text(of, "lastKnownName"),
            })
        })
    }

    /// Reads what is at a place, and notes the place down if that does not fit.
    fn at<T>(
        &mut self,
        place: impl Into<Cow<'v, str>>,
        read: impl FnOnce(&mut Self) -> Option<T>,
    ) -> Option<T> {
        self.place.push(place.into());
        let value = read(self);
        if value.is_none() && self.dropped.len() < MOST_DROPPED {
            let signs = self.place.iter().flat_map(|part| part.chars().chain(['.']));
            let place: String = signs.take(LONGEST_PLACE).collect();
            self.dropped.push(place.trim_end_matches('.').into());
        }
        self.place.pop();
        value
    }

    /// `None` when there is none, or none that fits. Null does not.
    fn value<T>(
        &mut self,
        of: &'v Object,
        name: &'static str,
        read: impl FnOnce(&mut Self, &'v Value) -> Option<T>,
    ) -> Option<T> {
        let value = of.get(name)?;
        self.at(name, |r| read(r, value))
    }

    /// Here null is as good as none.
    fn optional<T>(
        &mut self,
        of: &'v Object,
        name: &'static str,
        read: impl FnOnce(&mut Self, &'v Value) -> Option<T>,
    ) -> Option<T> {
        if of.get(name)?.is_null() {
            return None;
        }
        self.value(of, name, read)
    }

    fn flag(&mut self, of: &'v Object, name: &'static str, default: bool) -> bool {
        self.value(of, name, |_, v| v.as_bool()).unwrap_or(default)
    }

    fn number(&mut self, of: &'v Object, name: &'static str, default: i32) -> i32 {
        self.value(of, name, |_, v| number(v)).unwrap_or(default)
    }

    fn choice<T: Choice>(
        &mut self,
        of: &'v Object,
        name: &'static str,
        default: T,
        fallback: T,
    ) -> T {
        self.value(of, name, |_, v| choice(v))
            .map_or(default, |found| found.unwrap_or(fallback))
    }

    fn text(&mut self, of: &'v Object, name: &'static str) -> Option<String> {
        self.optional(of, name, Self::read_text)
    }

    /// Null is an empty text.
    fn text_or(&mut self, of: &'v Object, name: &'static str, default: String) -> String {
        match of.get(name) {
            Some(Value::Null) => String::new(),
            _ => self.text(of, name).unwrap_or(default),
        }
    }

    /// Without it, there is nothing. Null is an empty text.
    fn required(&mut self, of: &'v Object, name: &'static str) -> Option<String> {
        match of.get(name)? {
            Value::Null => Some(String::new()),
            _ => self.text(of, name),
        }
    }

    fn texts(&mut self, of: &'v Object, name: &'static str) -> Vec<String> {
        self.list(of, name, Self::read_text)
    }

    /// Items that are null are passed over.
    fn list<T>(
        &mut self,
        of: &'v Object,
        name: &'static str,
        mut read: impl FnMut(&mut Self, &'v Value) -> Option<T>,
    ) -> Vec<T> {
        let items: Vec<Option<T>> = self.items(of, name, |r, v| {
            if v.is_null() {
                Some(None)
            } else {
                read(r, v).map(Some)
            }
        });
        items.into_iter().flatten().collect()
    }

    fn items<T>(
        &mut self,
        of: &'v Object,
        name: &'static str,
        mut read: impl FnMut(&mut Self, &'v Value) -> Option<T>,
    ) -> Vec<T> {
        let items = self.optional(of, name, |r, v| {
            let items = v.as_array()?.iter().enumerate();
            Some(
                items
                    .filter_map(|(i, item)| r.at(i.to_string(), |r| read(r, item)))
                    .collect(),
            )
        });
        items.unwrap_or_default()
    }

    fn read_text(&mut self, value: &'v Value) -> Option<String> {
        value
            .as_str()
            .filter(|text| self.is_readable(text))
            .map(String::from)
    }

    fn is_readable(&self, text: &str) -> bool {
        !self.has_unreadable_text || !text.contains(UNREADABLE)
    }
}

fn number(value: &Value) -> Option<i32> {
    value.as_i64()?.try_into().ok()
}

fn moment(value: &Value) -> Option<Moment> {
    Moment::parse(value.as_str()?)
}

/// Of one or more choices. A comma at the end does no harm.
fn names(value: &Value) -> Option<&str> {
    let text = value.as_str()?;
    Some(text.strip_suffix(',').unwrap_or(text))
}

/// The number of a choice instead of its name, as a number or as a text.
fn position(value: &Value) -> Option<i32> {
    match value {
        Value::String(text) => text.trim().parse().ok(),
        _ => number(value),
    }
}

/// By its name in any case or by its number. `Some(None)` for a number that no choice has. .NET takes several names as well, and
/// joins the bits of their numbers.
fn choice<T: Choice>(value: &Value) -> Option<Option<T>> {
    let number = match position(value) {
        Some(number) => usize::try_from(number).ok(),
        None => {
            let number = |name: &str| {
                T::ALL
                    .iter()
                    .position(|(known, _)| known.eq_ignore_ascii_case(name.trim()))
            };
            let mut names = names(value)?.split(',');
            Some(names.try_fold(0, |joined, name| Some(joined | number(name)?))?)
        }
    };
    Some(
        number
            .and_then(|at| T::ALL.get(at))
            .map(|(_, choice)| *choice),
    )
}

/// The same for a set of sources, whose number has a bit for each of them.
fn sources(value: &Value) -> Option<Option<Sources>> {
    match position(value) {
        Some(bits) => Some(Sources::from_bits(bits)),
        None => Sources::parse(names(value)?).map(Some),
    }
}
