#![allow(clippy::unwrap_used)]

use super::registry::Record;
use super::*;
use crate::system::{LinkTarget, LinkWriter, read_link, system_folder};
use crate::testing::{TestFolder, on_shell_thread};
use nara_core::catalog::CatalogService;
use nara_core::chars::{lower, same_ignoring_case, starts_ignoring_case};
use nara_core::discovery::{exe_keys, file_name, is_uninstaller_file};
use nara_core::model::{EntryKind, LaunchKind, ManualApp, Moment};
use std::collections::{BTreeMap, HashSet};
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::process::Command;
use std::time::{Duration, Instant};
use std::{fs, thread};

fn look(source: &dyn AppSource, options: &ScanOptions) -> Vec<AppCandidate> {
    thread::scope(|scope| {
        let scan = scope.spawn(|| source.scan(options, &Cancellation::default()));
        scan.join().unwrap().unwrap()
    })
}

fn state(source: &dyn AppSource, options: &ScanOptions) -> Option<String> {
    source
        .fingerprint(options, &Cancellation::default())
        .unwrap()
}

/// The only link in that folder.
fn candidate(folder: &TestFolder) -> Option<AppCandidate> {
    let files = listing::files(folder.path(), 0, &[".lnk"]).unwrap();
    assert_eq!(files.len(), 1);
    on_shell_thread(|| candidates::read(&files[0], Source::Desktop, None))
}

// ---- Shortcuts ----------------------------------------------------------------------------------

#[test]
fn reads_everything_from_a_link_with_non_latin_names() {
    let folder = TestFolder::new();
    let exe = folder.file(r"برنامج 日本語\تشغيل.exe");
    let link = LinkWriter {
        target: LinkTarget::Path(&exe),
        arguments: Some("--mode \"وضع خاص\" -x"),
        working_directory: Some(folder.path()),
        description: Some("وصف"),
        icon: Some((&exe, 3)),
    };
    let link = folder.link_as("اختصار بالعربية 🎮", &link);
    let link = on_shell_thread(|| read_link(&link)).unwrap();
    assert!(same_ignoring_case(&link.target.unwrap(), &exe));
    assert_eq!(link.arguments.as_deref(), Some("--mode \"وضع خاص\" -x"));
    assert_eq!(link.working_directory.as_deref(), Some(folder.path()));
    assert_eq!(link.description.as_deref(), Some("وصف"));
    assert_eq!((link.icon_path, link.icon_index), (Some(exe), 3));
    assert_eq!((link.uri, link.is_advertised), (None, false));
}

#[test]
fn missing_target_is_still_reported() {
    let folder = TestFolder::new();
    let exe = folder.file("gone.exe");
    let link = folder.link("gone", &exe);
    fs::remove_file(&exe).unwrap();
    let link = on_shell_thread(|| read_link(&link)).unwrap();
    assert!(same_ignoring_case(&link.target.unwrap(), &exe));
}

#[test]
fn expands_variables_in_targets() {
    let folder = TestFolder::new();
    let link = folder.link("cmd", r"%SystemRoot%\System32\cmd.exe");
    let link = on_shell_thread(|| read_link(&link)).unwrap();
    let expected = format!(r"{}\System32\cmd.exe", std::env::var("SystemRoot").unwrap());
    assert!(same_ignoring_case(&link.target.unwrap(), &expected));
}

#[test]
fn damaged_link_is_nothing() {
    let folder = TestFolder::new();
    let broken = folder.write("broken.lnk", b"this is no shortcut");
    let missing = folder.at("missing.lnk");
    on_shell_thread(|| {
        assert!(read_link(&broken).is_none());
        assert!(read_link(&missing).is_none());
    });
}

