#![allow(clippy::unwrap_used)]

use super::shortcuts::safe_name;
use super::*;
use crate::system::{Link, LinkTarget, LinkWriter, decode};
use crate::testing::TestFolder;
use nara_core::language::Language;
use nara_core::model::{Category, EntryKind, Moment, Sources};
use std::collections::HashMap;
use std::env;
use std::time::{Duration, Instant};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

/// The windows of started programs stay hidden.
struct Test {
    folder: TestFolder,
    launcher: Launcher,
}

impl Test {
    fn new() -> Self {
        let folder = TestFolder::new();
        let launcher = Launcher {
            shortcuts: Some(folder.folder("desktop")),
            window: SW_HIDE,
        };
        Self { folder, launcher }
    }

    fn launch(&self, kind: LaunchKind, target: &str) -> Outcome {
        self.launcher.launch(&LaunchSpec::new(kind, target), false)
    }

    /// What a script wrote. "done" is written last, so everything is there with it.
    fn read(&self, name: &str) -> String {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let text = fs::read(self.folder.at(name))
                .map(|b| decode(&b))
                .unwrap_or_default();
            if text.contains("done") {
                return text;
            }
            assert!(Instant::now() < end, "{name} was not written; got: {text}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn link(&self, name: &str, target: &str) -> String {
        self.folder.link(name, target)
    }

    fn create(
        &self,
        entry: &AppEntry,
        name: &str,
        spec: &LaunchSpec,
    ) -> Result<String, LaunchError> {
        self.launcher.create_desktop_shortcut(entry, name, spec)
    }
}

fn cmd() -> String {
    format!(r"{}\System32\cmd.exe", env::var("SystemRoot").unwrap())
}

fn entry(launch: LaunchSpec, target: Option<&str>) -> AppEntry {
    AppEntry {
        id: "t".into(),
        name: "Test app".into(),
        launch,
        kind: EntryKind::App,
        kind_reason: None,
        target_path: target.map(String::from),
        arguments: None,
        working_directory: None,
        aumid: None,
        package_family_name: None,
        publisher: None,
        version: None,
        description: None,
        install_location: None,
        icon_path: None,
        icon_index: 0,
        auto_category: Category::Other,
        keys: Vec::new(),
        origin_paths: Vec::new(),
        sources: Sources::NONE,
        first_seen: Moment::now(),
        installed_at: None,
    }
}

fn item(target: &str) -> LaunchSpec {
    LaunchSpec::new(LaunchKind::ShellItem, target)
}

fn link_at(path: &str) -> Link {
    on_shell_thread(|| read_link(path)).unwrap()
}

// ---- Starting -----------------------------------------------------------------------------------

#[test]
fn starts_a_program_with_arguments_in_its_own_folder() {
    let test = Test::new();
    // The console writes Arabic only when it is told to.
    let output = env::temp_dir().join(format!("nara rust {}.txt", std::process::id()));
    let output = output.to_str().unwrap();
    let spec = LaunchSpec {
        arguments: Some(format!("/c cd > \"{output}\" & echo done >> \"{output}\"")),
        ..item(&cmd())
    };
    test.launcher.launch(&spec, false).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let text = loop {
        let text = fs::read_to_string(output).unwrap_or_default();
        if text.contains("done") || Instant::now() > end {
            break text;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    fs::remove_file(output).unwrap();
    assert!(text.to_lowercase().contains(r"\system32"), "{text}");
}

#[test]
fn starts_a_batch_file_in_the_requested_folder() {
    let test = Test::new();
    let script = b"@echo %~1> result.txt\r\n@echo done>> result.txt\r\n";
    let script = test.folder.write("run me.bat", script);
    let spec = LaunchSpec {
        arguments: Some("\"hello world\"".into()),
        working_directory: Some(test.folder.folder("work here")),
        ..item(&format!("\"{script}\""))
    };
    test.launcher.launch(&spec, false).unwrap();
    assert!(
        test.read(r"work here\result.txt")
            .starts_with("hello world")
    );
}

#[test]
fn a_missing_start_folder_falls_back_to_the_folder_of_the_program() {
    let test = Test::new();
    let spec = LaunchSpec {
        working_directory: Some(r"C:\No such folder\at all".into()),
        ..item(&test.folder.write("here.bat", b"@echo done> here.txt\r\n"))
    };
    test.launcher.launch(&spec, false).unwrap();
    test.read("here.txt");
}

#[test]
fn a_shortcut_and_an_item_without_a_path_start_the_same_way() {
    let test = Test::new();
    let script = b"@echo %~1 done> \"%~dp0%~2.txt\"\r\n";
    let script = test.folder.write("item.bat", script);
    let spec = LaunchSpec {
        arguments: Some("\"a b\" link".into()),
        ..item(&test.link("item", &script))
    };
    test.launcher.launch(&spec, false).unwrap();
    assert!(test.read("link.txt").contains("a b done"));
    // Stands in for an item of the Apps folder.
    on_shell_thread(|| {
        execute(&executor::Request {
            what: executor::What::Item(&ItemList::parse(&script).unwrap()),
            arguments: Some("\"a b\" item"),
            folder: None,
            as_admin: false,
            window: SW_HIDE,
        })
    })
    .unwrap();
    assert!(test.read("item.txt").contains("a b done"));
}

/// The variables belong to the whole process, so everything about them is in one test.
#[test]
fn programs_get_the_environment_as_it_is_now_and_nothing_private() {
    let test = Test::new();
    let path = env::var("PATH").unwrap();
    let set = |name: &str, value: &str| {
        // SAFETY: on Windows this can be used from every thread at any time.
        unsafe { env::set_var(name, value) }
    };
    set("NARA_LEAK_PROBE", "1");
    set("NEXUS_LEAK_PROBE", "1");
    set("DOTNET_LEAK_PROBE", "1");
    set("UNRELATED_PROBE", "1");
    // As if an installer had changed it since NaRa started.
    set("PATH", r"C:\Outdated");
    let script = b"@set > env.txt\r\n@echo done>> env.txt\r\n";
    let script = test.folder.write("env.bat", script);
    let result = test.launch(LaunchKind::ShellItem, &script);
    let text = test.read("env.txt");
    set("PATH", &path);
    result.unwrap();
    assert!(!text.contains("LEAK_PROBE"), "{text}");
    assert!(!text.contains(r"C:\Outdated"));
    assert!(text.contains("UNRELATED_PROBE=1"));
}

#[test]
fn variables_the_user_configured_in_windows_are_put_back() {
    let current = [
        ("DOTNET_ROOT", "nara"),
        ("Nara_Data", "x"),
        ("DOTNET_SAME", "same"),
        ("Path", "old"),
        ("OTHER", "stays"),
        ("=C:", r"C:\"),
    ];
    let configured = [
        ("DOTNET_ROOT", r"C:\dotnet"),
        ("DOTNET_SAME", "same"),
        ("PATH", "p"),
    ];
    let text = |(name, value): (&str, &str)| (name.to_owned(), value.to_owned());
    let configured: HashMap<_, _> = configured
        .map(|pair| (pair.0.to_owned(), text(pair)))
        .into();
    let changes = environment::changes(current.map(text).into(), configured);
    let changed = |name: &str, value: Option<&str>| (name.to_owned(), value.map(String::from));
    assert_eq!(
        changes,
        [
            changed("DOTNET_ROOT", Some(r"C:\dotnet")),
            changed("Nara_Data", None),
            changed("Path", Some("p")),
        ]
    );
}

// ---- What can go wrong --------------------------------------------------------------------------

#[test]
fn missing_programs_are_named() {
    let test = Test::new();
    let gone = test.folder.at("gone.exe");
    let missing = Err(LaunchError::Missing(gone.clone()));
    assert_eq!(test.launch(LaunchKind::ShellItem, &gone), missing);
    // The shortcut is still there, but what it starts is not.
    let link = test.link("gone", &gone);
    assert_eq!(test.launch(LaunchKind::ShellItem, &link), missing);
    assert_eq!(
        test.launch(LaunchKind::ShellItem, " \"\" "),
        Err(LaunchError::NoProgram)
    );
}

#[test]
fn files_that_are_not_programs_fail_with_a_sentence() {
    let test = Test::new();
    let fake = test.folder.write("fake.exe", b"this is not a program");
    let error = test.launch(LaunchKind::ShellItem, &fake).unwrap_err();
    let text = error.text(Language::English).unwrap();
    let is_known = ["is damaged", "was made for a different kind of PC"]
        .iter()
        .any(|end| text.starts_with(&format!("fake.exe {end}")));
    assert!(is_known, "{text}");
}

#[test]
fn an_app_that_left_the_apps_folder_is_reported() {
    let test = Test::new();
    let packaged = "Nara.NoSuchApp_8wekyb3d8bbwe!App";
    for (kind, target) in [
        (LaunchKind::AppsFolder, "Nara.Tests.NoSuchApp.42"),
        (LaunchKind::AppsFolder, packaged),
        // Typed as an address.
        (LaunchKind::Uri, &format!("{APPS_FOLDER}{packaged}")),
    ] {
        assert_eq!(test.launch(kind, target), Err(LaunchError::NotRegistered));
    }
}

#[test]
fn rejects_text_that_is_no_uri() {
    let test = Test::new();
    for text in [
        "not a uri",
        r"C:\Windows",
        "steam:",
        "1abc://x",
        "steam://run\r\nid",
    ] {
        let result = test.launch(LaunchKind::Uri, text);
        assert_eq!(result, Err(LaunchError::NotAnAddress(text.into())));
    }
}

#[test]
fn a_protocol_without_a_program_is_explained_instead_of_opening_the_store() {
    let result = Test::new().launch(LaunchKind::Uri, "nara-no-such-scheme://x");
    assert_eq!(
        result,
        Err(LaunchError::NoHandler("nara-no-such-scheme".into()))
    );
    assert!(has_handler("https"));
}

// ---- What is known about an app -----------------------------------------------------------------

#[test]
fn knows_what_can_be_elevated() {
    let test = Test::new();
    let can = |kind, launched: &str, target| {
        test.launcher
            .can_run_as_admin(&entry(LaunchSpec::new(kind, launched), target))
    };
    let (file, app) = (LaunchKind::ShellItem, LaunchKind::AppsFolder);
    let exe = Some(r"C:\a\b.exe");
    assert!(can(file, r"C:\a\b.exe", None));
    assert!(can(file, r"C:\a\b.CMD", None));
    assert!(can(file, r"C:\a\b.lnk", exe));
    assert!(can(app, "Some.Desktop.App", exe));
    assert!(can(
        app,
        r"{6D809377-6AF0-444B-8957-A3773F02200E}\7-Zip\7zFM.exe",
        None
    ));
    assert!(!can(app, "Some.Desktop.App", None));
    assert!(!can(LaunchKind::Uri, "steam://run/1", exe));
    assert!(!can(file, r"C:\a\b.url", None));
    assert!(!can(file, r"C:\a\b.pdf", None));
    assert!(can(file, &test.link("exe", &cmd()), None));
    assert!(!can(
        file,
        &test.link("text", &test.folder.file("a.txt")),
        None
    ));
}

#[test]
fn reads_the_trust_level_of_a_package() {
    let classic = r#"uap10:RuntimeBehavior="packagedClassicApp" uap10:TrustLevel"#;
    let trusted = r#"EntryPoint="Windows.FullTrustApplication""#;
    for (application, expected) in [
        (format!(r#"Id="App" {trusted}"#), true),
        (format!(r#"Id="App" {classic}="mediumIL""#), true),
        (format!(r#"Id="App" {classic}="appContainer""#), false),
        (r#"Id="App" EntryPoint="Contoso.App""#.into(), false),
        (format!(r#"Id="Other" {trusted}"#), false),
    ] {
        let manifest = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10" xmlns:uap10="http://schemas.microsoft.com/appx/manifest/uap/windows10/10">
              <Applications><Application Id="First" EntryPoint="x" /><Application {application} /></Applications>
            </Package>"#
        );
        assert_eq!(
            packages::reads_as_full_trust(&manifest, "App"),
            expected,
            "{application}"
        );
    }
    assert!(!packages::reads_as_full_trust("<Package>", "App"));
}

#[test]
fn tells_packaged_ids_from_others() {
    for (id, expected) in [
        ("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", true),
        (
            "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
            true,
        ),
        ("308046B0AF4A39CB;PrivateBrowsingAUMID", false),
        ("Brave._crx_abcdefghijklmnopabcdefghi", false),
        (
            r"{6D809377-6AF0-444B-8957-A3773F02200E}\7-Zip\7zFM.exe",
            false,
        ),
        ("Microsoft.WindowsCalculator_8wekyb3d8bbwe", false),
        ("", false),
    ] {
        assert_eq!(is_packaged(id), expected, "{id}");
    }
    let settings = packages::find_folder("windows.immersivecontrolpanel_cw5n1h2txyewy");
    assert!(settings.is_some_and(|folder| folder.contains("ImmersiveControlPanel")));
    assert_eq!(packages::find_folder("Nara.NoSuchApp_8wekyb3d8bbwe"), None);
}

#[test]
fn location_prefers_the_program_then_the_shortcut_then_the_folder() {
    let test = Test::new();
    let (exe, link) = (test.folder.file("app.exe"), test.folder.file("app.lnk"));
    let folder = test.folder.folder("install");
    let key = String::from(r"HKLM\Software\X");
    let mut app = entry(item(&link), Some(&exe));
    app.install_location = Some(folder.clone());
    app.origin_paths = vec![key.clone(), link.clone()];
    assert_eq!(find_location(&app), Some(exe));
    app.target_path = Some(test.folder.at("gone.exe"));
    assert_eq!(find_location(&app), Some(link));
    let mut game = entry(
        LaunchSpec::new(LaunchKind::Uri, "steam://rungameid/1"),
        None,
    );
    game.install_location = Some(folder.clone());
    assert_eq!(find_location(&game), Some(folder));
    assert!(test.launcher.can_open_location(&game));
    game.install_location = None;
    game.origin_paths = vec![key];
    assert!(!test.launcher.can_open_location(&game));
}

// ---- Shortcuts ----------------------------------------------------------------------------------

#[test]
fn creates_a_shortcut_to_a_program_without_ever_overwriting() {
    let test = Test::new();
    let app = entry(item(&cmd()), Some(&cmd()));
    let spec = LaunchSpec {
        arguments: Some("/c exit".into()),
        working_directory: Some(test.folder.path().into()),
        ..item(&cmd())
    };
    let first = test.create(&app, "My: app?", &spec).unwrap();
    let second = test.create(&app, "My: app?", &spec).unwrap();
    assert_eq!(first, test.folder.at(r"desktop\My app.lnk"));
    assert_eq!(second, test.folder.at(r"desktop\My app (2).lnk"));
    let link = link_at(&first);
    assert!(same_ignoring_case(&link.target.unwrap(), &cmd()));
    assert_eq!(link.arguments.as_deref(), Some("/c exit"));
    assert_eq!(link.working_directory.as_deref(), Some(test.folder.path()));
}

#[test]
fn a_shortcut_made_from_a_shortcut_is_a_copy_or_carries_the_new_arguments() {
    let test = Test::new();
    let cmd = cmd();
    let original = LinkWriter {
        target: LinkTarget::Path(&cmd),
        arguments: Some("/c exit 3"),
        working_directory: Some(test.folder.path()),
        description: Some("hello"),
        icon: Some((&cmd, 0)),
    };
    let original = test.folder.link_as("original", &original);
    let mut app = entry(item(&original), Some(&cmd));
    let copy = test.create(&app, "Copy", &app.launch).unwrap();
    assert_eq!(fs::read(&original).unwrap(), fs::read(copy).unwrap());

    app.launch.arguments = Some("/k".into());
    let link = link_at(&test.create(&app, "Changed", &app.launch).unwrap());
    assert_eq!(link.arguments.as_deref(), Some("/k"));
    assert!(same_ignoring_case(&link.target.unwrap(), &cmd));
    assert_eq!(link.working_directory.as_deref(), Some(test.folder.path()));
}

#[test]
fn a_shortcut_to_an_address_is_a_url_file() {
    let test = Test::new();
    let icon = test.folder.file("أيقونة.ico");
    let mut app = entry(
        LaunchSpec::new(LaunchKind::Uri, "steam://rungameid/381210"),
        None,
    );
    app.icon_path = Some(icon.clone());
    let file = test.create(&app, "Dead by Daylight", &app.launch).unwrap();
    assert_eq!(file, test.folder.at(r"desktop\Dead by Daylight.url"));
    let read = crate::discovery::UrlFile::read(&file).unwrap();
    assert_eq!(read.url, "steam://rungameid/381210");
    assert_eq!(read.icon_path, Some(icon));
}

#[test]
fn creates_a_shortcut_to_a_store_app() {
    let id = "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
    let test = Test::new();
    let app = entry(LaunchSpec::new(LaunchKind::AppsFolder, id), None);
    let link = link_at(&test.create(&app, "Settings", &app.launch).unwrap());
    assert_eq!(link.aumid.as_deref(), Some(id), "{link:?}");
}

#[test]
fn a_shortcut_to_something_gone_fails_and_creates_nothing() {
    let test = Test::new();
    let gone = item(&test.folder.at("gone.exe"));
    let result = test.create(&entry(gone.clone(), None), "Gone", &gone);
    assert_eq!(result, Err(LaunchError::Missing(gone.target)));
    assert_eq!(fs::read_dir(test.folder.at("desktop")).unwrap().count(), 0);
}

#[test]
fn names_become_valid_file_names() {
    for (name, expected) in [
        ("Plain", "Plain"),
        ("A/B\\C:D*E?F\"G<H>I|J", "A B C D E F G H I J"),
        ("  dots... ", "dots"),
        ("nul", "_nul"),
        ("COM1.app", "_COM1.app"),
        ("COM0", "COM0"),
        ("Company", "Company"),
        ("???", "Shortcut"),
        ("فوتوشوب", "فوتوشوب"),
        // Three bytes in two letters.
        ("aé", "aé"),
    ] {
        assert_eq!(safe_name(name), expected);
    }
    // Long ones are cut, but no sign in half.
    let long = "a".repeat(119);
    assert_eq!(safe_name(&format!("{long}🎮🎮")), long);
}
