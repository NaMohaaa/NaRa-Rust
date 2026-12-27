//! settings.json, and what a settings value looks like.

#![allow(clippy::unwrap_used)]

mod data;

use data::{TestData, at, beside, eventually, json, texts};
use nara_core::language::Language;
use nara_core::library::LibraryService;
use nara_core::model::{
    Hotkey, Moment, Settings, SortMode, Source, Sources, Theme, WindowPlacement, parts,
};
use nara_core::storage::{Backups, SettingsService};
use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

fn lock_file(path: &Path) -> fs::File {
    OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path)
        .unwrap()
}

fn placement() -> WindowPlacement {
    WindowPlacement {
        x: 1,
        y: 2,
        width: 800,
        height: 600,
        maximized: true,
        monitor: Some("M1".into()),
        dpi: 144,
    }
}

#[test]
fn starts_with_defaults_and_writes_nothing_by_itself() {
    let data = TestData::new();
    assert_eq!(*data.settings().current(), Settings::default());
    assert!(!data.paths.settings().exists());
}

#[test]
fn changes_survive_a_restart() {
    let data = TestData::new();
    data.settings().update(|s| {
        s.theme = Theme::Light;
        s.extra_folders = texts(&[r"D:\Tools"]);
        s.placement = Some(placement());
    });
    let again = data.settings().current();
    assert_eq!(again.theme, Theme::Light);
    assert_eq!(again.extra_folders, [r"D:\Tools"]);
    assert_eq!(again.placement, Some(placement()));
}

#[test]
fn saves_on_its_own_a_moment_after_the_last_change() {
    let data = TestData::new();
    let file = data.paths.settings();
    let service = data.settings();
    for i in 1..=20 {
        service.update(|s| s.rescan_minutes = i);
    }
    assert!(!file.exists()); // it waits for more
    assert!(eventually(|| file.exists()));
    service.flush();
    assert_eq!(json(&file)["rescanMinutes"], 20);
    // The thread that saved is gone by now or soon. The next change is saved as well.
    fs::remove_file(&file).unwrap();
    service.update(|s| s.rescan_minutes = 21);
    assert!(eventually(|| file.exists()));
}

#[test]
fn constant_changes_cannot_postpone_saving_forever() {
    let data = TestData::new();
    let service = data.settings();
    let mut i = 0;
    assert!(eventually(|| {
        i += 1;
        service.update(|s| s.rescan_minutes = 1 + i % 1000);
        thread::sleep(Duration::from_millis(20));
        data.paths.settings().exists()
    }));
}

#[test]
fn hidden_parts_are_kept_and_a_broken_list_does_no_harm() {
    let data = TestData::new();
    let service = data.settings();
    let changes = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&changes);
    service.on_change(move |_| {
        counted.fetch_add(1, SeqCst);
    });
    service.update(|s| s.hidden_parts = vec![parts::row("Recent"), parts::category("games")]);
    service.update(|s| s.hidden_parts = texts(&["row:recent", "category:games"]));
    assert_eq!(changes.load(SeqCst), 1);
    assert!(!service.current().shows(&parts::row("recent")));
    assert!(!service.current().shows("CATEGORY:GAMES"));
    assert!(service.current().shows(parts::COLLECTIONS));

    service.flush();
    let again = data.settings();
    assert_eq!(
        again.current().hidden_parts,
        ["row:recent", "category:games"]
    );
    let long = "x".repeat(5000);
    again.update(|s| s.hidden_parts = texts(&["", "row:recent", "ROW:recent", &long]));
    assert_eq!(again.current().hidden_parts, ["row:recent"]);
}

#[test]
fn a_change_is_told_once_on_the_calling_thread_and_not_for_equal_settings() {
    let data = TestData::new();
    let service = data.settings();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let noted = Arc::clone(&calls);
    service.on_change(move |s| {
        noted
            .lock()
            .unwrap()
            .push((thread::current().id(), Arc::clone(s)))
    });

    service.update(|s| s.extra_folders = texts(&["A", "B"]));
    service.update(|s| s.extra_folders = texts(&["A", "B"]));
    service.update(|_| {});

    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, thread::current().id());
    assert!(Arc::ptr_eq(&calls[0].1, &service.current()));
}