#[test]
fn files_become_candidates() {
    let folder = TestFolder::new();
    let exe = folder.file(r"App\tool.exe");
    folder.link("Tool", &exe);
    let url = |name, url: &str| {
        folder.write(name, format!("[InternetShortcut]\nURL={url}").as_bytes());
    };
    url("Dead by Daylight.url", "steam://rungameid/381210");
    url("Site.url", "https://example.com");
    for name in ["My Script.bat", "notes.txt", "Setup_1.2.exe", "broken.lnk"] {
        folder.file(name);
    }
    let files = listing::files(folder.path(), 0, &LAUNCHABLE).unwrap();
    let found = on_shell_thread(|| {
        let found = files.iter();
        let found = found.filter_map(|f| candidates::read(f, Source::StartMenu, None));
        found.map(|c| (c.name, c.kind)).collect::<BTreeMap<_, _>>()
    });
    let expected = [
        ("Tool", EntryKind::App),
        ("Dead by Daylight", EntryKind::Game),
        ("Site", EntryKind::WebLink),
        ("My Script", EntryKind::App),
        ("Setup_1.2", EntryKind::Helper),
    ];
    assert_eq!(
        found,
        expected.map(|(name, kind)| (name.to_owned(), kind)).into()
    );
}

#[test]
fn shortcut_to_a_server_that_is_off_is_read_without_asking_it() {
    let targets = [
        (r"\\192.0.2.77\share\tool.exe", EntryKind::App),
        (r"\\192.0.2.78\photos", EntryKind::Document),
    ];
    for (target, kind) in targets {
        let folder = TestFolder::new();
        folder.link_to_server("Server", target);
        let start = Instant::now();
        let found = candidate(&folder).unwrap();
        assert_eq!(
            (found.target_path.as_deref(), found.kind),
            (Some(target), kind)
        );
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{:?}",
            start.elapsed()
        );
    }
}

#[test]
fn shortcut_that_cannot_be_read_now_is_not_forgotten() {
    let folder = TestFolder::new();
    let link = folder.link("Busy", &folder.file("target.exe"));
    let is_unread = || {
        let found = candidate(&folder).unwrap();
        assert_eq!(
            (found.name.as_str(), &found.launch.unwrap().target),
            ("Busy", &link)
        );
        assert_eq!(found.is_unread, found.target_path.is_none());
        found.is_unread
    };
    assert!(!is_unread());
    let used = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&link)
        .unwrap();
    assert!(is_unread());
    drop(used);
    // Only in the cloud: opening it would download it.
    let attrib = Command::new("attrib")
        .arg("+o")
        .arg(&link)
        .status()
        .unwrap();
    assert!(attrib.success() && is_unread());
}

#[test]
fn folder_that_cannot_be_opened_does_not_hide_the_others() {
    let folder = TestFolder::new();
    let program = folder.file(r"Vendor\Product\app.exe");
    // Archives made on other systems leave such names; without the prefix Windows looks for "Data" instead.
    let odd = format!(r"\\?\{}", folder.at(r"Vendor\Data."));
    fs::create_dir(&odd).unwrap();
    let found = scanner::list(
        &folder.at("Vendor"),
        scanner::THOROUGH,
        &Cancellation::default(),
    );
    fs::remove_dir(&odd).unwrap();
    let found: Vec<_> = found.unwrap().into_iter().map(|p| p.path).collect();
    assert_eq!(found, [program]);
}

/// A virus scanner has every new program open for a moment.
#[test]
fn a_program_that_was_in_use_is_looked_at_again() {
    let folder = TestFolder::new();
    let program = folder.at("tool.exe");
    fs::copy(format!(r"{}\where.exe", system_folder()), &program).unwrap();
    let in_use = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&program)
        .unwrap();
    assert_eq!(program_files::inspect(&program), None);
    drop(in_use);
    assert!(program_files::inspect(&program).is_some());
    let empty = folder.file("empty.exe");
    assert_eq!(program_files::inspect(&empty), None);
}

