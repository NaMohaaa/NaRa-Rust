//! The cases of the C# CatalogMergerTests, under the same names. One has no counterpart: here a categorizer cannot fail.

#![allow(clippy::unwrap_used)]

mod find;

use find::*;
use nara_core::discovery::*;
use nara_core::model::*;

const NOW: &str = "2026-01-02T03:04:05+00:00";

#[derive(Default)]
struct Setup<'a> {
    previous: Vec<AppEntry>,
    extra: Vec<String>,
    paths: Option<&'a FakePaths>,
    now: Option<&'a str>,
}

impl Setup<'_> {
    fn merge(self, candidates: Vec<AppCandidate>) -> Vec<AppEntry> {
        let previous = Catalog {
            entries: self.previous,
            ..Catalog::default()
        };
        let context = Context {
            now: Moment::parse(self.now.unwrap_or(NOW)).unwrap(),
            extra_folders: &self.extra,
            paths: self.paths.map(|p| p as &dyn PathProbe),
            categorize: None,
        };
        nara_core::discovery::merge(candidates, &previous, &context)
    }
}

#[derive(Default)]
struct FakePaths {
    missing: Vec<&'static str>,
    away: Vec<&'static str>,
}

impl PathProbe for FakePaths {
    fn check(&self, path: &str) -> PathState {
        let is_in = |paths: &[&str]| paths.iter().any(|p| p.eq_ignore_ascii_case(path));
        match () {
            () if is_in(&self.missing) => PathState::Missing,
            () if is_in(&self.away) => PathState::Away,
            () => PathState::Exists,
        }
    }
}

fn merge<const N: usize>(candidates: [AppCandidate; N]) -> Vec<AppEntry> {
    Setup::default().merge(candidates.into())
}

#[track_caller]
fn single(entries: Vec<AppEntry>) -> AppEntry {
    let [entry] = <[AppEntry; 1]>::try_from(entries).unwrap();
    entry
}

fn names(entries: &[AppEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.name.as_str()).collect()
}

fn text(value: &Option<String>) -> &str {
    value.as_deref().unwrap_or("nothing")
}

fn kind_of(entries: &[AppEntry], name: &str) -> EntryKind {
    entries.iter().find(|e| e.name == name).unwrap().kind
}

// ---- One app, many findings ------------------------------------------------------------------------

#[test]
fn app_found_by_every_source_is_one_entry_with_the_best_of_each() {
    let (exe, folder) = (
        r"C:\Program Files\obs-studio\bin\64bit\obs64.exe",
        r"C:\Program Files\obs-studio",
    );
    let entry = single(merge([
        start_menu("OBS Studio", exe),
        desktop("OBS Studio", exe),
        shell_entry("OBS Studio", exe),
        AppCandidate {
            version: Some("31.0.1".into()),
            install_location: Some(folder.into()),
            ..by(registry("OBS Studio", Some(exe)), "OBS Project")
        },
        in_folder("OBS Studio", exe, Some(folder)),
    ]));
    assert_eq!(entry.name, "OBS Studio");
    assert_eq!(
        entry.launch,
        LaunchSpec::new(LaunchKind::ShellItem, r"C:\Start\OBS Studio.lnk")
    );
    assert_eq!(text(&entry.target_path), exe);
    assert_eq!(text(&entry.publisher), "OBS Project");
    assert_eq!(text(&entry.version), "31.0.1");
    let sources = [
        Source::StartMenu,
        Source::Desktop,
        Source::AppsFolder,
        Source::Registry,
        Source::ProgramFolders,
    ];
    assert_eq!(entry.sources, sources.into_iter().collect());
}

#[test]
fn paths_that_differ_in_case_and_slashes_are_the_same_program() {
    single(merge([
        start_menu(
            "Riot Client",
            r"C:\Riot Games\Riot Client\RiotClientServices.exe",
        ),
        desktop(
            "Riot Client",
            "c:/riot games/riot client/riotclientservices.exe",
        ),
    ]));
}

#[test]
fn arguments_that_only_say_where_the_app_was_started_from_are_ignored() {
    let exe = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    single(merge([
        with_arguments(
            start_menu("Google Chrome", exe),
            "--source-shortcut-location=start-menu",
        ),
        with_arguments(
            desktop("Google Chrome", exe),
            "--source-shortcut-location=desktop",
        ),
        desktop("Chrome", exe),
    ]));
}

