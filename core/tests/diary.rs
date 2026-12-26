//! What the diary writes down, told with a PC whose scans take place when the test says so.

#![allow(clippy::unwrap_used)]

mod data;

use data::TestData;
use nara_core::diary::query::{self, DiarySpan, DiaryTopic};
use nara_core::diary::*;
use nara_core::discovery::{PathProbe, PathState, exe_keys};
use nara_core::model::*;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use time::macros::datetime;
use time::{Duration, PrimitiveDateTime};

const START: PrimitiveDateTime = datetime!(2026-12-20 12:00);

fn installed() -> Sources {
    [Source::AppsFolder, Source::StartMenu, Source::Registry]
        .into_iter()
        .collect()
}

fn local(time: PrimitiveDateTime) -> Moment {
    Moment::local(time)
}

fn day(time: PrimitiveDateTime) -> Moment {
    local(time.date().midnight())
}

fn days(count: i64) -> Duration {
    Duration::days(count)
}

struct Pc {
    now: PrimitiveDateTime,
    apps: Vec<AppEntry>,
    startup: Option<Vec<StartupProgram>>,
    missing: HashSet<String>,
    away: HashSet<String>,
    created: HashMap<String, Moment>,
    enabled: Sources,
    failing: Sources,
    folders: Vec<String>,
    reader: &'static str,
    own: Vec<(&'static str, DiaryKind)>,
    disk: Option<&'static str>,
    watching: Option<Moment>,
    data: DiaryData,
}

impl PathProbe for Pc {
    fn check(&self, path: &str) -> PathState {
        if self.away.contains(path) {
            PathState::Away
        } else if self.missing.contains(path) {
            PathState::Missing
        } else {
            PathState::Exists
        }
    }
}

impl ThisPc for Pc {
    fn created_at(&self, path: &str) -> Option<Moment> {
        self.created.get(path).copied()
    }

    fn describe(&self, program: &str) -> Option<String> {
        Some(format!("About {}", program.rsplit('\\').next().unwrap()))
    }

    fn disk_of(&self, path: &str) -> Option<String> {
        self.disk
            .filter(|_| path.starts_with('E'))
            .map(String::from)
    }
}

impl Pc {
    fn new() -> Self {
        Self {
            now: START,
            apps: Vec::new(),
            startup: Some(Vec::new()),
            missing: HashSet::new(),
            away: HashSet::new(),
            created: HashMap::new(),
            enabled: Sources::ALL,
            failing: Sources::NONE,
            folders: Vec::new(),
            reader: "1",
            own: Vec::new(),
            disk: None,
            watching: None,
            data: DiaryData::default(),
        }
    }

    fn with(names: &[&str]) -> Self {
        let mut pc = Self::new();
        for name in names {
            pc.install(name);
        }
        pc.scan(0.0);
        pc
    }

    fn what_a_scan_finds(&self) -> DiaryScan<'_> {
        DiaryScan {
            now: local(self.now),
            apps: &self.apps,
            enabled: self.enabled,
            sources: self.enabled.without(self.failing),
            folders: &self.folders,
            reader: self.reader,
            startup: self.startup.as_deref(),
            pc: self,
            watching_since: self.watching,
        }
    }

    fn scan(&mut self, minutes_later: f64) {
        self.now += Duration::seconds_f64(minutes_later * 60.0);
        let is_own_work = |name: &str, kind| self.own.contains(&(name, kind));
        self.data = compare(&self.data, &self.what_a_scan_finds(), &is_own_work);
    }

    /// Like NaRa does after a change: once more after a good minute.
    fn scan_twice(&mut self, minutes_later: f64) {
        self.scan(minutes_later);
        self.scan(1.25);
    }

    fn install(&mut self, name: &str) -> AppEntry {
        self.add(app(name))
    }

    fn add(&mut self, app: AppEntry) -> AppEntry {
        let now = local(self.now);
        if let Some(file) = &app.target_path {
            self.missing.remove(file);
            self.created.insert(file.clone(), now);
        }
        let app = AppEntry {
            first_seen: now,
            ..app
        };
        self.apps.push(app.clone());
        app
    }

    fn uninstall(&mut self, name: &str) {
        let at = self.apps.iter().position(|a| a.name == name).unwrap();
        self.missing.extend(self.apps.remove(at).target_path);
    }

    fn find(&mut self, name: &str) -> &mut AppEntry {
        self.apps.iter_mut().find(|a| a.name == name).unwrap()
    }

    fn entries(&self) -> &[DiaryEntry] {
        &self.data.entries
    }

    fn lines(&self) -> Vec<String> {
        let line = |e: &DiaryEntry| {
            let mut line = format!("{:?} {}", e.kind, e.name);
            if let Some(from) = &e.from_version {
                line += &format!(" {from}>{}", e.to_version.as_deref().unwrap());
            }
            if e.day_only {
                line += &format!(" {}", &e.when.to_string()[5..10]);
            }
            if let Some(after) = e.after {
                line += &format!(" after {}", after.to_string()[5..16].replace('T', " "));
            }
            line
        };
        self.entries().iter().map(line).collect()
    }

    fn sorted_lines(&self) -> Vec<String> {
        let mut lines = self.lines();
        lines.sort();
        lines
    }
}