#[test]
fn a_listener_may_update_again_and_nobody_ends_up_with_old_settings() {
    let data = TestData::new();
    let service = Arc::new(data.settings());
    let same = Arc::downgrade(&service);
    service.on_change(move |s| {
        if s.rescan_minutes == 5 {
            same.upgrade().unwrap().update(|x| x.rescan_minutes = 6);
        }
    });
    let last = Arc::new(AtomicI32::new(0));
    let noted = Arc::clone(&last);
    service.on_change(move |s| noted.store(s.rescan_minutes, SeqCst));
    service.update(|s| s.rescan_minutes = 5);
    assert_eq!(last.load(SeqCst), 6);
}

#[test]
fn a_failing_listener_does_not_stop_the_others_or_the_caller() {
    let data = TestData::new();
    let service = data.settings();
    let reached = Arc::new(AtomicUsize::new(0));
    let noted = Arc::clone(&reached);
    service.on_change(|_| panic!("boom, as it should"));
    service.on_change(move |_| noted.store(1, SeqCst));
    service.update(|s| s.hide_after_launch = true);
    assert_eq!(reached.load(SeqCst), 1);
}

#[test]
fn parallel_updates_lose_nothing() {
    let data = TestData::new();
    let service = data.settings();
    service.update(|s| s.rescan_minutes = 0);
    thread::scope(|threads| {
        for _ in 0..8 {
            threads.spawn(|| (0..200).for_each(|_| service.update(|s| s.rescan_minutes += 1)));
        }
    });
    assert_eq!(service.current().rescan_minutes, 1600);
    service.flush();
    assert_eq!(data.settings().current().rescan_minutes, 1600);
}

#[test]
fn unusable_values_become_defaults_and_the_rest_is_kept() {
    let data = TestData::new();
    let text = r#"{
        "schema": 1, "theme": 42, "backdrop": -1, "sort": "MostUsed", "accent": "reddish", "hotkey": "Shift+K", "rescanMinutes": -5,
        "sources": 1048579, "extraFolders": null, "hideAfterLaunch": true,
        "placement": { "x": 0, "y": 0, "width": 0, "height": 10, "maximized": false, "dpi": 96 }
    }"#;
    fs::write(data.paths.settings(), text).unwrap();
    let expected = Settings {
        sort: SortMode::MostUsed,
        sources: Sources::from_iter([Source::AppsFolder, Source::StartMenu]),
        hide_after_launch: true,
        ..Settings::default()
    };
    assert_eq!(*data.settings().current(), expected);
}

#[test]
fn a_value_of_the_wrong_type_or_an_unknown_name_costs_only_itself() {
    let data = TestData::new();
    let file = data.paths.settings();
    let text = r##"{ "schema": 1, "theme": "Neon", "rescanMinutes": "often", "extraFolders": ["C:\\A", 7], "accent": "#a1b2c3", "closeToTray": false }"##;
    fs::write(&file, text).unwrap();
    let s = data.settings().current();
    assert_eq!(
        (s.theme, s.rescan_minutes, s.close_to_tray),
        (Theme::Dark, 60, false)
    );
    assert_eq!(s.extra_folders, [r"C:\A"]);
    assert_eq!(s.accent, "#A1B2C3");
    assert!(beside(&file, ".damaged").exists());
}