#[test]
fn command_that_removes_a_program_is_its_uninstaller_in_every_language() {
    let (app, remover) = (
        r"C:\Program Files\Foto\foto.exe",
        r"C:\Program Files\Foto\fmclean.exe",
    );
    let entries = merge([
        AppCandidate {
            uninstall_key: Some(exe_keys(remover, Some("/all")).remove(0)),
            ..registry("Foto", Some(app))
        },
        start_menu("Foto", app),
        with_arguments(start_menu("Foto törlése", remover), "/all"),
        start_menu("Foto rensning", remover),
    ]);
    assert_eq!(kind_of(&entries, "Foto"), EntryKind::App);
    assert_eq!(kind_of(&entries, "Foto törlése"), EntryKind::Uninstaller);
    assert_eq!(kind_of(&entries, "Foto rensning"), EntryKind::App); // other arguments, another purpose
}

#[test]
fn app_that_is_registered_as_its_own_uninstaller_stays_an_app() {
    let app = r"C:\Program Files\Foto\foto.exe";
    let record = AppCandidate {
        uninstall_key: Some(exe_keys(app, None).remove(0)),
        ..registry("Foto", Some(app))
    };
    assert_eq!(
        single(merge([record, start_menu("Foto Deluxe", app)])).kind,
        EntryKind::App
    );
}

#[test]
fn store_app_wins_over_shortcuts_to_it() {
    let aumid = "BytedancePte.Ltd.TikTok_6yccndn6064se!App";
    let shortcut = desktop(
        "TikTok",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge_proxy.exe",
    );
    let entry = single(merge([
        by(packaged("TikTok", aumid), "Bytedance Pte. Ltd."),
        with_aumid(
            with_arguments(shortcut, "--app-id=nlalbmkafgmoifbeooblidblkmlhhpnc"),
            aumid,
        ),
    ]));
    assert_eq!(entry.launch.kind, LaunchKind::AppsFolder);
    assert_eq!(entry.target_path, None); // the browser stub is not where the app lives
    assert!(entry.is_packaged());
}

#[test]
fn squirrel_apps_are_one_entry_whatever_starts_them() {
    let local = r"C:\Users\me\AppData\Local\Discord";
    let at = |file: &str| format!(r"{local}\{file}");
    let started = with_arguments(
        start_menu("Discord", &at("Update.exe")),
        "--processStart Discord.exe",
    );
    let entry = single(merge([
        with_aumid(started, "com.squirrel.Discord.Discord"),
        desktop("Discord", &at(r"app-1.0.9001\Discord.exe")),
        AppCandidate {
            install_location: Some(local.into()),
            ..by(registry("Discord", Some(&at("app.ico"))), "Discord Inc.")
        },
        in_folder("Discord", &at(r"app-1.0.9001\Discord.exe"), Some(local)),
    ]));
    assert_eq!(text(&entry.publisher), "Discord Inc.");
}

#[test]
fn update_exe_starting_two_programs_gives_two_apps() {
    let update = r"C:\Users\me\AppData\Local\Suite\Update.exe";
    let entries = merge([
        with_arguments(start_menu("Suite Mail", update), "--processStart Mail.exe"),
        with_arguments(start_menu("Suite Chat", update), "--processStart Chat.exe"),
    ]);
    assert_eq!(entries.len(), 2);
}

#[test]
fn launcher_stub_and_real_program_are_one_app_started_through_the_start_menu() {
    let cases = [
        (
            "Battle.net",
            r"C:\Program Files (x86)\Battle.net\Battle.net Launcher.exe",
            r"C:\Program Files (x86)\Battle.net\Battle.net.exe",
        ),
        (
            "TikTok LIVE Studio",
            r"C:\Program Files\TikTok LIVE Studio\TikTok LIVE Studio Launcher.exe",
            r"C:\Program Files\TikTok LIVE Studio\1.37.2\TikTok LIVE Studio.exe",
        ),
    ];
    for (name, stub, real) in cases {
        let entry = single(merge([
            start_menu(name, stub),
            desktop(name, real),
            registry_app(name, real),
        ]));
        assert_eq!(text(&entry.target_path), stub);
        assert_eq!(entry.launch.kind, LaunchKind::ShellItem);
        assert!(entry.launch.target.ends_with(".lnk"));
    }
}

