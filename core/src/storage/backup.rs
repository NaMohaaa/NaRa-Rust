//! One file with the settings and the library: made by the user, or by NaRa once a day and before every import. All of them can be
//! imported.

use super::{Paths, SettingsService, file, reading, settings};
use crate::chars::{self, is_blank};
use crate::discovery::is_on_server;
use crate::language::{LEFT_TO_RIGHT, Language, Value as Part};
use crate::library::LibraryService;
use crate::library::reconcile::find_moves;
use crate::library::rules::{self, unique_by};
use crate::log;
use crate::model::{
    AppEntry, AppUserData, ArchivedShortcut, LibraryData, ManualApp, Moment, Settings,
};
use crate::packs::{Pack, PackLibrary};
use crate::sync::lock;
use serde::Serialize;
use serde_json::{Map, Value};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use time::format_description::StaticFormatDescription;
use time::macros::format_description;
use time::{Date, PrimitiveDateTime, Time};

const FORMAT: &str = "nexus-export";
const SCHEMA: i32 = 1;
const LARGEST_IMPORT: u64 = 64 * 1024 * 1024;
/// Far more than an export has. Each of them takes about a hundred bytes of memory, but only two in the file.
const MOST_VALUES: usize = 1_000_000;
/// What is shown of each part of a command: so much of its beginning and of its end.
const LONGEST_START: usize = 200;
const LONGEST_END: usize = 100;

/// Backups are told apart by their names, which hold the day or the moment they were made.
struct Kind {
    prefix: &'static str,
    stamp: StaticFormatDescription,
    kept: usize,
    read: fn(&str, StaticFormatDescription) -> Option<PrimitiveDateTime>,
}

const DAILY: Kind = Kind {
    prefix: "nexus-",
    stamp: format_description!("[year]-[month]-[day]"),
    kept: 14,
    read: |text, stamp| Some(Date::parse(text, stamp).ok()?.midnight()),
};

const BEFORE_IMPORT: Kind = Kind {
    prefix: "nexus-before-import-",
    stamp: format_description!("[year]-[month]-[day]-[hour][minute][second]-[subsecond digits:3]"),
    kept: 5,
    read: |text, stamp| PrimitiveDateTime::parse(text, stamp).ok(),
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Export<'a> {
    format: &'a str,
    schema: i32,
    exported_at: Moment,
    settings: &'a Settings,
    library: &'a LibraryData,
    packs: &'a [Pack],
}

/// Why a file cannot be imported. Nothing was changed then.
#[derive(Debug)]
pub enum ImportError {
    NotAnExport,
    Damaged,
    TooNew,
    /// It could not be read.
    Disk(io::Error),
}

impl ImportError {
    /// What to tell the user, as a key for `Language::text`. `None` when Windows has to say it.
    pub fn text(&self) -> Option<&'static str> {
        match self {
            Self::NotAnExport => Some("This file is not a NaRa export."),
            Self::Damaged => {
                Some("This NaRa export is damaged and cannot be imported. Nothing was changed.")
            }
            Self::TooNew => {
                Some("This export was made by a newer version of NaRa. Update NaRa and try again.")
            }
            Self::Disk(_) => None,
        }
    }
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disk(error) => error.fmt(f),
            _ => f.write_str(self.text().unwrap_or_default()),
        }
    }
}

impl std::error::Error for ImportError {}

impl From<io::Error> for ImportError {
    fn from(error: io::Error) -> Self {
        Self::Disk(error)
    }
}

/// Something that an import would start, search or read and that is not set up like that here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedCommand {
    /// The app whose tile it changes. `None` for what the import adds.
    pub app_id: Option<String>,
    /// Of the app on this PC, or else what the file calls it.
    pub name: String,
    /// Whoever made the file chose the name, and it may be about any app that is installed later.
    pub is_named_by_file: bool,
    pub command: String,
    pub as_admin: bool,
}

/// A file that was read and checked. What the user agreed to is what is imported, even if the file changes meanwhile.
pub struct Import {
    file: PathBuf,
    settings: Settings,
    library: LibraryData,
    /// `None` in a file from before there were packs, which says nothing about them.
    packs: Option<Vec<Pack>>,
    commands: Vec<ImportedCommand>,
}

impl Import {
    /// What the user should see first: a file from somebody else can make the tile of a well-known app start anything.
    pub fn commands(&self) -> &[ImportedCommand] {
        &self.commands
    }
}

