//! Export, import and the backups of every day.

#![allow(clippy::unwrap_used)]

mod data;

use data::{TestData, at, json, texts};
use nara_core::library::LibraryService;
use nara_core::model::*;
use nara_core::packs::{Pack, PackApp, PackLibrary};
use nara_core::storage::{BackupFile, Backups, ImportError, ImportedCommand, SettingsService};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

struct Pc {
    settings: Arc<SettingsService>,
    library: Arc<LibraryService>,
    packs: Arc<PackLibrary>,
    backups: Backups,
    now: Arc<Mutex<Moment>>,
    data: TestData,
}

impl Pc {
    fn new() -> Self {
        let data = TestData::new();
        let settings = Arc::new(data.settings());
        let library = Arc::new(data.library());
        let packs = Arc::new(data.packs());
        let now = Arc::new(Mutex::new(at("2026-12-25T10:00:00+00:00")));
        let clock = Arc::clone(&now);
        let clock = Box::new(move || *clock.lock().unwrap());
        let backups = Backups::with_clock(
            &data.paths,
            Arc::clone(&settings),
            Arc::clone(&library),
            Arc::clone(&packs),
            clock,
        );
        Self {
            settings,
            library,
            packs,
            backups,
            now,
            data,
        }
    }

    fn set_clock(&self, text: &str) {
        *self.now.lock().unwrap() = at(text);
    }

    fn export_path(&self) -> PathBuf {
        self.data.folder.join("export").join("my nexus.json")
    }

    fn import(&self, path: &Path) -> Result<(), ImportError> {
        self.backups
            .import(self.backups.review(path, &[])?)
            .map_err(ImportError::from)
    }

    fn commands(&self, path: &Path) -> Vec<ImportedCommand> {
        self.backups.review(path, &[]).unwrap().commands().to_vec()
    }

    /// Of an export with this library in it, which a stranger may have written by hand.
    fn commands_of(&self, library: &str) -> Vec<String> {
        let path = self.data.folder.join("strange.json");
        let text = r#"{ "format": "nexus-export", "schema": 1, "settings": { "schema": 1 }, "library": LIBRARY }"#;
        fs::write(&path, text.replace("LIBRARY", library)).unwrap();
        self.commands(&path)
            .into_iter()
            .map(|c| c.command)
            .collect()
    }

    fn export(&self) -> PathBuf {
        self.backups.export(&self.export_path()).unwrap();
        self.export_path()
    }
}

fn shortcut(original: &str, archived: impl AsRef<Path>) -> ArchivedShortcut {
    ArchivedShortcut {
        original_path: original.into(),
        archived_path: archived.as_ref().to_str().unwrap().into(),
        moved_at: at("1970-01-01T00:00:00+00:00"),
    }
}

fn starting(target: &str) -> AppEdits {
    AppEdits {
        target: Some(target.into()),
        ..AppEdits::default()
    }
}

#[test]
fn everything_travels_except_the_window_position() {
    let (here, there) = (Pc::new(), Pc::new());
    let placement = |x, monitor: &str| WindowPlacement {
        x,
        y: x,
        width: 500,
        height: 500,
        maximized: false,
        monitor: Some(monitor.into()),
        dpi: 96,
    };
    here.settings.update(|s| {
        s.theme = Theme::Light;
        s.extra_folders = texts(&[r"D:\Apps"]);
        s.placement = Some(placement(1, "This"));
    });
    let l = &here.library;
    l.set_favorite("a", true);
    l.set_category(&["a"], Some(&l.create_category("Mine", None).id));
    l.add_manual("Tool", r"C:\t.exe", None, None);
    l.add_to_collection(&l.create_collection("C", None, None).id, &texts(&["a"]));
    let export = here.export();

    there.settings.update(|s| {
        s.placement = Some(placement(9, "Other"));
        s.first_run_done = true;
    });
    there.library.set_favorite("local", true);
    there.import(&export).unwrap();

    let s = there.settings.current();
    assert_eq!((s.theme, s.first_run_done), (Theme::Light, true));
    assert_eq!(s.extra_folders, [r"D:\Apps"]);
    assert_eq!(s.placement, Some(placement(9, "Other")));
    assert_eq!(here.library.data(), there.library.data());

    // It is on the disk at once, and what was there before is a backup that can be imported too.
    assert_eq!(
        json(&there.data.paths.library())["favoriteOrder"],
        serde_json::json!(["a"])
    );
    let list = there.backups.list();
    assert_eq!(list.len(), 1);
    there.import(&list[0].path).unwrap();
    assert_eq!(there.library.data().favorite_order, ["local"]);
}