#[test]
fn an_extra_folder_that_is_away_does_not_hide_the_others() {
    let folder = TestFolder::new();
    let missing = folder.at("missing");
    fs::create_dir_all(folder.at("here")).unwrap();
    let options = ScanOptions {
        extra_folders: vec![missing, folder.at("here")],
        ..ScanOptions::default()
    };
    let source = program_folders::ProgramFolders;
    let state = source.fingerprint(&options, &Cancellation::default());
    assert_eq!(state, Ok(None));
}

#[test]
fn manual_apps_follow_shortcuts_and_urls() {
    let folder = TestFolder::new();
    let exe = folder.file("tool.exe");
    let link = LinkWriter {
        target: LinkTarget::Path(&exe),
        arguments: Some("-a"),
        working_directory: None,
        description: None,
        icon: None,
    };
    let link = folder.link_as("Tool", &link);
    let app = |id: &str, name: &str, target: &str, arguments: Option<&str>| ManualApp {
        id: id.into(),
        name: name.into(),
        target: target.into(),
        arguments: arguments.map(String::from),
        working_directory: None,
        added_at: Moment::now(),
    };
    let options = ScanOptions {
        manual_apps: vec![
            app("1", "By link", &link, None),
            app("2", "Game", "steam://rungameid/5", None),
            app("3", "Uninstall me not", &exe, Some("-b")),
        ],
        ..ScanOptions::default()
    };
    let source = shell(manual::Manual);
    let found = look(&*source, &options);
    let origins: Vec<_> = found
        .iter()
        .filter_map(|c| c.origin_path.as_deref())
        .collect();
    assert_eq!(origins, ["manual:1", "manual:2", "manual:3"]);
    let launch = |index: usize| found[index].launch.as_ref().unwrap();
    assert_eq!(lower(found[0].target_path.as_ref().unwrap()), lower(&exe));
    assert_eq!(found[0].arguments.as_deref(), Some("-a"));
    assert_eq!(
        (launch(0).kind, &launch(0).target),
        (LaunchKind::ShellItem, &link)
    );
    assert_eq!(
        (launch(1).kind, found[1].kind),
        (LaunchKind::Uri, EntryKind::Game)
    );
    assert_eq!(launch(2).arguments.as_deref(), Some("-b"));
    assert_eq!(found[2].kind, EntryKind::App);

    let before = state(&*source, &options);
    assert_eq!(before, state(&*source, &options));
    assert_ne!(before, state(&*source, &ScanOptions::default()));
}

// ---- Programs -----------------------------------------------------------------------------------

#[test]
fn program_that_removes_the_app_is_not_offered_as_the_app() {
    let folder = TestFolder::new();
    let exe = folder.at("fmclean.exe");
    let windows = std::env::var("SystemRoot").unwrap();
    fs::copy(format!(r"{windows}\System32\charmap.exe"), &exe).unwrap();
    let candidate = |uninstall: String| {
        let record = Record {
            key: "x".into(),
            name: "Foto".into(),
            icon: Some(exe.clone()),
            uninstall: Some(uninstall),
            ..Record::default()
        };
        record.into_candidate(&Cancellation::default()).unwrap()
    };
    // The app itself removes itself.
    assert!(candidate(format!("\"{exe}\" /uninstall")).launch.is_some());
    let remover = candidate(format!("\"{exe}\""));
    assert!(remover.launch.is_none() && remover.enrich_only);
    assert_eq!(remover.uninstall_key.as_ref(), exe_keys(&exe, None).first());
}