fn app(name: &str) -> AppEntry {
    in_file(name, &format!(r"C:\Program Files\{name}\{name}.exe"))
}

fn in_file(name: &str, file: &str) -> AppEntry {
    AppEntry {
        version: Some("1.0".into()),
        publisher: Some("Maker".into()),
        target_path: Some(file.into()),
        sources: installed(),
        keys: exe_keys(file, None),
        ..AppEntry::new(
            format!("id-{name}"),
            name,
            LaunchSpec::new(LaunchKind::ShellItem, file),
        )
    }
}

fn found_in(sources: Source, app: AppEntry) -> AppEntry {
    AppEntry {
        sources: sources.into(),
        ..app
    }
}

fn version(version: &str, app: AppEntry) -> AppEntry {
    AppEntry {
        version: Some(version.into()),
        ..app
    }
}

fn store_app(name: &str) -> AppEntry {
    AppEntry {
        package_family_name: Some("Family".into()),
        target_path: None,
        ..found_in(Source::AppsFolder, app(name))
    }
}

// ---- The first scan ----

#[test]
fn the_first_scan_adds_nothing_but_what_windows_has_dated() {
    let mut pc = Pc::new();
    let dated = Some(local(datetime!(2026-11-02 9:30)));
    pc.install("Dated").installed_at = None;
    pc.find("Dated").installed_at = dated;
    pc.install("Undated");
    pc.install("Ancient");
    pc.find("Ancient").installed_at = Some(local(datetime!(2023-12-20 12:00)));
    pc.add(found_in(Source::Desktop, app("Hand-made shortcut")));
    pc.find("Hand-made shortcut").installed_at = dated;
    pc.scan_twice(0.0);
    assert_eq!(pc.lines(), ["Added Dated 11-02"]);
    assert_eq!(pc.data.since, Some(local(START)));
    assert!(!is_waiting(&pc.data));
}

#[test]
fn what_is_not_an_app_on_this_pc_is_never_listed() {
    let mut pc = Pc::with(&[]);
    for (kind, name) in [
        (EntryKind::Uninstaller, "Uninstall X"),
        (EntryKind::Helper, "Crash reporter"),
        (EntryKind::SystemTool, "Event Viewer"),
        (EntryKind::WebLink, "Website"),
    ] {
        pc.install(name);
        pc.find(name).kind = kind;
    }
    pc.add(in_file(
        "Command prompt for X",
        r"C:\Windows\System32\cmd.exe",
    ));
    pc.add(found_in(Source::Manual, app("Only in NaRa")));
    pc.install("Link to a game");
    pc.find("Link to a game").target_path = None;
    pc.scan_twice(5.0);
    assert_eq!((pc.entries(), &*pc.data.apps), (&[][..], &[][..]));
}

// ---- Added ----

#[test]
fn a_new_app_is_written_down_once_a_second_scan_confirms_it() {
    let mut pc = Pc::with(&["Old"]);
    pc.now += Duration::minutes(9);
    pc.add(version("2.0", app("New")));
    for minutes in [0.0, 0.3] {
        pc.scan(minutes);
        assert_eq!(pc.entries(), []);
        assert!(is_waiting(&pc.data));
    }
    pc.scan(1.0);
    let expected = DiaryEntry {
        when: local(START + Duration::minutes(9)),
        day_only: false,
        after: None,
        kind: DiaryKind::Added,
        app_id: Some("id-New".into()),
        name: "New".into(),
        publisher: Some("Maker".into()),
        from_version: None,
        to_version: Some("2.0".into()),
        by_nara: false,
    };
    assert_eq!(pc.entries(), [expected]);
    assert!(!is_waiting(&pc.data));
    pc.scan_twice(5.0);
    assert_eq!(pc.entries().len(), 1);
}

#[test]
fn what_only_shows_up_during_a_setup_is_not_written_down() {
    let mut pc = Pc::with(&["Old"]);
    pc.install("Setup part");
    pc.scan(5.0);
    pc.uninstall("Setup part");
    pc.scan_twice(1.0);
    assert_eq!(pc.entries(), []);
    assert!(pc.data.apps.iter().all(|a| a.name != "Setup part"));
}

#[test]
fn what_nara_finds_by_looking_in_more_places_is_not_new() {
    let mut pc = Pc::new();
    pc.enabled = Sources::ALL.without(Source::ProgramFolders.into());
    pc.install("Old");
    pc.scan(0.0);
    pc.enabled = Sources::ALL;
    pc.add(found_in(Source::ProgramFolders, app("Portable")));
    pc.scan_twice(5.0);
    pc.folders = vec![r"D:\Tools".into()];
    pc.add(found_in(
        Source::ProgramFolders,
        in_file("Tool", r"D:\Tools\tool.exe"),
    ));
    pc.scan_twice(5.0);
    pc.reader = "2";
    pc.install("Found by the new version");
    pc.scan_twice(5.0);
    assert_eq!(pc.entries(), []);
    assert_eq!(pc.data.apps.len(), 4);
}