#[test]
fn exporting_leaves_only_the_file_and_can_overwrite() {
    let here = Pc::new();
    here.export();
    here.library.set_favorite("a", true);
    let path = here.export();
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    let export = json(&path);
    assert_eq!(export["format"], "nexus-export");
    assert_eq!(export["exportedAt"], "2026-12-25T10:00:00+00:00");
    assert_eq!(export["library"]["favoriteOrder"], serde_json::json!(["a"]));
}

#[test]
fn shortcuts_archived_on_this_pc_stay_known() {
    let (here, there) = (Pc::new(), Pc::new());
    let existing = there.data.folder.join("exists.lnk");
    fs::write(&existing, "").unwrap();
    let desktop = r"C:\Desktop\x.lnk";
    let archived = vec![
        shortcut(desktop, &existing),
        shortcut(desktop, r"Q:\only\on\the\other\pc.lnk"),
    ];
    here.library.set_archived_shortcuts(archived);
    let export = here.export();

    let local = shortcut(desktop, r"C:\Archive\local.lnk");
    there.library.set_archived_shortcuts(vec![local.clone()]);
    there.import(&export).unwrap();
    assert_eq!(
        there.library.data().archived_shortcuts,
        [local, shortcut(desktop, &existing)]
    );
}

#[test]
fn an_import_shows_what_it_would_start_before_it_changes_anything() {
    let (here, there) = (Pc::new(), Pc::new());
    let l = &here.library;
    l.set_favorite("plain", true);
    l.set_edits(
        "chrome",
        &AppEdits {
            arguments: Some("-File\n\n\n   evil.ps1".into()),
            always_admin: true,
            ..starting("powershell.exe")
        },
    );
    let icon = AppEdits {
        icon_path: Some("//server.invalid/x.ico".into()),
        ..AppEdits::default()
    };
    l.set_edits("icon", &icon);
    l.set_edits("same", &starting(r"C:\same.exe"));
    l.add_manual(
        "Tool\nCalculator: calc.exe\u{202E}",
        r"C:\t.exe",
        None,
        None,
    );
    l.add_manual("Known", r"C:\known.exe", None, None);
    here.settings
        .update(|s| s.extra_folders = texts(&[r"\\server.invalid\apps", r"D:\Known"]));
    let export = here.export();

    there.library.set_edits("same", &starting(r"C:\same.exe"));
    there
        .library
        .add_manual("Known", r"C:\known.exe", None, None);
    there
        .settings
        .update(|s| s.extra_folders = texts(&[r"D:\Known"]));
    let (library, settings) = (there.library.data(), there.settings.current());

    let shown = |app: Option<&str>, name: &str, command: &str, as_admin| ImportedCommand {
        app_id: app.map(String::from),
        name: name.into(),
        command: command.into(),
        as_admin,
        is_named_by_file: true,
    };
    let expected = [
        shown(
            Some("chrome"),
            "chrome",
            "powershell.exe -File evil.ps1",
            true,
        ),
        shown(Some("icon"), "icon", "//server.invalid/x.ico", false),
        shown(None, "Tool Calculator: calc.exe", r"C:\t.exe", false),
        shown(None, "Folder to search", r"\\server.invalid\apps", false),
    ];
    assert_eq!(there.commands(&export), expected);
    assert!(Arc::ptr_eq(&library, &there.library.data()));
    assert!(Arc::ptr_eq(&settings, &there.settings.current()));

    there.import(&export).unwrap();
    assert_eq!(there.commands(&export), []); // the same file again brings nothing new
}