#[test]
fn extra_folder_lists_portable_apps_and_one_program_per_sub_folder() {
    let folder = TestFolder::new();
    let exe = |name| folder.write(name, &program_files::smallest_program());
    for name in [
        "Portable One.exe",
        "setup.exe",
        r"Big Tool\Big Tool.exe",
        r"Big Tool\helper.exe",
        r"Big Tool\unins000.exe",
        r"Deep\bin\x64\Deep.exe",
    ] {
        exe(name);
    }
    folder.file("Run me.bat");
    folder.file("readme.txt");
    let source = shell(program_folders::ProgramFolders);
    let options = ScanOptions {
        extra_folders: vec![folder.path().into()],
        ..ScanOptions::default()
    };
    let names = || {
        let found = look(&*source, &options).into_iter();
        let found =
            found.filter(|c| starts_ignoring_case(c.origin_path.as_ref().unwrap(), folder.path()));
        let mut names: Vec<_> = found.map(|c| c.name).collect();
        names.sort();
        names
    };
    assert_eq!(names(), ["Big Tool", "Deep", "Portable One", "Run me"]);
    let before = state(&*source, &options);
    exe(r"New\New.exe");
    assert_ne!(before, state(&*source, &options));

    // With libraries beside its programs the folder is one app.
    folder.file("library.dll");
    let found = look(&*source, &options);
    let whole = |c: &&AppCandidate| c.install_location.as_deref() == Some(folder.path());
    assert_eq!(found.iter().filter(whole).count(), 1);
}

// ---- This PC: only what every Windows 11 has ----------------------------------------------------

#[test]
fn every_source_reads_this_pc() {
    let sources = sources();
    let kinds: Vec<_> = sources.iter().map(|s| s.kind()).collect();
    assert_eq!(kinds, Source::ALL);
    for source in sources {
        for found in look(&*source, &ScanOptions::default()) {
            assert_eq!(found.source, source.kind());
            assert!(!found.name.trim().is_empty());
            assert!(
                found.enrich_only || found.launch.is_some(),
                "{}",
                found.name
            );
            let publisher = found.publisher.unwrap_or_default();
            let is_code = publisher.starts_with("ms-resource") || publisher.starts_with("CN=");
            assert!(!is_code, "{publisher}");
        }
    }
}

#[test]
fn shell_lists_windows_own_apps() {
    let found = look(&*shell(apps_folder::AppsFolder), &ScanOptions::default());
    let is_settings = |c: &&AppCandidate| {
        let id = c.aumid.as_deref();
        id.is_some_and(|id| starts_ignoring_case(id, "windows.immersivecontrolpanel_"))
    };
    let settings = found.iter().find(is_settings).unwrap();
    let launch = settings.launch.as_ref().unwrap();
    assert_eq!(
        (launch.kind, settings.kind),
        (LaunchKind::AppsFolder, EntryKind::App)
    );
    assert_eq!(Some(&launch.target), settings.aumid.as_ref());
    assert!(settings.package_family_name.is_some());
    assert!(settings.version.is_some() && settings.publisher.is_some());
}

#[test]
fn second_scan_of_an_unchanged_pc_is_answered_from_the_cache() {
    let folder = TestFolder::new();
    let probe = Box::new(|| Arc::new(DiskProbe::default()) as _);
    let service = CatalogService::new(&folder.paths(), sources(), probe);
    let first = service.rescan(ScanOptions::default()).unwrap();
    assert!(
        first.reports.iter().all(|r| r.error.is_none()),
        "{:?}",
        first.reports
    );
    let entries = &first.catalog.entries;
    assert!(entries.len() > 20, "{} entries", entries.len());
    let ids: HashSet<_> = entries.iter().map(|e| &e.id).collect();
    assert_eq!(ids.len(), entries.len());
    for entry in entries.iter().filter(|e| !e.kind.is_helper()) {
        let target = entry.target_path.as_deref().unwrap_or("");
        assert!(!is_uninstaller_file(file_name(target)), "{target}");
    }
    // Apps may update themselves between the scans, so only the sources that cannot have changed are checked.
    let second = service.rescan(ScanOptions::default()).unwrap();
    let from_cache = second.reports.iter().filter(|r| r.is_from_cache).count();
    assert!(from_cache >= 5, "{:?}", second.reports);
    assert!(second.removed.is_empty());
}