#[test]
fn a_source_that_fails_for_a_while_changes_nothing() {
    let mut pc = Pc::new();
    pc.failing = Source::AppsFolder.into();
    pc.install("Old");
    pc.scan(0.0);
    // It never answered before, so what it finds may have been there for years.
    pc.failing = Sources::NONE;
    pc.add(store_app("Store app"));
    pc.scan_twice(5.0);
    assert_eq!(pc.entries(), []);

    pc.failing = Source::AppsFolder.into();
    pc.apps.retain(|a| a.name != "Store app");
    pc.scan_twice(5.0);
    pc.scan_twice(300.0);
    assert_eq!(pc.entries(), []);
    // Heard before, so a new app that it finds together with its recovery is one.
    pc.failing = Sources::NONE;
    pc.install("New");
    pc.scan_twice(5.0);
    let lines = pc.lines();
    let added: Vec<_> = lines.iter().filter(|l| l.starts_with("Added")).collect();
    assert_eq!(added, ["Added New"]);
}

#[test]
fn an_old_program_does_not_become_new_by_a_shortcut() {
    let mut pc = Pc::with(&["Old", "Suite"]);
    let portable = pc.add(found_in(Source::Desktop, app("Portable")));
    pc.created
        .insert(portable.target_path.unwrap(), local(START - days(40)));
    let registered = pc.install("Registered");
    pc.created.remove(&registered.target_path.unwrap());
    pc.find("Registered").installed_at = Some(local(datetime!(2026-03-01 0:00)));
    pc.add(in_file(
        "Suite with other arguments",
        r"C:\Program Files\Suite\Suite.exe",
    ));
    pc.install("Was a helper");
    pc.find("Was a helper").first_seen = local(START - days(5));
    pc.scan_twice(5.0);
    // Not today, but on the day that Windows has for it.
    assert_eq!(pc.lines(), ["Added Registered 03-01"]);
}

#[test]
fn after_a_long_pause_the_day_is_the_one_windows_knows() {
    let mut pc = Pc::with(&["Old", "Updated"]);
    pc.now = START + days(10);
    let new = pc.install("New");
    pc.created
        .insert(new.target_path.unwrap(), local(START + days(4)));
    pc.install("New today");
    let updated = pc.find("Updated");
    updated.version = Some("1.1".into());
    updated.installed_at = Some(day(START + days(6)));
    pc.scan_twice(0.0);
    assert_eq!(
        pc.lines(),
        [
            "Added New today 12-30",
            "Updated Updated 1.0>1.1 12-26",
            "Added New 12-24"
        ]
    );
}

#[test]
fn what_happened_while_nara_was_closed_has_no_time_of_its_own() {
    let mut pc = Pc::with(&["Gone", "Browser", "Dated on its first day"]);
    pc.find("Dated on its first day").installed_at = Some(day(START));
    pc.scan(30.0);
    pc.now = START + days(5);
    pc.uninstall("Gone");
    for app in &mut pc.apps {
        app.version = Some("2.0".into());
    }
    pc.startup = Some(vec![starts("Chat")]);
    pc.scan_twice(0.0);
    assert_eq!(
        pc.sorted_lines(),
        [
            "Removed Gone after 12-20 12:30",
            "StartsWithWindows About Chat.exe after 12-20 12:30",
            "Updated Browser 1.0>2.0 after 12-20 12:30",
            "Updated Dated on its first day 1.0>2.0 after 12-20 12:30"
        ]
    );
    // The hour between two scans is no such pause.
    pc.uninstall("Browser");
    pc.scan_twice(60.0);
    assert_eq!(pc.lines()[0], "Removed Browser");
}

#[test]
fn a_clock_that_was_ahead_holds_nothing_up() {
    let mut pc = Pc::with(&["Old", "Gone"]);
    pc.now = START + Duration::hours(6);
    pc.uninstall("Gone");
    pc.install("New");
    pc.startup = Some(vec![starts("Chat")]);
    pc.scan(0.0);
    pc.now = START + Duration::hours(1); // put right
    pc.scan(0.0);
    assert!(is_waiting(&pc.data));
    pc.scan(1.25);
    assert!(!is_waiting(&pc.data));
    let times: Vec<_> = pc.entries().iter().map(|e| e.when).collect();
    assert_eq!(times, [local(START + Duration::hours(1)); 3]);
}

#[test]
fn naras_own_work_is_marked() {
    let mut pc = Pc::with(&["Old"]);
    pc.own.push(("New", DiaryKind::Added));
    pc.install("New");
    pc.scan_twice(5.0);
    assert!(pc.entries()[0].by_nara);
    // Installed by NaRa, but removed in the settings of Windows.
    pc.uninstall("New");
    pc.scan_twice(5.0);
    assert_eq!(pc.lines(), ["Removed New", "Added New"]);
    assert!(!pc.entries()[0].by_nara);
}

#[test]
fn a_program_that_kept_the_day_it_was_built_is_new_with_its_folder() {
    let mut pc = Pc::with(&["Old"]);
    let app = pc.install("OBS Studio");
    pc.created
        .insert(app.target_path.unwrap(), local(START - days(70)));
    pc.created
        .insert(r"C:\Program Files\OBS Studio".into(), local(pc.now));
    pc.scan_twice(5.0);
    assert_eq!(pc.lines(), ["Added OBS Studio"]);
}

#[test]
fn a_second_shortcut_of_a_new_app_is_no_history() {
    let mut pc = Pc::with(&["Old"]);
    let player = pc.install("Player");
    pc.add(in_file("Player safe mode", &player.target_path.unwrap()));
    for name in ["Player", "Player safe mode"] {
        pc.find(name).installed_at = Some(day(START));
    }
    pc.scan_twice(5.0);
    assert_eq!(pc.lines(), ["Added Player"]);
}