/// What an app that the user added really starts.
#[derive(PartialEq, Eq, Hash)]
struct Started<'a> {
    target: &'a str,
    arguments: Option<&'a str>,
    working_directory: Option<&'a str>,
    as_admin: bool,
}

impl<'a> Started<'a> {
    /// As `ResolvedApp::launch` puts it together: with another program, nothing of the first one is left.
    fn of(app: &'a ManualApp, user: Option<&'a AppUserData>) -> Self {
        let target = user.and_then(|u| u.target.as_deref());
        let own = target.is_none().then_some(app);
        let arguments = user.and_then(|u| u.arguments.as_deref());
        let working_directory = user.and_then(|u| u.working_directory.as_deref());
        Self {
            target: target.unwrap_or(&app.target),
            arguments: arguments.or(own.and_then(|app| app.arguments.as_deref())),
            working_directory: working_directory
                .or(own.and_then(|app| app.working_directory.as_deref())),
            as_admin: user.is_some_and(|u| u.always_admin),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupFile {
    pub path: PathBuf,
    pub when: Moment,
}

type Clock = Box<dyn Fn() -> Moment + Send + Sync>;

pub struct Backups {
    folder: PathBuf,
    settings: Arc<SettingsService>,
    library: Arc<LibraryService>,
    packs: Arc<PackLibrary>,
    clock: Clock,
    /// One file at a time. Not held while a listener is called, which may want a backup itself.
    working: Mutex<()>,
}

impl Backups {
    pub fn new(
        paths: &Paths,
        settings: Arc<SettingsService>,
        library: Arc<LibraryService>,
        packs: Arc<PackLibrary>,
    ) -> Self {
        Self::with_clock(paths, settings, library, packs, Box::new(Moment::now))
    }

    pub fn with_clock(
        paths: &Paths,
        settings: Arc<SettingsService>,
        library: Arc<LibraryService>,
        packs: Arc<PackLibrary>,
        clock: Clock,
    ) -> Self {
        Self {
            folder: paths.backups(),
            settings,
            library,
            packs,
            clock,
            working: Mutex::default(),
        }
    }

    pub fn export(&self, path: &Path) -> io::Result<()> {
        let _working = lock(&self.working);
        self.write(path)
    }

    /// Makes a backup first. If that fails, there is no import, because there would be no way back.
    pub fn import(&self, import: Import) -> io::Result<()> {
        let Import {
            file,
            settings,
            library,
            packs,
            commands: _,
        } = import;
        {
            let _working = lock(&self.working);
            self.write(&self.new_path(&BEFORE_IMPORT)?)?;
            self.prune(&BEFORE_IMPORT);
        }

        // First the library: a listener of the settings may start a scan, which reads the apps that the user added.
        let here = self.library.data();
        self.library.replace(LibraryData {
            archived_shortcuts: merge_archived(
                &here.archived_shortcuts,
                library.archived_shortcuts,
            ),
            ..library
        });
        self.settings.update(|current| {
            *current = Settings {
                placement: current.placement.take(),
                flame_spot: current.flame_spot,
                first_run_done: current.first_run_done || settings.first_run_done,
                // The file may be older than this switch or from somebody else. It can never make NaRa go online again.
                update_check: current.update_check && settings.update_check,
                last_update_check: current.last_update_check,
                announced_update: current.announced_update.take(),
                ..settings
            };
        });
        if let Some(packs) = packs {
            self.packs.replace(packs);
        }
        self.library.flush();
        self.settings.flush();
        self.packs.flush();
        log::info(format_args!("Imported {}", file.display()));
        Ok(())
    }

    /// Checks all of a file, and changes nothing. `entries` are the apps found on this PC: the id in the file may be an old one of theirs.
    pub fn review(&self, path: &Path, entries: &[AppEntry]) -> Result<Import, ImportError> {
        let (settings, library, packs) = read_export(path, &self.settings.current())?;
        Ok(Import {
            file: path.into(),
            commands: self.commands(&settings, &library, entries),
            settings,
            library,
            packs,
        })
    }

    fn commands(
        &self,
        settings: &Settings,
        library: &LibraryData,
        entries: &[AppEntry],
    ) -> Vec<ImportedCommand> {
        let here = self.library.data();
        let moves = find_moves(library, entries);
        let names: HashMap<_, _> = entries.iter().map(|e| (&e.id, &e.name)).collect();
        let language = self.library.language();
        let mut found = Vec::new();

        // Shown with the apps that the import adds.
        let added: HashSet<_> = library.manual_apps.iter().map(|app| &app.id).collect();
        let is_added = |id| added.contains(id) && !moves.contains_key(id);

        for (id, app) in &library.apps {
            let is_added = is_added(id);
            let id = moves.get(id).unwrap_or(id);
            let mine = here.get(id);
            let known = names.get(id).copied();
            let mut add = |command, as_admin| {
                found.push(ImportedCommand {
                    app_id: Some(id.clone()),
                    is_named_by_file: known.is_none(),
                    name: one_line(
                        known
                            .or(app.last_known_name.as_ref())
                            .or(app.name.as_ref())
                            .unwrap_or(id),
                    ),
                    command,
                    as_admin,
                });
            };
            let what = |u: &AppUserData| {
                (
                    u.target.clone(),
                    u.arguments.clone(),
                    u.working_directory.clone(),
                    u.always_admin,
                )
            };
            let theirs = what(app);
            if !is_added && theirs != (None, None, None, false) && theirs != what(mine) {
                let command = command(
                    language,
                    app.target.as_deref(),
                    app.arguments.as_deref(),
                    app.working_directory.as_deref(),
                );
                add(command, app.always_admin);
            }
            // Merely showing it signs in to that server.
            if let Some(icon) = app
                .icon_path
                .as_deref()
                .filter(|icon| may_be_on_server(icon))
                .filter(|icon| mine.icon_path.as_deref() != Some(icon))
            {
                add(command(language, Some(icon), None, None), false);
            }
        }

        let mut add = |name, command, as_admin| {
            found.push(ImportedCommand {
                app_id: None,
                is_named_by_file: true,
                name,
                command,
                as_admin,
            });
        };
        let mine: HashSet<_> = here
            .manual_apps
            .iter()
            .map(|app| Started::of(app, here.apps.get(&app.id)))
            .collect();
        for app in &library.manual_apps {
            let user = library.apps.get(&app.id).filter(|_| is_added(&app.id));
            let started = Started::of(app, user);
            if !mine.contains(&started) {
                let command = command(
                    language,
                    Some(started.target),
                    started.arguments,
                    started.working_directory,
                );
                add(one_line(&app.name), command, started.as_admin);
            }
        }
        let mine = self.settings.current();
        let mine: HashSet<_> = mine.extra_folders.iter().map(|f| chars::upper(f)).collect();
        for folder in unique_by(settings.extra_folders.iter(), |f| chars::upper(f)) {
            if !mine.contains(&chars::upper(folder)) {
                add(
                    language.text("Folder to search").into(),
                    command(language, Some(folder), None, None),
                    false,
                );
            }
        }
        found
    }

    /// Once a day. If it fails, that is only in the log.
    pub fn backup_if_due(&self) {
        let _working = lock(&self.working);
        let result = self.new_path(&DAILY).and_then(|today| {
            if !today.exists() {
                self.write(&today)?;
                self.prune(&DAILY);
            }
            Ok(())
        });
        if let Err(error) = result {
            log::warn(format_args!("The daily backup failed: {error}"));
        }
    }

    /// Newest first.
    pub fn list(&self) -> Vec<BackupFile> {
        let all = [DAILY, BEFORE_IMPORT]
            .into_iter()
            .flat_map(|kind| self.find(&kind));
        let mut list: Vec<_> = all
            .map(|(path, stamp)| BackupFile {
                when: written(&path, stamp).unwrap_or(Moment::local(stamp)),
                path,
            })
            .collect();
        list.sort_by(|a, b| b.when.cmp(&a.when).then_with(|| b.path.cmp(&a.path)));
        list
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let export = Export {
            format: FORMAT,
            schema: SCHEMA,
            exported_at: (self.clock)(),
            settings: &self.settings.current(),
            library: &self.library.data(),
            packs: &self.packs.data().packs,
        };
        file::export(path, &export)
    }

    fn new_path(&self, kind: &Kind) -> io::Result<PathBuf> {
        let stamp = (self.clock)()
            .wall()
            .format(kind.stamp)
            .map_err(io::Error::other)?;
        Ok(self.folder.join(format!("{}{stamp}.json", kind.prefix)))
    }

    fn prune(&self, kind: &Kind) {
        let mut found = self.find(kind);
        found.sort_by_key(|(_, stamp)| Reverse(*stamp));
        for (path, _) in found.iter().skip(kind.kept) {
            if let Err(error) = fs::remove_file(path) {
                log::warn(format_args!(
                    "Could not delete the old backup {}: {error}",
                    path.display()
                ));
            }
        }
    }

    /// Only files whose whole name is one of ours: what the user put there is neither listed nor deleted.
    fn find(&self, kind: &Kind) -> Vec<(PathBuf, PrimitiveDateTime)> {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        files
            .filter_map(|file| {
                let name = file.file_name().into_string().ok()?;
                let is_ours = chars::starts_ignoring_case(&name, kind.prefix)
                    && chars::ends_ignoring_case(&name, ".json");
                let end = name.len().checked_sub(".json".len())?;
                let stamp = name.get(kind.prefix.len()..end).filter(|_| is_ours)?;
                // Not "+2026" or "-2026", which are years as well.
                let has_year = stamp.bytes().take(4).all(|b| b.is_ascii_digit());
                let stamp = (kind.read)(stamp, kind.stamp).filter(|_| has_year)?;
                Some((file.path(), stamp))
            })
            .collect()
    }
}

/// Also after quotes are taken off and %variables% are filled in, as is done when the path is used: `%LOGONSERVER%.a.b\c` is on a server.
fn may_be_on_server(path: &str) -> bool {
    let path = path.trim_start_matches(|c: char| c == '"' || c.is_whitespace());
    is_on_server(path) || path.starts_with(['%', '\\', '/'])
}

/// The name of a daily backup only has the day. The file knows the time, unless it was copied since.
fn written(path: &Path, stamp: PrimitiveDateTime) -> Option<Moment> {
    let modified = Moment::of_file(fs::metadata(path).ok()?.modified().ok()?)?;
    (stamp.time() == Time::MIDNIGHT && modified.wall().date() == stamp.date()).then_some(modified)
}

/// On one line, without anything that cannot be seen: nothing in it can pose as another line, turn the direction of writing around, or
/// push the interesting part out of sight. If it is long, its middle is left out.
fn one_line(text: &str) -> String {
    let text = text.chars().filter(|&c| !chars::is_invisible(c));
    let text: String = text
        .map(|c| if chars::is_empty_sign(c) { ' ' } else { c })
        .collect();
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = line.chars().count();
    match count.checked_sub(LONGEST_START + LONGEST_END) {
        None | Some(0) => line,
        Some(hidden) => {
            let start: String = line.chars().take(LONGEST_START).collect();
            let end: String = line.chars().skip(LONGEST_START + hidden).collect();
            format!("{start}… (+{hidden}) …{end}")
        }
    }
}

/// Each part is shortened by itself, so that a long one cannot hide the next.
fn command(
    language: Language,
    target: Option<&str>,
    arguments: Option<&str>,
    folder: Option<&str>,
) -> String {
    let part = |text| match one_line(text) {
        line if line.is_empty() => "□".into(),
        line => line,
    };
    let target = target.map_or_else(|| language.text("(its own program)").into(), part);
    let folder = folder.map(|f| language.fill("(in {0})", &[Part::Text(&part(f))]));
    let parts = [Some(target), arguments.map(part), folder];
    let line = parts.into_iter().flatten().collect::<Vec<_>>().join(" ");
    match language {
        Language::English => line,
        // Keeps a command running from left to right, even if it begins with an Arabic word.
        Language::Arabic => format!("{LEFT_TO_RIGHT}{line}"),
    }
}

/// Cleaned as it will be stored, or a sign that is cleaned away later could hide something from the review. What means nothing in the
/// settings of the file becomes what is set here.
fn read_export(
    path: &Path,
    here: &Settings,
) -> Result<(Settings, LibraryData, Option<Vec<Pack>>), ImportError> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(LARGEST_IMPORT + 1)
        .read_to_end(&mut bytes)?;
    // Every value but the first follows one of these.
    let values = bytes.iter().filter(|b| matches!(b, b',' | b'[' | b'{'));
    if bytes.len() as u64 > LARGEST_IMPORT || values.count() > MOST_VALUES {
        return Err(ImportError::NotAnExport);
    }
    let Some((root, mut reader)) = reading::parse(&bytes) else {
        // A file that is cut off still starts like an export. "Not an export" would send the user looking for another file.
        let name = format!("\"{FORMAT}\"");
        let start = &bytes[..bytes.len().min(256)];
        let looks_like_one = start
            .windows(name.len())
            .any(|part| part == name.as_bytes());
        return Err(if looks_like_one {
            ImportError::Damaged
        } else {
            ImportError::NotAnExport
        });
    };
    let root = root
        .as_object()
        .filter(|root| root.get("format").and_then(Value::as_str) == Some(FORMAT))
        .ok_or(ImportError::NotAnExport)?;
    check_schema(root, SCHEMA)?;
    let part = |name| {
        root.get(name)
            .and_then(Value::as_object)
            .ok_or(ImportError::Damaged)
    };
    let (settings, library) = (part("settings")?, part("library")?);
    // Or an export that lost what was in it would delete everything here.
    if !library.get("apps").is_some_and(Value::is_object) {
        return Err(ImportError::Damaged);
    }
    check_schema(settings, Settings::CURRENT_SCHEMA)?;
    check_schema(library, LibraryData::CURRENT_SCHEMA)?;

    let is_dated = root
        .get("exportedAt")
        .is_none_or(|at| at.as_str().and_then(Moment::parse).is_some());
    let (new_settings, new_library) = (reader.settings(settings, here), reader.library(library));
    let packs = reader.packs(root);
    let is_whole = is_dated && reader.dropped().is_empty() && is_complete(settings, library);
    if is_whole {
        Ok((
            settings::sanitize(new_settings, here),
            rules::sanitize(new_library),
            packs,
        ))
    } else {
        Err(ImportError::Damaged)
    }
}

fn check_schema(of: &Map<String, Value>, newest: i32) -> Result<(), ImportError> {
    let number = of
        .get("schema")
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok());
    match number {
        Some(number) if number > newest => Err(ImportError::TooNew),
        Some(1..) => Ok(()),
        _ => Err(ImportError::Damaged),
    }
}

/// NaRa never writes null into a list or a blank id, so one of them means that the file is broken. What is merely odd, such as an id
/// that is there twice or a colour that is none, is cleaned as it is with every start.
fn is_complete(settings: &Map<String, Value>, library: &Map<String, Value>) -> bool {
    let is_text = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .is_some_and(|t| !is_blank(Some(t)))
    };
    let are_ids = |ids: &Value| {
        ids.as_array()
            .is_some_and(|ids| ids.iter().all(|id| is_text(Some(id))))
    };
    // A list that is missing in one of them is no list that this version wrote, and an older one did not have it.
    let are_ids_or_none =
        |of: &Value, name: &str| of.get(name).is_none_or(|ids| ids.is_null() || are_ids(ids));
    let all_have = |name: &str, texts: &[&str]| {
        library.get(name).is_none_or(|items| {
            let mut items = items.as_array().into_iter().flatten();
            !library[name].is_null()
                && items.all(|item| texts.iter().all(|text| is_text(item.get(text))))
        })
    };