#[test]
fn two_shortcuts_with_different_names_meet_through_the_uninstall_entry() {
    let folder = r"C:\Program Files\LGHUB";
    let hub = format!(r"{folder}\lghub.exe");
    let entry = single(merge([
        start_menu("LGHUB", &hub),
        start_menu(
            "Logitech G HUB",
            &format!(r"{folder}\system_tray\lghub_system_tray.exe"),
        ),
        AppCandidate {
            install_location: Some(folder.into()),
            ..by(registry("Logitech G HUB", Some(&hub)), "Logitech")
        },
    ]));
    assert_eq!(entry.name, "Logitech G HUB");
    assert_eq!(entry.launch.target, r"C:\Start\Logitech G HUB.lnk");
}

#[test]
fn program_on_the_desktop_that_only_starts_the_installed_browser_is_not_a_second_browser() {
    let firefox = r"C:\Program Files\Mozilla Firefox\firefox.exe";
    let entry = single(merge([
        by(start_menu("Firefox", firefox), "Mozilla Corporation"),
        by(
            loose_program("Firefox", r"C:\Users\me\Desktop\Firefox.exe"),
            "Mozilla",
        ),
    ]));
    assert_eq!(text(&entry.target_path), firefox);
}

#[test]
fn steam_shortcut_and_library_manifest_are_the_same_game() {
    let entry = single(merge([
        game(
            "Dead by Daylight",
            "steam://rungameid/381210",
            r"G:\SteamLibrary\steamapps\common\Dead by Daylight",
        ),
        desktop("Dead by Daylight", "steam://rungameid/381210"),
        with_arguments(
            start_menu("DbD", r"C:\Program Files (x86)\Steam\steam.exe"),
            "-applaunch 381210",
        ),
    ]));
    assert_eq!(entry.kind, EntryKind::Game);
    assert_eq!(entry.name, "Dead by Daylight");
    assert_eq!(entry.target_path, None);
}

#[test]
fn epic_shortcut_matches_its_manifest_despite_other_options() {
    single(merge([
        game(
            "Kena",
            "com.epicgames.launcher://apps/abc?action=launch&silent=true",
            r"D:\Epic\Kena",
        ),
        desktop("Kena", "com.epicgames.launcher://apps/abc?action=launch"),
    ]));
}

// ---- Things that must stay apart -------------------------------------------------------------------

#[test]
fn same_name_alone_never_merges() {
    let web = start_menu_in(
        "Brave Apps",
        "Some Remote",
        r"C:\Program Files\Brave\Application\chrome_proxy.exe",
    );
    let entries = merge([
        by(
            start_menu(
                "Some Remote",
                r"C:\Users\me\AppData\Local\Programs\Some Remote\Some Remote.exe",
            ),
            "Some Company",
        ),
        with_arguments(
            web,
            "--profile-directory=Default --app-id=abcdefghijklmnopabcdefghijklmnop",
        ),
    ]);
    assert_eq!(entries.len(), 2);
    assert_ne!(entries[0].id, entries[1].id);
}

#[test]
fn web_apps_are_told_apart_by_id_even_if_windows_lists_them_without_arguments() {
    let proxy = r"C:\Program Files\Brave\Application\chrome_proxy.exe";
    let shortcut = |name, id: &str| {
        with_arguments(
            start_menu(name, proxy),
            &format!("--app-id={}", id.repeat(32)),
        )
    };
    let entries = merge([
        with_aumid(shortcut("Mail", "a"), "Brave._crx_a"),
        with_aumid(shell_entry("Mail", proxy), "Brave._crx_a"),
        with_aumid(shortcut("Maps", "b"), "Brave._crx_b"),
        with_aumid(shell_entry("Maps", proxy), "Brave._crx_b"),
    ]);
    assert_eq!(names(&entries), ["Mail", "Maps"]);
}