#[test]
fn the_plain_entry_speaks_for_a_program_with_several() {
    const FILE: &str = r"C:\Program Files\Resolve\Resolve.exe";
    let mut pc = Pc::with(&["Old"]);
    let set_version = |pc: &mut Pc, number: &str| {
        pc.apps.retain(|a| a.target_path.as_deref() != Some(FILE));
        pc.add(version(number, in_file("Blackmagic Proxy", FILE)));
        pc.find("Blackmagic Proxy").arguments = Some("-pg".into());
        pc.add(version(number, in_file("DaVinci Resolve", FILE)));
        pc.scan_twice(5.0);
    };
    set_version(&mut pc, "1.0");
    assert_eq!(pc.lines(), ["Added DaVinci Resolve"]);
    set_version(&mut pc, "2.0");
    pc.uninstall("Blackmagic Proxy");
    pc.uninstall("DaVinci Resolve");
    pc.scan_twice(5.0);
    assert_eq!(
        pc.lines(),
        [
            "Removed DaVinci Resolve",
            "Updated DaVinci Resolve 1.0>2.0",
            "Added DaVinci Resolve"
        ]
    );
}

fn game(name: &str, manifest: &str) -> AppEntry {
    AppEntry {
        target_path: None,
        origin_paths: vec![manifest.into()],
        kind: EntryKind::Game,
        ..found_in(Source::Games, app(name))
    }
}

#[test]
fn a_game_that_took_days_to_download_is_new() {
    const MANIFEST: &str = r"D:\steamapps\appmanifest_7.acf";
    let mut pc = Pc::with(&["Old"]);
    pc.scan(60.0 * 24.0 * 3.0);
    pc.add(game("Big game", MANIFEST));
    pc.created.insert(MANIFEST.into(), local(pc.now - days(2)));
    pc.scan_twice(1.0);
    assert_eq!(pc.lines(), ["Added Big game"]);
}

#[test]
fn an_app_that_begins_as_a_mere_link_is_new() {
    let mut pc = Pc::with(&["Old"]);
    let app = pc.install("From a launcher");
    pc.find("From a launcher").target_path = None;
    pc.scan(5.0);
    assert_eq!(pc.data.apps.len(), 1);
    *pc.find("From a launcher") = app;
    pc.scan_twice(0.25);
    assert_eq!(pc.lines(), ["Added From a launcher"]);
}

#[test]
fn while_nara_watches_the_time_is_the_right_one() {
    let mut pc = Pc::with(&["Old"]);
    pc.watching = Some(local(START - Duration::MINUTE));
    pc.now = START + Duration::hours(20);
    pc.install("New");
    pc.scan_twice(0.0);
    assert_eq!(pc.lines(), ["Added New"]);
    assert_eq!(pc.entries()[0].when, local(START + Duration::hours(20)));
}

// ---- Removed ----

#[test]
fn what_nara_removed_and_somebody_installs_again_are_two_lines() {
    let mut pc = Pc::with(&["Old", "Broken"]);
    pc.own.push(("Broken", DiaryKind::Removed));
    pc.uninstall("Broken");
    pc.scan_twice(5.0);
    pc.install("Broken");
    pc.scan_twice(20.0);
    assert_eq!(pc.lines(), ["Added Broken", "Removed Broken"]);
}

#[test]
fn installed_again_after_days_without_nara_is_a_removal_and_an_addition() {
    let mut pc = Pc::with(&["Old", "Gone"]);
    pc.uninstall("Gone");
    pc.scan_twice(5.0);
    pc.now = START + days(3);
    pc.add(version("2.0", app("Gone")));
    pc.scan_twice(0.0);
    assert_eq!(pc.lines(), ["Added Gone 12-23", "Removed Gone"]);
}

#[test]
fn another_disk_with_the_same_letter_removes_nothing() {
    let mut pc = Pc::new();
    pc.disk = Some("1");
    let portable = pc.add(in_file("Portable", r"E:\Tools\portable.exe"));
    pc.scan(0.0);
    pc.disk = Some("2");
    pc.uninstall("Portable");
    pc.scan_twice(5.0);
    pc.scan_twice(300.0);
    assert_eq!(pc.entries(), []);
    pc.disk = Some("1");
    pc.missing.clear();
    pc.apps = vec![portable];
    pc.scan_twice(5.0);
    assert_eq!(pc.entries(), []);
    pc.uninstall("Portable");
    pc.scan_twice(5.0);
    assert_eq!(pc.lines(), ["Removed Portable"]);
}

#[test]
fn a_removed_app_is_written_down_after_a_second_scan_with_the_time_it_was_missed() {
    let mut pc = Pc::with(&["Old", "Gone"]);
    pc.uninstall("Gone");
    pc.scan(30.0);
    assert_eq!(pc.entries(), []);
    pc.scan(1.25);
    assert_eq!(pc.lines(), ["Removed Gone"]);
    let entry = &pc.entries()[0];
    assert_eq!(entry.publisher.as_deref(), Some("Maker"));
    assert_eq!(entry.when, local(START + Duration::minutes(30)));
    pc.scan_twice(200.0);
    assert_eq!((pc.entries().len(), pc.data.apps.len()), (1, 1));

    // Installed again much later, with the same id and the old date of its folder.
    let back = pc.install("Gone");
    pc.created
        .insert(back.target_path.unwrap(), local(START - days(90)));
    pc.scan_twice(60.0 * 24.0);
    assert_eq!(pc.lines(), ["Added Gone after 12-20 15:52", "Removed Gone"]);
}