    let apps = library.get("apps").and_then(Value::as_object);
    settings
        .get("extraFolders")
        .is_none_or(|folders| !folders.is_null())
        && apps.is_some_and(|apps| {
            apps.iter().all(|(id, app)| {
                let is_counted = app
                    .get("launchCount")
                    .and_then(Value::as_i64)
                    .is_none_or(|count| count >= 0);
                !is_blank(Some(id)) && app.is_object() && is_counted && are_ids_or_none(app, "keys")
            })
        })
        && ["favoriteOrder", "customOrder"]
            .iter()
            .all(|name| library.get(*name).is_none_or(are_ids))
        && all_have("collections", &["id", "name"])
        && library
            .get("collections")
            .and_then(Value::as_array)
            .is_none_or(|collections| collections.iter().all(|c| are_ids_or_none(c, "appIds")))
        && all_have("customCategories", &["id", "name"])
        && all_have("manualApps", &["id", "name", "target"])
        && all_have("archivedShortcuts", &["originalPath", "archivedPath"])
}

/// The archive is about files on this PC. With the list of another PC, the shortcuts that are archived here would be stranded.
fn merge_archived(
    here: &[ArchivedShortcut],
    imported: Vec<ArchivedShortcut>,
) -> Vec<ArchivedShortcut> {
    let known: HashSet<_> = here
        .iter()
        .map(|s| chars::upper(&s.archived_path))
        .collect();
    let is_usable = |s: &ArchivedShortcut| {
        let path = s.archived_path.as_str();
        !known.contains(&chars::upper(path))
            && is_shortcut(path)
            && !is_on_server(path)
            && Path::new(path).is_file()
    };
    here.iter()
        .cloned()
        .chain(imported.into_iter().filter(is_usable))
        .collect()
}

/// Nothing else is ever archived. "Put back" moves these files, so a file from somebody else must not be able to name a document.
fn is_shortcut(path: &str) -> bool {
    [".lnk", ".url", ".appref-ms"]
        .iter()
        .any(|ending| chars::ends_ignoring_case(path, ending))
}