#[test]
fn two_versions_side_by_side_are_two_apps() {
    let (old, new) = (
        r"C:\Program Files\Blender Foundation\Blender 5.0\blender-launcher.exe",
        r"C:\Program Files\Blender Foundation\Blender 5.1\blender-launcher.exe",
    );
    let entries = merge([
        start_menu("Blender 5.0", old),
        start_menu("Blender 5.1", new),
        AppCandidate {
            version: Some("5.0.1".into()),
            ..registry_app("Blender", old)
        },
        AppCandidate {
            version: Some("5.1.1".into()),
            ..registry_app("Blender", new)
        },
    ]);
    let found: Vec<_> = entries
        .iter()
        .map(|e| (e.name.as_str(), text(&e.version)))
        .collect();
    assert_eq!(found, [("Blender 5.0", "5.0.1"), ("Blender 5.1", "5.1.1")]);
}

#[test]
fn two_modes_of_one_game_are_two_entries() {
    let entries = merge([
        desktop(
            "Call of Duty Black Ops II - Multiplayer",
            "steam://rungameid/202990",
        ),
        desktop(
            "Call of Duty Black Ops II - Zombies",
            "steam://rungameid/212910",
        ),
    ]);
    assert_eq!(entries.len(), 2);
}

#[test]
fn meaningful_arguments_make_separate_apps() {
    let (cmd, note) = (r"C:\Windows\System32\cmd.exe", r"C:\Office\ONENOTE.EXE");
    let entries = merge([
        start_menu("Command Prompt", cmd),
        with_arguments(
            start_menu("Node.js command prompt", cmd),
            r#"/k "C:\Program Files\nodejs\nodevars.bat""#,
        ),
        with_arguments(
            start_menu("Sticky Notes (new)", note),
            "/memoryWindow start",
        ),
        start_menu("OneNote", note),
    ]);
    assert_eq!(
        names(&entries),
        [
            "Command Prompt",
            "Node.js command prompt",
            "OneNote",
            "Sticky Notes (new)"
        ]
    );
}

#[test]
fn store_app_and_web_link_with_the_same_name_stay_apart() {
    let link = start_menu_in("Java", "Get Help", "https://java.com/help");
    let entries = merge([
        packaged("Get Help", "Microsoft.GetHelp_8wekyb3d8bbwe!App"),
        AppCandidate {
            kind: EntryKind::WebLink,
            ..link
        },
    ]);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries.iter().filter(|e| e.kind.is_helper()).count(), 1);
}

#[test]
fn two_editions_the_vendor_lists_next_to_each_other_keep_their_full_names() {
    let folder = r"C:\Program Files\Cheat Engine";
    let at = |file: &str| format!(r"{folder}\{file}");
    let entries = merge([
        start_menu("Cheat Engine", &at("Cheat Engine.exe")),
        start_menu("Cheat Engine (32-bit)", &at("cheatengine-i386.exe")),
        start_menu("Cheat Engine (64-bit)", &at("cheatengine-x86_64.exe")),
        AppCandidate {
            install_location: Some(folder.into()),
            ..registry("Cheat Engine 7.6", None)
        },
    ]);
    assert_eq!(
        names(&entries),
        [
            "Cheat Engine",
            "Cheat Engine (32-bit)",
            "Cheat Engine (64-bit)"
        ]
    );
}

#[test]
fn programs_of_one_suite_are_not_welded_together_by_a_shared_product_name() {
    let at = |file: &str| format!(r"C:\Program Files\Microsoft Office\root\Office16\{file}");
    let entries = merge([
        start_menu("Word", &at("WINWORD.EXE")),
        start_menu("Excel", &at("EXCEL.EXE")),
        start_menu("PowerPoint", &at("POWERPNT.EXE")),
        app_path("Microsoft Office", &at("WINWORD.EXE")),
        app_path("Microsoft Office", &at("EXCEL.EXE")),
        app_path("Microsoft Office", &at("POWERPNT.EXE")),
    ]);
    assert_eq!(names(&entries), ["Excel", "PowerPoint", "Word"]);
}

#[test]
fn id_copied_from_a_sample_program_does_not_unite_strangers() {
    let sample = "Microsoft.Samples.DesktopToasts";
    let entries = merge([
        with_aumid(
            start_menu("ESET Online Scanner", r"C:\Program Files\ESET\scan.exe"),
            sample,
        ),
        with_aumid(
            start_menu("Other Tool", r"C:\Program Files\Other\tool.exe"),
            sample,
        ),
    ]);
    assert_eq!(entries.len(), 2);
}