#[test]
fn an_app_whose_program_is_still_there_was_not_removed() {
    let mut pc = Pc::with(&["Shortcut deleted", "Drive away"]);
    pc.away.extend(pc.apps[1].target_path.clone());
    let apps = std::mem::take(&mut pc.apps);
    pc.scan_twice(5.0);
    pc.scan_twice(600.0);
    assert_eq!(pc.entries(), []);
    assert!(!is_waiting(&pc.data));
    // Back again, with new ids because the catalog had forgotten them.
    pc.away.clear();
    let now = local(pc.now);
    let with_new_id = |app: AppEntry| AppEntry {
        id: app.id.clone() + "2",
        first_seen: now,
        ..app
    };
    pc.apps = apps.into_iter().map(with_new_id).collect();
    pc.scan_twice(5.0);
    assert_eq!((pc.entries().len(), pc.data.apps.len()), (0, 2));
    // And later really removed.
    pc.uninstall("Shortcut deleted");
    pc.uninstall("Drive away");
    pc.scan_twice(5.0);
    assert_eq!(pc.entries().len(), 2);
}

#[test]
fn switching_a_source_off_removes_no_store_apps() {
    let mut pc = Pc::new();
    pc.add(store_app("Store app"));
    pc.scan(0.0);
    pc.enabled = Sources::ALL.without(Source::AppsFolder.into());
    let kept = std::mem::take(&mut pc.apps);
    pc.scan_twice(5.0);
    pc.enabled = Sources::ALL;
    pc.apps = kept;
    pc.scan_twice(5.0);
    assert_eq!(pc.entries(), []);
    pc.apps.clear();
    pc.scan_twice(5.0);
    assert_eq!(pc.lines(), ["Removed Store app"]);
}

#[test]
fn a_game_is_gone_with_its_manifest_even_if_its_folder_stays() {
    const MANIFEST: &str = r"D:\steamapps\appmanifest_1.acf";
    let mut pc = Pc::with(&[]);
    pc.add(AppEntry {
        version: None,
        install_location: Some(r"D:\steamapps\common\Game".into()),
        ..game("Game", MANIFEST)
    });
    pc.scan_twice(5.0);
    pc.apps.clear();
    pc.missing.insert(MANIFEST.into());
    pc.scan_twice(5.0);
    assert_eq!(pc.lines(), ["Removed Game", "Added Game"]);
}

// ---- Updated ----

#[test]
fn an_update_that_takes_the_app_away_for_a_moment_is_an_update() {
    let mut pc = Pc::with(&["Editor"]);
    pc.uninstall("Editor");
    pc.scan_twice(5.0); // the setup takes its time, so the removal is written down …
    assert_eq!(pc.lines(), ["Removed Editor"]);
    pc.add(version("2.0", app("Editor")));
    pc.scan_twice(3.0); // … and taken back
    assert_eq!(pc.lines(), ["Updated Editor 1.0>2.0"]);
    pc.scan_twice(600.0);
    assert_eq!(pc.entries().len(), 1);
}

#[test]
fn a_version_in_the_name_is_an_update_unless_both_stay() {
    const OLD_FILE: &str = r"C:\Program Files\Blender 5.1\blender.exe";
    let mut pc = Pc::with(&[]);
    let old = version("5.1.1", in_file("Blender 5.1", OLD_FILE));
    let next = version(
        "5.2.0",
        in_file("Blender 5.2", r"C:\Program Files\Blender 5.2\blender.exe"),
    );
    let (old, next) = (pc.add(old), pc.add(next));

    let mut side = Pc::new();
    side.apps = vec![old.clone()];
    side.scan(0.0);
    side.apps.push(next.clone());
    side.scan_twice(5.0);
    assert_eq!(side.lines(), ["Added Blender 5.2"]);

    let mut replaced = Pc::new();
    replaced.apps = vec![old];
    replaced.scan(0.0);
    replaced.missing.insert(OLD_FILE.into());
    replaced.apps = vec![next];
    replaced.scan_twice(5.0);
    assert_eq!(replaced.lines(), ["Updated Blender 5.2 5.1.1>5.2.0"]);
}

#[test]
fn only_another_version_from_the_same_place_is_an_update() {
    let mut pc = Pc::with(&["App"]);
    let becomes = |pc: &mut Pc, change: fn(&mut AppEntry)| {
        change(&mut pc.apps[0]);
        pc.scan_twice(5.0);
    };
    becomes(&mut pc, |a| a.name = "App!".into());
    becomes(&mut pc, |a| a.version = Some("v1.0.0.0".into()));
    becomes(&mut pc, |a| a.version = None);
    becomes(&mut pc, |a| {
        a.version = Some("7.3.1".into()); // the number in the file, while the list of Windows says another
        a.sources = Source::StartMenu.into();
    });
    becomes(&mut pc, |a| a.version = Some("1.0".into()));
    becomes(&mut pc, |a| {
        a.version = Some("12.0".into());
        a.target_path = Some(r"C:\Program Files\App\launcher.exe".into());
    });
    becomes(&mut pc, |a| a.version = Some("1.0".into()));
    assert_eq!(pc.entries(), []);
    pc.scan(90.0); // no longer in the list of Windows for good
    becomes(&mut pc, |a| {
        a.name = "App".into();
        a.version = Some("1.0.1".into());
    });
    assert_eq!(pc.lines(), ["Updated App 1.0>1.0.1"]);
    pc.reader = "2";
    becomes(&mut pc, |a| a.version = Some("5.5".into()));
    assert_eq!(pc.entries().len(), 1);
}