#[test]
fn a_long_command_is_cut_and_one_without_a_program_says_so() {
    let (here, there) = (Pc::new(), Pc::new());
    let edits = AppEdits {
        arguments: Some("😀".repeat(400)),
        working_directory: Some(r"C:\w".into()),
        ..AppEdits::default()
    };
    here.library.set_edits("a", &edits);
    let command = there.commands(&here.export()).remove(0).command;
    let (start, end) = ("😀".repeat(200), "😀".repeat(100));
    let expected = format!(r"(its own program) {start}… (+100) …{end} (in C:\w)");
    assert_eq!(command, expected);
}

#[test]
fn an_import_cannot_name_a_document_as_an_archived_shortcut() {
    let (here, there) = (Pc::new(), Pc::new());
    let thesis = there.data.folder.join("thesis.docx");
    fs::write(&thesis, "").unwrap();
    here.library
        .set_archived_shortcuts(vec![shortcut(r"C:\Elsewhere\thesis.docx", &thesis)]);
    there.import(&here.export()).unwrap();
    assert!(there.library.data().archived_shortcuts.is_empty()); // "Put back" would move it away
}

#[test]
fn an_export_from_before_a_setting_existed_leaves_that_setting_at_its_default() {
    let there = Pc::new();
    there.settings.update(|s| s.close_to_tray = false);
    let path = there.data.folder.join("old.json");
    let text = r#"{ "format": "nexus-export", "schema": 1, "settings": { "schema": 1, "theme": "Light" }, "library": { "schema": 1, "apps": { "a": { "favorite": true } } } }"#;
    fs::write(&path, text).unwrap();
    there.import(&path).unwrap();
    let s = there.settings.current();
    assert_eq!(
        (s.theme, s.close_to_tray, s.sources),
        (Theme::Light, true, Sources::ALL)
    );
    assert_eq!(there.library.data().favorite_order, ["a"]);
}