#[test]
fn uninstaller_never_joins_its_app() {
    let exe = r"C:\Program Files\Thing\thing.exe";
    let uninstaller = AppCandidate {
        kind: EntryKind::Uninstaller,
        ..start_menu("Uninstall Thing", exe)
    };
    assert_eq!(merge([start_menu("Thing", exe), uninstaller]).len(), 2);
}

// ---- Dead and disconnected targets -----------------------------------------------------------------

#[test]
fn dead_shortcut_is_dropped_and_the_next_best_route_takes_over() {
    let paths = FakePaths {
        missing: vec![r"C:\Program Files (x86)\Steam\Steam\Steam.exe"],
        ..FakePaths::default()
    };
    let steam = r"C:\Program Files (x86)\Steam\steam.exe";
    let entry = single(
        Setup {
            paths: Some(&paths),
            ..Setup::default()
        }
        .merge(vec![
            start_menu("Steam", r"C:\Program Files (x86)\Steam\Steam\Steam.exe"),
            desktop("steam - Shortcut", steam),
            in_folder("Steam", steam, Some(r"C:\Program Files (x86)\Steam")),
        ]),
    );
    assert_eq!(entry.name, "Steam");
    assert_eq!(
        entry.launch.target,
        r"C:\Users\me\Desktop\steam - Shortcut.lnk"
    );
}

#[test]
fn target_on_an_unplugged_drive_is_kept() {
    let paths = FakePaths {
        away: vec![r"X:\Tools\tool.exe"],
        ..FakePaths::default()
    };
    single(
        Setup {
            paths: Some(&paths),
            ..Setup::default()
        }
        .merge(vec![start_menu("Tool", r"X:\Tools\tool.exe")]),
    );
}

#[test]
fn uninstalled_game_is_gone_although_its_manifest_was_cached() {
    let folder = r"G:\SteamLibrary\steamapps\common\Gone";
    let paths = FakePaths {
        missing: vec![folder],
        ..FakePaths::default()
    };
    let entries = Setup {
        paths: Some(&paths),
        ..Setup::default()
    }
    .merge(vec![game("Gone", "steam://rungameid/1", folder)]);
    assert_eq!(entries, []);
}

// ---- Guesses ---------------------------------------------------------------------------------------

#[test]
fn registry_only_enriches() {
    assert_eq!(
        merge([registry(
            "Microsoft Visual C++ 2015 Redistributable (x64)",
            None
        )]),
        []
    );
}

#[test]
fn entry_left_behind_by_an_older_version_does_not_win() {
    let exe = r"C:\Program Files\SoundSwitch\SoundSwitch.exe";
    let record = |version: &str, installed| AppCandidate {
        version: Some(version.into()),
        installed_at: Moment::parse(installed),
        ..registry(&format!("SoundSwitch {version}"), Some(exe))
    };
    let (newer, older) = (
        record("7.3.3.0", NOW),
        record("7.2.0.0", "2025-12-17T03:04:05+00:00"),
    );
    assert_eq!(
        text(&single(merge([start_menu("SoundSwitch", exe), older, newer])).version),
        "7.3.3.0"
    );
}

#[test]
fn registry_can_create_an_app_that_has_no_shortcut() {
    let rtss = r"C:\Program Files (x86)\RivaTuner Statistics Server\RTSS.exe";
    let entry = single(merge([by(
        registry_app("RivaTuner Statistics Server 7.3.7", rtss),
        "Unwinder",
    )]));
    assert_eq!(entry.name, "RivaTuner Statistics Server");
    assert_eq!(entry.launch.kind, LaunchKind::ShellItem);
}

#[test]
fn programs_found_in_folders_disappear_behind_a_shortcut_to_the_same_product() {
    let entry = single(merge([
        start_menu(
            "Product",
            r"C:\Program Files\Vendor\Product\bin\product.exe",
        ),
        in_folder(
            "Product Helper Thing",
            r"C:\Program Files\Vendor\Product\tools\other.exe",
            Some(r"C:\Program Files\Vendor"),
        ),
        app_path(
            "Product Shell",
            r"C:\Program Files\Vendor\Product\bin\shell.exe",
        ),
    ]));
    assert_eq!(entry.name, "Product");
}