#[test]
fn an_update_that_is_not_in_the_list_of_windows_for_a_moment_is_still_one() {
    let mut pc = Pc::with(&["App"]);
    pc.apps[0].version = Some("2.0.0".into());
    pc.apps[0].sources = Source::StartMenu.into();
    pc.scan_twice(5.0);
    assert_eq!(pc.entries(), []);
    pc.apps[0].version = Some("2.0".into());
    pc.apps[0].sources = installed();
    pc.scan_twice(5.0);
    assert_eq!(pc.lines(), ["Updated App 1.0>2.0"]);
}

#[test]
fn versions_are_compared_by_their_numbers() {
    for (a, b, differ) in [
        ("2.1", Some("v2.1.0.0"), false),
        ("7, 0, 1", Some("7.0.1"), false),
        ("\"2.4.1\"", Some("2.4.1"), false),
        ("1.1.0+c711", Some("1.1.0+d8"), false),
        ("2.1", None, false),
        ("beta", Some("2.1"), false),
        ("2026.08", Some("2026.8"), false),
        ("2.1", Some("2.10"), true),
        ("1.3-beta1", Some("1.3-beta2"), true),
        ("2.1", Some("2.1.1"), true),
        ("10", Some("1"), true),
    ] {
        assert_eq!(versions::differ(Some(a), b), differ, "{a} {b:?}");
        assert_eq!(versions::differ(b, Some(a)), differ, "{b:?} {a}");
    }
}

#[test]
fn versions_are_shown_without_ornaments() {
    let long = "9".repeat(41);
    let cut = "9".repeat(40) + "…";
    for (version, shown) in [
        ("\"2.4.1\"", Some("2.4.1")),
        ("v7.3", Some("7.3")),
        (
            "1.1.0+c7116200965d24ae0f36d77e6b55fe45f02224a1",
            Some("1.1.0"),
        ),
        ("vNext", Some("vNext")),
        ("0.0.0.0", None),
        ("0.1", Some("0.1")),
        (" ", None),
        (&*long, Some(&*cut)),
    ] {
        assert_eq!(versions::show(Some(version)).as_deref(), shown);
    }
    assert_eq!(versions::show(None), None);
}

// ---- Startup ----

fn starts(name: &str) -> StartupProgram {
    starting(name, &format!(r"C:\Program Files\{name}\{name}.exe"))
}

fn starting(name: &str, path: &str) -> StartupProgram {
    StartupProgram {
        key: format!(r"User\{name}"),
        name: name.into(),
        path: Some(path.into()),
        arguments: None,
        is_allowed: true,
    }
}

fn switched_off(program: StartupProgram) -> StartupProgram {
    StartupProgram {
        is_allowed: false,
        ..program
    }
}

#[test]
fn programs_that_begin_or_stop_to_start_with_windows() {
    let mut pc = Pc::with(&["Chat", "Game"]);
    pc.startup = Some(vec![switched_off(starts("Chat")), starts("Game")]);
    pc.data = DiaryData::default();
    pc.scan_twice(5.0);
    assert_eq!(pc.entries(), []);

    let unknown = r"C:\Users\me\AppData\Local\Temp\eld2.exe";
    pc.startup = Some(vec![starts("Chat"), starting("xyz1", unknown)]);
    pc.scan(5.0);
    assert_eq!(pc.entries(), []);
    assert!(is_waiting(&pc.data));
    pc.scan(1.25);
    assert_eq!(
        pc.sorted_lines(),
        [
            "NoLongerStarts Game",
            "StartsWithWindows About eld2.exe",
            "StartsWithWindows Chat"
        ]
    );
    let mut ids: Vec<_> = pc.entries().iter().map(|e| e.app_id.as_deref()).collect();
    ids.sort();
    assert_eq!(ids, [None, Some("id-Chat"), Some("id-Game")]);
    let noticed = local(START + Duration::seconds_f64(11.25 * 60.0));
    assert!(pc.entries().iter().all(|e| e.when == noticed));

    pc.startup = None; // could not be read
    pc.scan_twice(5.0);
    pc.startup = Some(vec![switched_off(starts("Chat"))]);
    pc.scan_twice(5.0);
    let mut newest = pc.lines()[..2].to_vec();
    newest.sort();
    assert_eq!(
        newest,
        ["NoLongerStarts About eld2.exe", "NoLongerStarts Chat"]
    );
    assert_eq!(pc.entries().len(), 5);
    pc.scan(60.0);
    assert_eq!(pc.data.startup.as_ref().unwrap().len(), 1);
}