#[test]
fn a_file_edited_by_hand_may_use_numbers_other_case_and_short_dates() {
    let data = TestData::new();
    let file = data.paths.settings();
    let text = r#"{ "schema": 1, "theme": "light", "sort": 2, "iconScale": "2", "sources": "startmenu, games", "lastUpdateCheck": "2026-12-26T10:00Z" }"#;
    fs::write(&file, text).unwrap();
    let s = data.settings().current();
    assert_eq!((s.theme, s.sort), (Theme::Light, SortMode::MostUsed));
    assert_eq!(s.icon_scale, nara_core::model::IconScale::Large);
    assert_eq!(
        s.sources,
        Sources::from_iter([Source::StartMenu, Source::Games])
    );
    assert_eq!(s.last_update_check, Some(at("2026-12-26T10:00:00+00:00")));
    assert!(!beside(&file, ".damaged").exists());
}

#[test]
fn bytes_that_are_no_text_cost_only_their_value() {
    let data = TestData::new();
    let file = data.paths.settings();
    let text = b"{ \"schema\": 1, \"theme\": \"Light\", \"extraFolders\": [\"C:\\\\Caf\xE9\", \"C:\\\\B\"] }";
    fs::write(&file, text).unwrap();
    let s = data.settings().current();
    assert_eq!(s.theme, Theme::Light);
    assert_eq!(s.extra_folders, [r"C:\B"]);
    assert!(beside(&file, ".damaged").exists());
}

#[test]
fn accent_is_normalised() {
    let data = TestData::new();
    let cases = [
        ("SYSTEM", "system"),
        (" #00ff7a ", "#00FF7A"),
        ("#12345", "#5B8CFF"),
        ("#GGGGGG", "#5B8CFF"),
        ("", "#5B8CFF"),
    ];
    for (given, expected) in cases {
        let service = data.settings();
        service.update(|s| s.accent = "#5B8CFF".into());
        service.update(|s| s.accent = given.into());
        assert_eq!(service.current().accent, expected);
    }
}

#[test]
fn label_colors_are_a_color_or_left_to_the_theme() {
    let data = TestData::new();
    let service = data.settings();
    for (given, expected) in [
        (Some(" #00ff7a "), Some("#00FF7A")),
        (Some("red"), None),
        (Some(""), None),
        (None, None),
    ] {
        service.update(|s| {
            s.sidebar_color = given.map(String::from);
            s.heading_color = given.map(String::from);
        });
        let s = service.current();
        assert_eq!(
            (s.sidebar_color.as_deref(), s.heading_color.as_deref()),
            (expected, expected)
        );
    }
}

#[test]
fn a_bad_update_keeps_the_previous_value_rather_than_the_default() {
    let data = TestData::new();
    let service = data.settings();
    service.update(|s| s.hotkey = "ctrl+shift+k".into());
    assert_eq!(service.current().hotkey, "Ctrl+Shift+K");
    service.update(|s| s.hotkey = "K".into());
    assert_eq!(service.current().hotkey, "Ctrl+Shift+K");
}

#[test]
fn a_truncated_file_is_restored_from_the_backup() {
    for damaged in [
        r#"{ "schema": 1, "theme": "Li"#,
        "",
        "\0\0\0\0\0\0\0\0",
        "[1, 2]",
    ] {
        let data = TestData::new();
        let file = data.paths.settings();
        {
            let service = data.settings();
            service.update(|s| s.theme = Theme::Light);
            service.flush();
            service.update(|s| s.theme = Theme::System);
        }
        fs::write(&file, damaged).unwrap();
        assert_eq!(data.settings().current().theme, Theme::Light);
        assert_eq!(
            fs::read_to_string(beside(&file, ".damaged")).unwrap(),
            damaged
        );
    }
}

#[test]
fn a_file_of_a_newer_version_is_kept_and_understood_as_far_as_possible() {
    let data = TestData::new();
    let file = data.paths.settings();
    let newer = r#"{ "schema": 7, "theme": "Light", "holograms": { "on": true } }"#;
    fs::write(&file, newer).unwrap();
    {
        let service = data.settings();
        assert_eq!(
            (service.current().theme, service.current().schema),
            (Theme::Light, 1)
        );
        service.update(|s| s.theme = Theme::Dark);
    }
    assert_eq!(fs::read_to_string(beside(&file, ".v7")).unwrap(), newer);
    assert_eq!(json(&file)["schema"], 1);
}