#[test]
fn second_product_of_a_vendor_is_not_hidden_by_the_first() {
    let entries = merge([
        start_menu("First", r"C:\Program Files\Vendor\First\first.exe"),
        registry_app("Second", r"C:\Program Files\Vendor\Second\second.exe"),
    ]);
    assert_eq!(names(&entries), ["First", "Second"]);
}

#[test]
fn folder_the_user_added_shows_its_programs_even_next_to_a_known_app() {
    let extra = vec![r"D:\Tools".to_owned()];
    let entries = Setup {
        extra,
        ..Setup::default()
    }
    .merge(vec![
        start_menu("Known", r"D:\Tools\known.exe"),
        in_folder("Extra", r"D:\Tools\extra.exe", None),
    ]);
    assert_eq!(names(&entries), ["Extra", "Known"]);
}

#[test]
fn desktop_program_of_a_store_app_does_not_show_twice() {
    let program = r"C:\Program Files (x86)\Microsoft\Copilot\Application\copilotapp.exe";
    single(merge([
        by(
            packaged("Copilot", "Microsoft.MicrosoftOfficeHub_8wekyb3d8bbwe!App"),
            "Microsoft Corporation",
        ),
        by(registry_app("Copilot", program), "Microsoft Corporation"),
    ]));
}

// ---- Ids -------------------------------------------------------------------------------------------

#[test]
fn ids_survive_everything_that_keeps_one_key() {
    let (v1, v2) = (
        r"C:\Program Files\App\1.0.0\app.exe",
        r"C:\Program Files\App\2.0.0\app.exe",
    );
    let first = merge([start_menu("App", v1), desktop("App", v1)]);
    let (id, first_seen) = (first[0].id.clone(), first[0].first_seen);

    // The update moves the program, the shortcut stays.
    let later = Some("2026-03-04T05:06:07+00:00");
    let second = Setup {
        previous: first,
        now: later,
        ..Setup::default()
    }
    .merge(vec![start_menu("App", v2)]);
    assert_eq!(
        (second.len(), &second[0].id, second[0].first_seen),
        (1, &id, first_seen)
    );

    // The Start Menu shortcut is replaced by a desktop one to the same program, with another name.
    let third = single(
        Setup {
            previous: second,
            ..Setup::default()
        }
        .merge(vec![desktop("My App", v2)]),
    );
    assert_eq!((third.id, third.name.as_str()), (id, "My App"));
}

#[test]
fn ids_are_unique_when_one_old_entry_falls_into_two() {
    let exe = r"C:\App\app.exe";
    let before = merge([start_menu("App", exe), desktop("App", exe)]);
    let id = before[0].id.clone();
    let after = Setup {
        previous: before,
        ..Setup::default()
    }
    .merge(vec![
        start_menu("App", exe),
        desktop("App", r"C:\Other\other.exe"),
    ]);
    assert_eq!(after.len(), 2);
    assert_ne!(after[0].id, after[1].id);
    assert_eq!(after.iter().filter(|e| e.id == id).count(), 1);
}