#[test]
fn another_entry_of_the_same_program_is_no_news() {
    let mut pc = Pc::with(&["Chat"]);
    pc.startup = Some(vec![starts("Chat")]);
    pc.scan_twice(5.0);
    pc.data.entries = Arc::default();
    let path = pc.apps[0].target_path.clone().unwrap();
    let for_all = StartupProgram {
        key: r"Machine\Chat for all".into(),
        ..starting("Chat for all", &path)
    };
    pc.startup = Some(vec![starts("Chat"), for_all]);
    pc.scan_twice(5.0);
    pc.startup = Some(vec![starting("Chat 2", &path)]);
    pc.scan_twice(5.0);
    assert_eq!(pc.entries(), []);
    // A program with several entries is still one line.
    pc.startup = Some(vec![]);
    pc.scan_twice(5.0);
    assert_eq!(pc.lines(), ["NoLongerStarts Chat"]);
}

#[test]
fn updates_and_removals_say_nothing_about_startup() {
    let mut pc = Pc::new();
    pc.startup = Some(vec![starts("Chat")]);
    pc.install("Chat");
    pc.scan(0.0);
    pc.uninstall("Chat");
    pc.startup = Some(vec![]);
    pc.scan_twice(5.0);
    pc.add(version("2.0", app("Chat")));
    pc.startup = Some(vec![starts("Chat")]);
    pc.scan_twice(3.0);
    assert_eq!(pc.lines(), ["Updated Chat 1.0>2.0"]);

    pc.uninstall("Chat"); // leaves its entry behind, which starts nothing
    pc.scan_twice(5.0);
    pc.scan_twice(5.0);
    pc.startup = Some(vec![]);
    pc.scan_twice(300.0);
    pc.scan_twice(5.0);
    assert_eq!(pc.lines(), ["Removed Chat", "Updated Chat 1.0>2.0"]);
}

#[test]
fn a_new_app_that_starts_with_windows_is_two_lines() {
    let mut pc = Pc::with(&["Old"]);
    pc.install("Chat");
    // Registered through another program in its folder, and before the catalog knows the folder.
    let tray = r"C:\Program Files\Chat\tray\tray.exe";
    pc.startup = Some(vec![starting("ChatTray", tray)]);
    pc.scan(5.0);
    pc.find("Chat").install_location = Some(r"C:\Program Files\Chat".into());
    pc.scan(1.25);
    assert_eq!(pc.sorted_lines(), ["Added Chat", "StartsWithWindows Chat"]);
}

// ---- Keeping ----

#[test]
fn old_entries_go() {
    let mut pc = Pc::with(&["Old"]);
    let entry = |i: usize| DiaryEntry {
        when: local(START - Duration::hours(5 * i as i64)),
        day_only: false,
        after: None,
        kind: DiaryKind::Added,
        app_id: None,
        name: format!("x{i}"),
        publisher: None,
        from_version: None,
        to_version: None,
        by_nara: false,
    };
    pc.data.entries = Arc::new((0..ENTRIES_KEPT + 50).map(entry).collect());
    pc.install("New");
    pc.scan_twice(5.0);
    assert_eq!(pc.entries().len(), ENTRIES_KEPT);
    assert_eq!(pc.entries()[0].name, "New");
    pc.now = datetime!(2027-12-20 12:00);
    pc.install("Newer");
    pc.scan_twice(5.0);
    let oldest = local(datetime!(2025-12-20 12:00));
    assert!(pc.entries().iter().all(|e| e.when >= oldest));
}

#[test]
fn survives_a_restart_and_clearing() {
    let data = TestData::new();
    let mut pc = Pc::new();
    pc.install("Old");
    let changes = Arc::new(AtomicUsize::new(0));
    let open = || {
        let diary = PcDiary::new(data.paths.diary());
        let changes = Arc::clone(&changes);
        diary.on_change(move |_| {
            changes.fetch_add(1, Ordering::Relaxed);
        });
        diary
    };
    let record = |pc: &mut Pc, diary: &PcDiary, minutes: i64| {
        pc.now += Duration::minutes(minutes);
        diary.record(&pc.what_a_scan_finds())
    };
    let diary = open();
    assert!(!record(&mut pc, &diary, 0));
    pc.install("Old friend");
    assert!(record(&mut pc, &diary, 5));
    diary.flush();

    let diary = open();
    record(&mut pc, &diary, 2);
    assert_eq!(changes.load(Ordering::Relaxed), 1);
    let entries = Arc::clone(&diary.data().entries);
    assert_eq!((entries.len(), &*entries[0].name), (1, "Old friend"));
    diary.clear();
    assert_eq!(changes.load(Ordering::Relaxed), 2);
    record(&mut pc, &diary, 60);
    diary.flush();
    let again = open().data();
    assert_eq!((again.entries.len(), again.apps.len()), (0, 2));
}

#[test]
fn what_nara_noted_as_its_own_work_is_found_under_the_name_without_a_version() {
    let data = TestData::new();
    let mut pc = Pc::with(&["Old"]);
    let diary = PcDiary::new(data.paths.diary());
    diary.record(&pc.what_a_scan_finds());
    diary.note_own_work("New friend 2.0", DiaryKind::Added); // by the clock of the PC, which the scans of this test do not follow
    pc.install("New Friend");
    pc.install("Stranger");
    for minutes in [1, 2] {
        pc.now += Duration::minutes(minutes);
        diary.record(&pc.what_a_scan_finds());
    }
    let entries = Arc::clone(&diary.data().entries);
    let mut marked: Vec<_> = entries.iter().map(|e| (&*e.name, e.by_nara)).collect();
    marked.sort();
    assert_eq!(marked, [("New Friend", true), ("Stranger", false)]);
}