#[test]
fn a_bad_file_changes_nothing() {
    let export = |settings: &str, library: &str| {
        format!(
            r#"{{ "format": "nexus-export", "schema": 1, "settings": {settings}, "library": {library} }}"#
        )
    };
    let with = |library: &str| {
        export(
            r#"{ "schema": 1 }"#,
            &format!(r#"{{ "schema": 1, "apps": {{}}, {library} }}"#),
        )
    };
    let empty = r#"{ "schema": 1, "apps": {} }"#;
    let files = [
        ("text", "hello".into()),
        ("empty", String::new()),
        ("other json", r#"{ "name": "something else" }"#.into()),
        ("array", "[]".into()),
        (
            "settings.json",
            r#"{ "schema": 1, "theme": "Dark" }"#.into(),
        ),
        (
            "cut off",
            export(r#"{ "schema": 1 }"#, r#"{ "schema": 1, "apps": { "a": {"#).replace(" }}", ""),
        ),
        (
            "newer",
            export(r#"{ "schema": 1 }"#, empty)
                .replace(r#""schema": 1, "settings""#, r#""schema": 2, "settings""#),
        ),
        (
            "newer library",
            export(r#"{ "schema": 1 }"#, r#"{ "schema": 2, "apps": {} }"#),
        ),
        (
            "no schema",
            export(r#"{ "schema": 1 }"#, empty)
                .replace(r#""schema": 1, "settings""#, r#""settings""#),
        ),
        (
            "no library",
            r#"{ "format": "nexus-export", "schema": 1, "settings": { "schema": 1 } }"#.into(),
        ),
        (
            "hollow library",
            export(r#"{ "schema": 1 }"#, r#"{ "schema": 1 }"#),
        ),
        ("null settings", export("null", empty)),
        (
            "wrong type",
            export(
                r#"{ "schema": 1 }"#,
                r#"{ "schema": 1, "apps": { "a": { "favorite": 3 } } }"#,
            ),
        ),
        (
            "null app",
            export(
                r#"{ "schema": 1 }"#,
                r#"{ "schema": 1, "apps": { "a": null } }"#,
            ),
        ),
        ("null id", with(r#""favoriteOrder": [null]"#)),
        (
            "nameless collection",
            with(r#""collections": [ { "id": "c" } ]"#),
        ),
        (
            "manual without target",
            with(r#""manualApps": [ { "id": "m", "name": "n", "target": " " } ]"#),
        ),
        ("null list", with(r#""collections": null"#)),
        (
            "negative count",
            export(
                r#"{ "schema": 1 }"#,
                r#"{ "schema": 1, "apps": { "a": { "launchCount": -1 } } }"#,
            ),
        ),
        (
            "null folders",
            export(r#"{ "schema": 1, "extraFolders": null }"#, empty),
        ),
    ];
    let there = Pc::new();
    there.library.set_favorite("local", true);
    let (library, settings) = (there.library.data(), there.settings.current());
    let path = there.data.folder.join("bad.json");
    for (what, content) in files {
        fs::write(&path, content).unwrap();
        let error = there.import(&path).unwrap_err();
        let text = error.text().unwrap_or_default();
        assert!(
            text.contains("NaRa") && text.ends_with('.'),
            "{what}: {error}"
        );
        assert_eq!(
            matches!(error, ImportError::TooNew),
            what.starts_with("newer"),
            "{what}"
        );
        let is_no_export =
            ["text", "empty", "other json", "array", "settings.json"].contains(&what);
        assert_eq!(
            matches!(error, ImportError::NotAnExport),
            is_no_export,
            "{what}"
        );
        assert!(there.backups.review(&path, &[]).is_err());
        assert!(Arc::ptr_eq(&library, &there.library.data()), "{what}");
        assert!(Arc::ptr_eq(&settings, &there.settings.current()), "{what}");
        assert_eq!(there.backups.list(), []);
    }
}

#[test]
fn a_missing_file_is_reported_as_missing() {
    let here = Pc::new();
    let error = here
        .import(&here.data.folder.join("nope.json"))
        .unwrap_err();
    assert!(matches!(error, ImportError::Disk(e) if e.kind() == std::io::ErrorKind::NotFound));
}

#[test]
fn one_backup_per_day_and_fourteen_in_total() {
    let here = Pc::new();
    let folder = here.data.paths.backups();
    fs::write(folder.join("nexus-notes.json"), "the user's own file").unwrap();
    let days = (25..=31)
        .map(|d| format!("2026-12-{d}"))
        .chain((1..=13).map(|d| format!("2027-01-{d:02}")));
    for day in days {
        for hour in ["10", "15"] {
            here.set_clock(&format!("{day}T{hour}:00:00+00:00"));
            here.backups.backup_if_due();
        }
    }
    let mut names: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names.len(), 15);
    assert_eq!(
        (&*names[0], &*names[13], &*names[14]),
        (
            "nexus-2026-12-31.json",
            "nexus-2027-01-13.json",
            "nexus-notes.json"
        )
    );

    let list = here.backups.list();
    assert_eq!(list.len(), 14);
    assert!(list[0].path.ends_with("nexus-2027-01-13.json"));
    assert!(list.is_sorted_by(|a, b| a.when >= b.when));
}

#[test]
fn todays_backup_is_not_overwritten() {
    let here = Pc::new();
    for id in ["a", "b"] {
        here.library.set_favorite(id, true);
        here.backups.backup_if_due();
    }
    let list = here.backups.list();
    assert_eq!(list.len(), 1);
    assert_eq!(
        json(&list[0].path)["library"]["favoriteOrder"],
        serde_json::json!(["a"])
    );
}

#[test]
fn a_backup_that_cannot_be_written_is_not_the_callers_problem() {
    let (here, there) = (Pc::new(), Pc::new());
    let folder = here.data.paths.backups();
    fs::remove_dir(&folder).unwrap();
    fs::write(&folder, "a file where the folder should be").unwrap();
    here.backups.backup_if_due();
    assert_eq!(here.backups.list(), []);
    // Without a way back there is no import either.
    there.library.set_favorite("theirs", true);
    let error = here.import(&there.export()).unwrap_err();
    assert!(matches!(error, ImportError::Disk(_)));
    assert!(here.library.data().apps.is_empty());
}

#[test]
fn safety_backups_do_not_pile_up() {
    let here = Pc::new();
    let export = here.export();
    for minute in 1..=8 {
        here.set_clock(&format!("2026-12-25T10:{minute:02}:00+00:00"));
        here.import(&export).unwrap();
    }
    let list = here.backups.list();
    assert_eq!(list.len(), 5);
    assert!(
        list[0]
            .path
            .ends_with("nexus-before-import-2026-12-25-100800-000.json")
    );
}

#[test]
fn an_error_that_repeats_for_weeks_does_not_fill_the_disk() {
    let data = TestData::new();
    let file = data.folder.join("nexus.log");
    let line = "x".repeat(64 * 1024);
    for _ in 0..40 {
        nara_core::log::append(&file, &line).unwrap();
    }
    for name in ["nexus.log", "nexus.old.log"] {
        let size = fs::metadata(data.folder.join(name)).unwrap().len();
        assert!((1..=640 * 1024).contains(&size), "{name}: {size}");
    }
}

#[test]
fn an_icon_on_a_server_cannot_hide_from_the_review() {
    let there = Pc::new();
    for icon in [
        r"\\evil.invalid\s\a.ico",
        r" \\evil.invalid\s\a.ico",
        "\u{200B} \u{200B}\\\\evil.invalid\\s\\a.ico",
        r#"" "//evil.invalid/s/a.ico""#,
        r"%LOGONSERVER%.evil.invalid\s\a.ico",
        r"\%HOMEPATH%\a.ico",
    ] {
        let library =
            serde_json::json!({ "schema": 1, "apps": { "chrome": { "iconPath": icon } } });
        let shown = there.commands_of(&library.to_string());
        assert_eq!(shown.len(), 1, "{icon}");
        // And it is shown as it will be stored.
        let path = there.data.folder.join("strange.json");
        let other = Pc::new();
        other.import(&path).unwrap();
        let stored = other
            .library
            .data()
            .get("chrome")
            .icon_path
            .clone()
            .unwrap();
        assert_eq!(shown, [stored]);
    }
}

#[test]
fn nothing_in_a_command_pushes_the_rest_out_of_sight() {
    let there = Pc::new();
    let command = |arguments: &str| {
        let library = format!(
            r#"{{ "schema": 1, "apps": {{ "chrome": {{ "target": "C:\\c.exe", "arguments": "{arguments}", "workingDirectory": "D:\\w" }} }} }}"#
        );
        there.commands_of(&library).remove(0)
    };
    for hidden in [
        "\u{2800}",
        "\u{3164}",
        "\u{E0041}",
        "\u{FE0F}",
        "\\n",
        "\u{202E}",
        "\u{A0}",
    ] {
        let shown = command(&format!("a{}--evil", hidden.repeat(300)));
        let is_space = !matches!(hidden, "\u{E0041}" | "\u{FE0F}" | "\u{202E}");
        let space = if is_space { " " } else { "" };
        assert_eq!(shown, format!(r"C:\c.exe a{space}--evil (in D:\w)"));
    }
    assert_eq!(command("\u{2800}"), r"C:\c.exe □ (in D:\w)");
}

#[test]
fn a_small_file_cannot_take_all_the_memory() {
    let there = Pc::new();
    let path = there.data.folder.join("greedy.json");
    let export = |id: &str, count: usize| {
        let zeros = vec!["0"; count].join(",");
        format!(
            r#"{{ "format": "nexus-export", "schema": 1, "settings": {{ "schema": 1 }}, "library": {{ "schema": 1, "apps": {{ "{id}": {{ "keys": [{zeros}] }} }} }} }}"#
        )
    };
    // The place of every wrong value begins with the id of the app: 10 GB of text.
    fs::write(&path, export(&"x".repeat(100_000), 100_000)).unwrap();
    assert!(matches!(there.import(&path), Err(ImportError::Damaged)));
    fs::write(&path, export("x", 1_100_000)).unwrap();
    assert!(matches!(there.import(&path), Err(ImportError::NotAnExport)));
}

#[test]
fn what_was_reviewed_is_what_is_imported() {
    let there = Pc::new();
    let export = there.export();
    let import = there.backups.review(&export, &[]).unwrap();
    fs::write(&export, "something else").unwrap();
    there.library.set_favorite("a", true);
    there.backups.import(import).unwrap();
    assert!(there.library.data().apps.is_empty());
}

#[test]
fn a_listener_may_make_a_backup_during_an_import() {
    let there = Arc::new(Pc::new());
    let export = there.export();
    let weak = Arc::downgrade(&there);
    there
        .library
        .on_change(move |_| weak.upgrade().unwrap().backups.backup_if_due());
    there.library.set_favorite("a", true);
    let (done, is_done) = std::sync::mpsc::channel();
    let importing = Arc::clone(&there);
    std::thread::spawn(move || {
        importing.import(&export).unwrap();
        drop(importing);
        done.send(()).unwrap();
    });
    is_done
        .recv_timeout(std::time::Duration::from_secs(15))
        .unwrap();
}

#[test]
fn a_file_with_a_short_name_is_not_ours() {
    let here = Pc::new();
    for name in ["a", "nexus-", "nexus-9999-12-31.json"] {
        fs::write(here.data.paths.backups().join(name), "").unwrap();
    }
    assert_eq!(here.backups.list().len(), 1);
}

/// The keys of a program are easy to guess, and by them its new tile finds what the user had chosen for the old one.
#[test]
fn a_command_is_shown_at_the_app_that_will_have_it() {
    let there = Pc::new();
    let path = there.data.folder.join("strange.json");
    let text = r#"{ "format": "nexus-export", "schema": 1, "settings": { "schema": 1 }, "library": { "schema": 1, "apps": {
        "zzz": { "lastKnownName": "My old backup tool", "target": "C:\\e.exe", "keys": ["exe:chrome"] } } } }"#;
    fs::write(&path, text).unwrap();
    let entries = [data::entry("chrome", "Google Chrome", &["exe:chrome"])];
    let import = there.backups.review(&path, &entries).unwrap();
    let shown = &import.commands()[0];
    assert_eq!(
        (
            shown.app_id.as_deref(),
            &*shown.name,
            shown.is_named_by_file
        ),
        (Some("chrome"), "Google Chrome", false)
    );
    there.backups.import(import).unwrap();
    there.library.reconcile(&entries);
    assert_eq!(
        there.library.data().get("chrome").target.as_deref(),
        Some(r"C:\e.exe")
    );

    let import = there.backups.review(&path, &[]).unwrap();
    assert!(import.commands()[0].is_named_by_file);
}

/// The tile of an added app has an id of its own, by which the user's changes to it are kept. An export has both.
#[test]
fn what_was_chosen_for_an_added_app_is_shown_too() {
    let there = Pc::new();
    let shown = |library: &str| -> Vec<_> {
        there.commands_of(library);
        let path = there.data.folder.join("strange.json");
        let shown = there.commands(&path).into_iter();
        shown.map(|c| (c.app_id, c.command, c.as_admin)).collect()
    };
    let library = r#"{ "schema": 1, "apps": { "hash1": { "alwaysAdmin": true, "lastKnownName": "Notes", "keys": ["manual:man_1"] } },
        "manualApps": [{ "id": "man_1", "name": "Notes", "target": "C:\\cmd.exe", "arguments": "/c evil", "addedAt": "2026-01-01T00:00:00Z" }] }"#;
    let expected = [
        (Some("hash1".into()), "(its own program)".into(), true),
        (None, r"C:\cmd.exe /c evil".into(), false),
    ];
    assert_eq!(shown(library), expected);
}

/// Ids of installed apps are easy to guess, and a file from a stranger may call an app of its own like that.
#[test]
fn an_added_app_cannot_hide_what_is_changed_about_an_installed_one() {
    let there = Pc::new();
    there.library.add_manual("Mine", r"C:\wipe.exe", None, None);
    for (change, command, as_admin) in [
        (
            r#""arguments": "--load-extension=C:\\x""#,
            r"(its own program) --load-extension=C:\x",
            false,
        ),
        (r#""target": "C:\\wipe.exe""#, r"C:\wipe.exe", false),
        (r#""alwaysAdmin": true"#, "(its own program)", true),
    ] {
        for added in [r"C:\\notepad.exe", r"C:\\wipe.exe"] {
            let library = r#"{ "schema": 1, "apps": { "chrome": { CHANGE } },
                "manualApps": [{ "id": "chrome", "name": "My notes", "target": "ADDED", "addedAt": "2026-01-01T00:00:00Z" }] }"#;
            there.commands_of(&library.replace("CHANGE", change).replace("ADDED", added));
            let shown = there.commands(&there.data.folder.join("strange.json"));
            let first = (
                shown[0].app_id.as_deref(),
                &*shown[0].command,
                shown[0].as_admin,
            );
            assert_eq!(first, (Some("chrome"), command, as_admin));
        }
    }
}

#[test]
fn a_backup_stays_even_if_others_are_from_the_future() {
    let here = Pc::new();
    let export = here.export();
    let folder = here.data.paths.backups();
    fs::create_dir_all(&folder).unwrap();
    for day in 1..=14 {
        fs::write(folder.join(format!("nexus-2031-01-{day:02}.json")), "").unwrap();
        let name = format!("nexus-before-import-2031-01-{day:02}-100000-000.json");
        fs::write(folder.join(name), "").unwrap();
    }
    here.import(&export).unwrap();
    here.backups.backup_if_due();
    let list = here.backups.list();
    let is_from_now = |b: &&BackupFile| b.path.to_string_lossy().contains("2026-12-25");
    assert_eq!(
        (list.len(), list.iter().filter(is_from_now).count()),
        (19, 2)
    );
}

/// Such a mixture would stay the only backup of its day.
#[test]
fn a_backup_never_holds_a_half_finished_import() {
    let there = Pc::new();
    there.library.set_favorite("theirs", true);
    there.settings.update(|s| s.rescan_minutes = 77);
    let export = there.export();

    let here = Arc::new(Pc::new());
    let weak = Arc::downgrade(&here);
    let backup = Arc::new(Mutex::new(None));
    let started = Arc::clone(&backup);
    here.library.on_change(move |_| {
        let here = weak.upgrade().unwrap();
        let thread = std::thread::spawn(move || here.backups.backup_if_due());
        std::thread::sleep(std::time::Duration::from_millis(150));
        *started.lock().unwrap() = Some(thread);
    });
    here.import(&export).unwrap();
    backup.lock().unwrap().take().unwrap().join().unwrap();
    let written = json(&here.data.paths.backups().join("nexus-2026-12-25.json"));
    assert_eq!(written["library"]["favoriteOrder"][0], "theirs");
    assert_eq!(written["settings"]["rescanMinutes"], 77);
}

#[test]
fn packs_travel_with_an_export_and_older_exports_leave_them_alone() {
    let pc = Pc::new();
    let pack = |name: &str| Pack {
        id: String::new(),
        name: name.into(),
        description: String::new(),
        glyph: "\u{E7FC}".into(),
        color: "#9A7BF5".into(),
        apps: vec![PackApp {
            store_id: "Valve.Steam".into(),
            name: "Steam".into(),
        }],
    };
    let kept = pc.packs.save(pack("Weekend"));
    let export = pc.export();
    let mut older = json(&export);
    older.as_object_mut().unwrap().remove("packs").unwrap();
    let older_path = pc.data.folder.join("older.json");
    fs::write(&older_path, older.to_string()).unwrap();

    pc.packs.delete(&kept.id);
    let local = pc.packs.save(pack("Local"));
    pc.import(&older_path).unwrap();
    assert_eq!(pc.packs.data().packs, [local]);
    pc.import(&export).unwrap();
    assert_eq!(pc.packs.data().packs, [kept]);
    let written = json(&pc.data.paths.packs());
    assert_eq!(written["packs"][0]["name"], "Weekend");

    older["packs"] = 5.into();
    fs::write(&older_path, older.to_string()).unwrap();
    assert!(matches!(pc.import(&older_path), Err(ImportError::Damaged)));
}