#[test]
fn fresh_id_does_not_depend_on_time_or_machine_state() {
    let a = merge([start_menu("App", r"C:\App\app.exe")]);
    let later = Setup {
        now: Some("2030-01-01T00:00:00+03:00"),
        ..Setup::default()
    };
    let b = later.merge(vec![start_menu("App", r"C:\App\app.exe")]);
    assert_eq!(a[0].id, b[0].id);
    assert!(a[0].id.len() == 12 && a[0].id.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
}

#[test]
fn adding_a_known_program_by_hand_keeps_its_proper_name() {
    let exe = r"C:\Program Files\7-Zip\7zFM.exe";
    let scanned = || start_menu("7-Zip File Manager", exe);
    assert_eq!(
        single(merge([scanned(), manual("7zFM", exe, "m1")])).name,
        "7-Zip File Manager"
    );
    assert_eq!(
        single(merge([scanned(), manual("Zipper", exe, "m1")])).name,
        "Zipper"
    );
    assert_eq!(single(merge([manual("7zFM", exe, "m1")])).name, "7zFM");
}

#[test]
fn manual_app_keeps_its_name_and_joins_the_scanned_one() {
    let exe = r"C:\Program Files\App\app.exe";
    let before = merge([start_menu("App", exe)]);
    let id = before[0].id.clone();
    let both = vec![
        start_menu("App", exe),
        manual("My own name 2.0.1", exe, "m1"),
    ];
    let entry = single(
        Setup {
            previous: before,
            ..Setup::default()
        }
        .merge(both),
    );
    assert_eq!((entry.name.as_str(), entry.id), ("My own name 2.0.1", id));
    assert!(entry.sources.has(Source::Manual));
}

fn mixed_pc() -> Vec<AppCandidate> {
    let (hub, ce, local) = (
        r"C:\Program Files\LGHUB",
        r"C:\Program Files\Cheat Engine",
        r"C:\Users\me\AppData\Local\Discord",
    );
    let at = |folder: &str, file: &str| format!(r"{folder}\{file}");
    vec![
        start_menu("LGHUB", &at(hub, "lghub.exe")),
        start_menu(
            "Logitech G HUB",
            &at(hub, r"system_tray\lghub_system_tray.exe"),
        ),
        AppCandidate {
            install_location: Some(hub.into()),
            ..by(
                registry("Logitech G HUB", Some(&at(hub, "lghub.exe"))),
                "Logitech",
            )
        },
        in_folder("LGHUB", &at(hub, "lghub.exe"), Some(hub)),
        start_menu("Cheat Engine", &at(ce, "Cheat Engine.exe")),
        start_menu("Cheat Engine (64-bit)", &at(ce, "cheatengine-x86_64.exe")),
        in_folder("Cheat Engine", &at(ce, "cheatengine-x86_64.exe"), Some(ce)),
        AppCandidate {
            install_location: Some(ce.into()),
            ..registry("Cheat Engine 7.6", None)
        },
        with_arguments(
            start_menu("Discord", &at(local, "Update.exe")),
            "--processStart Discord.exe",
        ),
        desktop("Discord", &at(local, r"app-1.0.9001\Discord.exe")),
        packaged(
            "Calculator",
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
        ),
        game(
            "Dead Space",
            "steam://rungameid/1693980",
            r"G:\s\Dead Space",
        ),
        desktop("Dead Space", "steam://rungameid/1693980"),
        manual("Mine", r"D:\mine.exe", "x"),
    ]
}

#[test]
fn input_order_does_not_matter() {
    let mut all = mixed_pc();
    let expected = Setup::default().merge(all.clone());
    let mut random = Random::new(12345);
    for round in 0..50 {
        random.shuffle(&mut all);
        assert!(
            identical(&expected, &Setup::default().merge(all.clone())),
            "round {round}"
        );
    }
}

#[test]
fn merging_an_unchanged_pc_twice_changes_nothing() {
    let first = Setup::default().merge(mixed_pc());
    let later = Setup {
        previous: first.clone(),
        now: Some("2026-01-05T03:04:05+00:00"),
        ..Setup::default()
    };
    assert!(identical(&first, &later.merge(mixed_pc())));

    // An app that only the registry knows keeps its id and date too.
    let pc = || {
        vec![
            start_menu("A", r"C:\A\a.exe"),
            packaged("B", "B_1234567890abc!App"),
            registry_app("C", r"C:\Program Files\C\c.exe"),
        ]
    };
    let first = Setup::default().merge(pc());
    let later = Setup {
        previous: first.clone(),
        now: Some("2026-01-05T03:04:05+00:00"),
        ..Setup::default()
    };
    assert_eq!(first.len(), 3);
    assert!(identical(&first, &later.merge(pc())));
}

#[test]
fn a_shared_folder_added_by_hand_keeps_the_name_it_was_given() {
    let folder = manual("games", r"\\nas\games", "1");
    let shortcut = AppCandidate {
        kind: EntryKind::Document,
        ..desktop("Spiele auf dem NAS", r"\\nas\games")
    };
    let entries = Setup::default().merge(vec![folder, shortcut]);
    assert_eq!(
        (entries.len(), entries[0].name.as_str(), entries[0].kind),
        (1, "games", EntryKind::App)
    );
}

#[test]
fn a_catalog_that_does_not_say_its_schema_has_none() {
    assert_eq!(serde_json::from_str::<Catalog>("{}").unwrap().schema, 0);
}

// ---- Names, publishers, categories -----------------------------------------------------------------

#[test]
fn start_menu_names_are_cleaned_but_not_mutilated() {
    let cases = [
        ("Revo Uninstaller", "Revo Uninstaller"),
        ("Blender 5.1", "Blender 5.1"),
        ("Movie Box 8.7.0", "Movie Box"),
        ("SoundSwitch - Shortcut", "SoundSwitch"),
        ("Dead Space 2", "Dead Space 2"),
    ];
    for (raw, expected) in cases {
        assert_eq!(
            single(merge([start_menu(raw, r"C:\Program Files\X\x.exe")])).name,
            expected
        );
    }
}

#[test]
fn store_name_beats_file_name_and_registry_beats_version_info() {
    let (folder, exe) = (
        r"C:\Program Files (x86)\RTSS",
        r"C:\Program Files (x86)\RTSS\RTSS.exe",
    );
    let record = registry("RivaTuner Statistics Server 7.3.7 (x86)", Some(exe));
    let entry = single(merge([
        in_folder("RTSS", exe, Some(folder)),
        AppCandidate {
            install_location: Some(folder.into()),
            ..record
        },
    ]));
    assert_eq!(entry.name, "RivaTuner Statistics Server");
}

#[test]
fn category_comes_from_the_categorizer_that_sees_the_finished_entry() {
    let categorize = |e: &AppEntry| match (e.kind, e.name.as_str()) {
        (EntryKind::Game, "Dead Space") => Category::Games,
        _ => Category::Other,
    };
    let context = Context {
        now: Moment::parse(NOW).unwrap(),
        extra_folders: &[],
        paths: None,
        categorize: Some(&categorize),
    };
    let found = vec![game("Dead Space", "steam://rungameid/1", r"G:\x")];
    let entry = single(nara_core::discovery::merge(
        found,
        &Catalog::default(),
        &context,
    ));
    assert_eq!(entry.auto_category, Category::Games);
}

// ---- The files of the C# version -------------------------------------------------------------------

#[test]
fn a_catalog_is_written_as_the_csharp_version_writes_it() {
    let json = r#"{"schema":1,"lastScan":"2026-01-02T03:04:05.67+03:00","entries":[{"id":"1","name":"الحاسبة","launch":{"kind":"ShellItem","target":"C:\\a.lnk"},"kind":"SystemTool","kindReason":"Windows tool","iconIndex":-3,"autoCategory":"system","keys":["exe:a|"],"originPaths":[],"sources":"AppsFolder, StartMenu","firstSeen":"0001-01-01T00:00:00+00:00","installedAt":"2025-12-31T23:59:59.1234567-08:30"}]}"#;
    let catalog: Catalog = serde_json::from_str(json).unwrap();
    assert_eq!(catalog.entries[0].auto_category, Category::Windows);
    assert_eq!(serde_json::to_string(&catalog).unwrap(), json);
}

#[test]
fn a_category_of_a_later_version_is_other() {
    assert_eq!(
        serde_json::from_str::<Category>("\"astrology\"").unwrap(),
        Category::Other
    );
}

#[test]
fn sources_are_written_with_the_names_of_the_csharp_version() {
    let read = |json: &str| serde_json::from_str::<Sources>(json);
    let written = |sources: Sources| serde_json::to_string(&sources).unwrap();
    for json in [
        "\"None\"",
        "\"All\"",
        "\"Games\"",
        "\"Desktop, Registry, Manual\"",
    ] {
        assert_eq!(written(read(json).unwrap()), json);
    }
    let all_names =
        "\"AppsFolder, StartMenu, Desktop, Registry, AppPaths, ProgramFolders, Games, Manual\"";
    assert_eq!(read(all_names).unwrap(), Sources::ALL);
    assert_eq!(
        read("\"startmenu,games\"").unwrap(),
        [Source::StartMenu, Source::Games].into_iter().collect()
    );
    assert!(read("\"Moon\"").is_err());
}