#[test]
fn the_last_look_is_kept_when_nara_ends() {
    let data = TestData::new();
    let mut pc = Pc::with(&["Old"]);
    let diary = PcDiary::new(data.paths.diary());
    // The clock was ahead for a while.
    for minutes in [0, 720, 60, 150] {
        pc.now = START + Duration::minutes(minutes);
        diary.record(&pc.what_a_scan_finds());
        diary.flush();
        let again = PcDiary::new(data.paths.diary()).data();
        assert_eq!(again.last_scan, local(pc.now));
    }
}

#[test]
fn a_damaged_file_does_not_get_in_the_way() {
    let data = TestData::new();
    let text = r#"{"schema":1,"since":"2026-12-01T00:00:00+03:00","lastScan":"2026-12-02T00:00:00+03:00","sources":"All",
        "apps":[null,{"id":null,"name":"x"},{"id":"a","name":"A"}],"startup":[null],
        "entries":[null,{"when":"2026-12-02T00:00:00+03:00","kind":"Exploded","name":"B"},{"when":"2026-12-02T00:00:00+03:00","kind":"Removed","name":null},
        {"when":"2026-12-02T00:00:00+03:00","kind":"Removed","name":"LONG"}]}"#;
    fs::write(data.paths.diary(), text.replace("LONG", &"n".repeat(5000))).unwrap();
    let diary = PcDiary::new(data.paths.diary()).data();
    let names: Vec<_> = diary.entries.iter().map(|e| e.name.len()).collect();
    assert_eq!(names, [200]);
    let ids: Vec<_> = diary.apps.iter().map(|a| &*a.id).collect();
    assert_eq!(ids, ["a"]);
    assert_eq!(diary.startup, Some(vec![]));
}

#[test]
fn nothing_is_read_or_written_before_somebody_asks() {
    let data = TestData::new();
    drop(PcDiary::new(data.paths.diary()));
    let diary = PcDiary::new(data.paths.diary());
    diary.note_own_work("App", DiaryKind::Added);
    diary.flush();
    assert!(!data.paths.diary().exists());
}

// ---- The page ----

#[test]
fn shows_what_was_asked_for_newest_day_first() {
    let entry = |name: &str, kind, hours_ago, day_only| {
        let when = START - Duration::hours(hours_ago);
        DiaryEntry {
            when: if day_only { day(when) } else { local(when) },
            day_only,
            after: None,
            kind,
            app_id: None,
            name: name.into(),
            publisher: None,
            from_version: None,
            to_version: None,
            by_nara: false,
        }
    };
    let entries = [
        entry("Tray", DiaryKind::StartsWithWindows, 82, false),
        entry("Émile", DiaryKind::Added, 72, true),
        entry("Notepad++", DiaryKind::Updated, 0, false),
        entry("ألعاب", DiaryKind::Removed, 5, false),
        entry("Old", DiaryKind::NoLongerStarts, 960, false),
    ];
    let names = |topic, span, text| {
        let found = query::select(&entries, topic, span, text, START.date());
        found.iter().map(|e| &*e.name).collect::<Vec<_>>()
    };
    use DiarySpan::*;
    let all = |span, text| names(DiaryTopic::All, span, text);

    assert_eq!(all(Any, ""), ["Notepad++", "ألعاب", "Tray", "Émile", "Old"]);
    assert_eq!(names(DiaryTopic::Startup, Any, ""), ["Tray", "Old"]);
    assert_eq!(names(DiaryTopic::Added, Any, ""), ["Émile"]);
    assert_eq!(names(DiaryTopic::Updated, Any, ""), ["Notepad++"]);
    assert_eq!(names(DiaryTopic::Removed, Any, ""), ["ألعاب"]);
    assert_eq!(all(Today, ""), ["Notepad++", "ألعاب"]);
    assert_eq!(all(ThreeDays, ""), ["Notepad++", "ألعاب", "Tray", "Émile"]);
    assert_eq!((all(Week, "").len(), all(Month, "").len()), (4, 4));
    assert_eq!(all(Any, " emil"), ["Émile"]);
    assert_eq!(all(Any, "العاب"), ["ألعاب"]);
}

/// "Since a month" on the last day of March begins on the last day of February.
#[test]
fn a_month_ago_is_a_day_that_exists() {
    let on = |when| DiaryEntry {
        when: local(when),
        day_only: false,
        after: None,
        kind: DiaryKind::Added,
        app_id: None,
        name: "App".into(),
        publisher: None,
        from_version: None,
        to_version: None,
        by_nara: false,
    };
    for (today, first) in [
        (datetime!(2027-03-31 9:00), datetime!(2027-02-28 9:00)),
        (datetime!(2027-01-15 9:00), datetime!(2026-12-15 9:00)),
    ] {
        let entries = [on(first), on(first - days(1))];
        let found = query::select(
            &entries,
            DiaryTopic::All,
            DiarySpan::Month,
            "",
            today.date(),
        );
        assert_eq!(found, [&entries[0]]);
    }
}