#[test]
fn settings_added_since_the_file_was_written_get_their_default() {
    let data = TestData::new();
    let file = data.paths.settings();
    fs::write(&file, r#"{ "schema": 1, "theme": "Light" }"#).unwrap();
    let expected = Settings {
        theme: Theme::Light,
        ..Settings::default()
    };
    assert_eq!(*data.settings().current(), expected);
    assert!(!beside(&file, ".damaged").exists());

    // The same for the version before it.
    fs::rename(&file, beside(&file, ".bak")).unwrap();
    assert_eq!(*data.settings().current(), expected);
}

#[test]
fn a_file_without_a_schema_is_kept_too() {
    let data = TestData::new();
    fs::write(data.paths.settings(), r#"{ "theme": "Light" }"#).unwrap();
    assert_eq!(data.settings().current().theme, Theme::Light);
    assert!(beside(&data.paths.settings(), ".vunknown").exists());
}

#[test]
fn a_byte_order_mark_is_not_damage() {
    let data = TestData::new();
    fs::write(
        data.paths.settings(),
        "\u{FEFF}{ \"schema\": 1, \"theme\": \"Light\" }",
    )
    .unwrap();
    assert_eq!(data.settings().current().theme, Theme::Light);
    assert!(!beside(&data.paths.settings(), ".damaged").exists());
}

#[test]
fn a_failed_save_is_retried_with_the_next_change() {
    let data = TestData::new();
    let file = data.paths.settings();
    let service = data.settings();
    service.update(|s| s.rescan_minutes = 1);
    service.flush();
    {
        let _locked = lock_file(&file);
        service.update(|s| s.rescan_minutes = 2);
        service.flush();
    }
    assert_eq!(json(&file)["rescanMinutes"], 1);
    service.update(|s| s.hide_after_launch = true);
    service.flush();
    let saved = json(&file);
    assert_eq!(saved["rescanMinutes"], 2);
    assert_eq!(saved["hideAfterLaunch"], true);
}

#[test]
fn a_file_that_cannot_be_read_at_start_is_set_aside_before_it_is_replaced() {
    let data = TestData::new();
    let file = data.paths.settings();
    let precious = r##"{ "schema": 1, "theme": "Light", "accent": "#010203" }"##;
    fs::write(&file, precious).unwrap();
    let service = {
        let _locked = lock_file(&file);
        data.settings()
    };
    service.update(|s| s.hide_after_launch = true);
    drop(service);
    assert_eq!(
        fs::read_to_string(beside(&file, ".unread")).unwrap(),
        precious
    );
}

#[test]
fn a_change_after_closing_is_still_saved() {
    let data = TestData::new();
    let service = data.settings();
    service.close();
    service.update(|s| s.rescan_minutes = 33);
    assert_eq!(json(&data.paths.settings())["rescanMinutes"], 33);
}

#[test]
fn the_version_before_the_last_save_is_kept() {
    let data = TestData::new();
    let file = data.paths.settings();
    let service = data.settings();
    for minutes in [1, 2, 3] {
        service.update(|s| s.rescan_minutes = minutes);
        service.flush();
    }
    assert_eq!(json(&file)["rescanMinutes"], 3);
    assert_eq!(json(&beside(&file, ".bak"))["rescanMinutes"], 2);
    assert!(!beside(&file, ".tmp").exists());
}

// ---- What NaRa notes down for itself ----

#[test]
fn notes_are_told_apart_from_settings_and_cleaned() {
    let plain = Settings::default();
    assert!(plain.update_check);
    let noted = Settings {
        last_update_check: Some(at("2026-12-25T10:00:00+00:00")),
        announced_update: Some("1.2.0".into()),
        placement: Some(placement()),
        ..plain.clone()
    };
    assert_eq!(noted.without_notes(), plain);
    let other = Settings {
        update_check: false,
        ..plain.clone()
    };
    assert_ne!(other.without_notes(), plain);

    let data = TestData::new();
    let service = data.settings();
    service.update(|s| s.announced_update = Some("1.2.0".into()));
    assert_eq!(service.current().announced_update.as_deref(), Some("1.2.0"));
    service.update(|s| s.announced_update = Some("nonsense".into()));
    assert_eq!(service.current().announced_update, None);
}

#[test]
fn settings_of_an_older_version_or_with_odd_notes_are_read() {
    let data = TestData::new();
    fs::write(data.paths.settings(), r#"{"schema":1}"#).unwrap();
    let old = data.settings().current();
    assert_eq!(
        (
            old.update_check,
            old.last_update_check,
            &old.announced_update
        ),
        (true, None, &None)
    );
    fs::write(
        data.paths.settings(),
        r#"{"schema":1,"updateCheck":false,"announcedUpdate":"١.٢.٠"}"#,
    )
    .unwrap();
    let odd = data.settings().current();
    assert_eq!((odd.update_check, &odd.announced_update), (false, &None));
}

#[test]
fn import_keeps_the_notes_of_this_pc() {
    let now = at("2026-12-25T10:00:00+00:00");
    // An import never makes NaRa go online again.
    for (here, in_file, after) in [
        (true, true, true),
        (false, true, false),
        (true, false, false),
    ] {
        let data = TestData::new();
        let settings = Arc::new(data.settings());
        let library = Arc::new(LibraryService::open(
            data.paths.library(),
            Language::English,
        ));
        let backups = Backups::with_clock(
            &data.paths,
            Arc::clone(&settings),
            library,
            Arc::new(data.packs()),
            Box::new(move || now),
        );
        let file = data.folder.join("export.json");
        settings.update(|s| {
            s.update_check = in_file;
            s.last_update_check = Some(now.add_days(365));
            s.announced_update = Some("9.0.0".into());
        });
        backups.export(&file).unwrap();
        settings.update(|s| {
            s.update_check = here;
            s.last_update_check = Some(now);
            s.announced_update = Some("1.2.0".into());
        });
        backups.import(backups.review(&file, &[]).unwrap()).unwrap();
        let s = settings.current();
        assert_eq!(
            (
                s.update_check,
                s.last_update_check,
                s.announced_update.as_deref()
            ),
            (after, Some(now), Some("1.2.0"))
        );
    }
}

// ---- Values ----

#[test]
fn hotkeys_round_trip() {
    for (text, expected) in [
        ("Alt+Space", "Alt+Space"),
        ("ctrl + shift + k", "Ctrl+Shift+K"),
        ("Win+Alt+F12", "Win+Alt+F12"),
        ("F9", "F9"),
        ("Ctrl+`", "Ctrl+`"),
    ] {
        let hotkey = Hotkey::parse(text).unwrap();
        assert_eq!(hotkey.to_string(), expected);
        assert_eq!(Hotkey::parse(expected), Some(hotkey));
    }
    for text in [
        "",
        "Alt",
        "K",
        "Shift+K",
        "Ctrl+K+L",
        "Ctrl+F99",
        "Ctrl+Banana",
    ] {
        assert_eq!(Hotkey::parse(text), None, "{text}");
    }
}

#[test]
fn a_date_without_an_offset_is_the_time_of_this_pc() {
    let moment = at("2026-06-30T10:00:00");
    assert_eq!(moment.wall(), at("2026-06-30T10:00:00+00:00").wall());
    assert_eq!(at(&moment.to_string()), moment);
    assert_eq!(at("2026-06-30").wall(), at("2026-06-30T00:00").wall());
    for text in [
        "",
        "2026",
        "2026-02-30",
        "2026-06-30T",
        "2026-06-30T25:00",
        "0001-01-01T00:00:00+14:00",
        "é",
    ] {
        assert_eq!(Moment::parse(text), None, "{text}");
    }
}

// ---- When something has a file open ----

/// Others can read it, but nobody can replace or move it.
fn hold(path: &Path) -> File {
    OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .unwrap()
}

const GOOD: &str = r#"{ "schema": 1, "rescanMinutes": 11 }"#;

#[test]
fn a_save_that_fails_leaves_the_older_version_alone() {
    let data = TestData::new();
    let (file, older) = (
        data.paths.settings(),
        beside(&data.paths.settings(), ".bak"),
    );
    let service = data.settings();
    for minutes in [1, 2] {
        service.update(|s| s.rescan_minutes = minutes);
        service.flush();
    }
    {
        let _held = hold(&file);
        service.update(|s| s.rescan_minutes = 3);
        service.flush();
    }
    assert_eq!(json(&older)["rescanMinutes"], 1);
    assert!(!beside(&file, ".old").exists());
    // Written into the same file, as editors do: the older version must not be another name for it.
    fs::write(&file, "{ cut").unwrap();
    assert_eq!(json(&older)["rescanMinutes"], 1);
    service.flush();
    assert_eq!(json(&file)["rescanMinutes"], 3);
}

#[test]
fn a_damaged_file_that_is_held_never_replaces_the_good_version() {
    let data = TestData::new();
    let (file, older) = (
        data.paths.settings(),
        beside(&data.paths.settings(), ".bak"),
    );
    fs::write(&file, "{ cut").unwrap();
    fs::write(&older, GOOD).unwrap();
    let service = {
        let _held = hold(&file);
        let service = data.settings();
        assert_eq!(service.current().rescan_minutes, 11);
        service.update(|s| s.rescan_minutes = 99);
        service.flush();
        assert_eq!(json(&older)["rescanMinutes"], 11);
        service
    };
    service.flush();
    assert_eq!(json(&file)["rescanMinutes"], 99);
    assert_eq!(json(&older)["rescanMinutes"], 11);
    assert_eq!(
        fs::read_to_string(beside(&file, ".damaged")).unwrap(),
        "{ cut"
    );
}

#[test]
fn a_file_that_is_still_locked_at_the_first_save_is_kept_as_well() {
    let data = TestData::new();
    let file = data.paths.settings();
    fs::write(&file, GOOD).unwrap();
    let service = {
        let _locked = lock_file(&file);
        let service = data.settings();
        service.update(|s| s.rescan_minutes = 30);
        service.flush();
        service
    };
    for minutes in [31, 32] {
        service.update(|s| s.rescan_minutes = minutes);
        service.flush();
    }
    assert_eq!(json(&beside(&file, ".unread"))["rescanMinutes"], 11);
    assert_eq!(json(&file)["rescanMinutes"], 32);
}

#[test]
fn an_older_version_that_is_locked_when_it_is_needed_is_kept() {
    let data = TestData::new();
    let (file, older) = (
        data.paths.settings(),
        beside(&data.paths.settings(), ".bak"),
    );
    fs::write(&older, GOOD).unwrap();
    let service = {
        let _locked = lock_file(&older);
        data.settings()
    };
    // After the first save already, because the next start would not know that nobody read it.
    service.update(|s| s.rescan_minutes = 31);
    service.flush();
    assert_eq!(json(&beside(&older, ".unread"))["rescanMinutes"], 11);
    drop(service);
    let service = data.settings();
    service.update(|s| s.rescan_minutes = 32);
    drop(service);
    assert_eq!(json(&beside(&older, ".unread"))["rescanMinutes"], 11);
    assert_eq!(json(&older)["rescanMinutes"], 31);
    assert_eq!(json(&file)["rescanMinutes"], 32);
}

/// Folders cannot be replaced by a file, like a file that somebody made read-only or has open.
#[test]
fn a_name_that_is_taken_does_not_stop_saving() {
    let data = TestData::new();
    let file = data.paths.settings();
    for ending in [".damaged", ".unread", ".old", ".bak"] {
        fs::create_dir(beside(&file, ending)).unwrap();
    }
    fs::write(&file, "{ cut").unwrap();
    let service = {
        let _held = hold(&file);
        data.settings()
    };
    for minutes in [31, 32] {
        service.update(|s| s.rescan_minutes = minutes);
        service.flush();
        assert_eq!(json(&file)["rescanMinutes"], minutes);
    }
    let names = fs::read_dir(file.parent().unwrap()).unwrap();
    let mut texts = names.filter_map(|f| fs::read_to_string(f.unwrap().path()).ok());
    assert!(texts.any(|text| text == "{ cut"));
}

#[test]
fn a_save_that_fails_leaves_an_unread_file_where_it_is() {
    let data = TestData::new();
    let file = data.paths.settings();
    fs::write(&file, GOOD).unwrap();
    let service = {
        let _locked = lock_file(&file);
        data.settings()
    };
    // As if the disk were full.
    fs::create_dir(beside(&file, ".tmp")).unwrap();
    service.update(|s| s.rescan_minutes = 30);
    drop(service);
    assert_eq!(data.settings().current().rescan_minutes, 11);
}

#[test]
fn a_locked_older_version_does_not_stop_saving() {
    let data = TestData::new();
    let (file, older) = (
        data.paths.settings(),
        beside(&data.paths.settings(), ".bak"),
    );
    fs::write(&older, GOOD).unwrap();
    {
        let _locked = lock_file(&older);
        let service = data.settings();
        for minutes in [31, 32, 33] {
            service.update(|s| s.rescan_minutes = minutes);
            service.flush();
        }
    }
    assert_eq!(json(&file)["rescanMinutes"], 33);
    assert_eq!(json(&older)["rescanMinutes"], 11);
    // The version before the last one is newer than the ".bak".
    fs::write(&file, "{ cut").unwrap();
    let service = data.settings();
    assert_eq!(service.current().rescan_minutes, 32);
    service.update(|s| s.rescan_minutes = 40);
    drop(service);
    assert_eq!(json(&older)["rescanMinutes"], 32);
}

fn wanted(text: &str) -> serde_json::Map<String, serde_json::Value> {
    serde_json::from_str(text).unwrap()
}

#[test]
fn a_page_changes_what_it_names_and_nothing_else() {
    let data = TestData::new();
    let service = SettingsService::open(data.paths.settings());
    let before = Settings::clone(&service.current());
    service.change(&wanted(
        r##"{"theme":"Light","sidebarColor":"#112233","closeToTray":false}"##,
    ));
    let now = Settings::clone(&service.current());
    assert_eq!(now.theme, Theme::Light);
    assert_eq!(now.sidebar_color.as_deref(), Some("#112233"));
    assert!(!now.close_to_tray);
    let same = Settings {
        theme: before.theme,
        sidebar_color: before.sidebar_color.clone(),
        close_to_tray: before.close_to_tray,
        ..now
    };
    assert_eq!(same, before);
    service.change(&wanted(r#"{"sidebarColor":null}"#));
    assert_eq!(service.current().sidebar_color, None);
}

#[test]
fn a_page_cannot_change_what_means_nothing_or_is_not_for_it() {
    let data = TestData::new();
    let service = SettingsService::open(data.paths.settings());
    let before = service.current();
    for text in [
        r#"{"theme":"Rainbow"}"#,
        r#"{"theme":7}"#,
        r#"{"closeToTray":"yes"}"#,
        r#"{"accent":null}"#,
        r#"{"accent":"url(x)"}"#,
        r#"{"headingColor":["red"]}"#,
        r#"{"unheardOf":true}"#,
        // What NaRa notes down for itself, and what has a command of its own.
        r#"{"firstRunDone":true}"#,
        r#"{"startWithWindows":true}"#,
        r#"{"extraFolders":["C:\\"]}"#,
        r#"{"schema":99}"#,
    ] {
        service.change(&wanted(text));
        assert_eq!(service.current(), before, "{text}");
    }
}
