//! The cases of the C# RuleTests, under the same names.

#![allow(clippy::unwrap_used)]

mod find;

use nara_core::discovery::*;
use nara_core::model::*;
use std::cell::RefCell;

const D: ClassifierInput = ClassifierInput {
    name: "",
    target: None,
    arguments: None,
    aumid: None,
    target_is_folder: false,
};

fn kind(name: &str, target: Option<&str>, arguments: Option<&str>) -> EntryKind {
    classify(ClassifierInput {
        name,
        target,
        arguments,
        ..D
    })
    .kind
}

fn packaged_kind(name: &str, aumid: &str) -> EntryKind {
    classify(ClassifierInput {
        name,
        aumid: Some(aumid),
        ..D
    })
    .kind
}

// ---- What an entry is ------------------------------------------------------------------------------

#[test]
fn classifies() {
    let cases = [
        // Uninstallers
        (
            "Uninstall Contoso",
            Some(r"C:\Program Files\Contoso\unins000.exe"),
            None,
            EntryKind::Uninstaller,
        ),
        (
            "Uninstall",
            Some(r"C:\Program Files\Thing\uninst.exe"),
            None,
            EntryKind::Uninstaller,
        ),
        (
            "Remove Thing",
            Some(r"C:\Program Files\Thing\unins001.exe"),
            None,
            EntryKind::Uninstaller,
        ),
        (
            "Uninstall Node.js",
            Some(r"C:\Windows\System32\msiexec.exe"),
            Some("/x {8E3EF5A2-585E-453B-B16C-B46E05A62DAC}"),
            EntryKind::Uninstaller,
        ),
        (
            "Discord entfernen",
            Some(r"C:\Users\me\AppData\Local\Discord\Update.exe"),
            Some("--uninstall"),
            EntryKind::Uninstaller,
        ),
        // Products with "uninstall" or "install" in the name
        (
            "Revo Uninstaller",
            Some(r"C:\Program Files\VS Revo Group\Revo Uninstaller\RevoUnin.exe"),
            None,
            EntryKind::App,
        ),
        (
            "Uninstall Tool",
            Some(r"C:\Program Files\Uninstall Tool\UninstallTool.exe"),
            None,
            EntryKind::App,
        ),
        (
            "Bulk Crap Uninstaller",
            Some(r"C:\Program Files\BCUninstaller\BCUninstaller.exe"),
            None,
            EntryKind::App,
        ),
        (
            "Inno Setup Compiler",
            Some(r"C:\Program Files\Inno Setup 6\Compil32.exe"),
            None,
            EntryKind::App,
        ),
        (
            "InstallForge",
            Some(r"C:\Program Files\InstallForge\InstallForge.exe"),
            None,
            EntryKind::App,
        ),
        ("Python install manager", None, None, EntryKind::App),
        // Documents and links
        (
            "7-Zip Help",
            Some(r"C:\Program Files\7-Zip\7-zip.chm"),
            None,
            EntryKind::Document,
        ),
        (
            "ReadMe",
            Some(r"C:\Program Files\Thing\readme.pdf"),
            None,
            EntryKind::Document,
        ),
        (
            "Lua documentation",
            Some(r"C:\Windows\System32\notepad.exe"),
            Some(r"C:\Program Files\Cheat Engine\celua.txt"),
            EntryKind::Document,
        ),
        (
            "Homepage",
            Some("https://example.com/"),
            None,
            EntryKind::WebLink,
        ),
        (
            "Website",
            Some(r"C:\Program Files\Thing\thing.url"),
            None,
            EntryKind::WebLink,
        ),
        (
            "Online help",
            Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            Some("https://example.com"),
            EntryKind::WebLink,
        ),
        // Helpers
        (
            "Check For Updates",
            Some(r"C:\Program Files\Java\bin\javacpl.exe"),
            Some("-tab update"),
            EntryKind::Helper,
        ),
        (
            "About Java",
            Some(r"C:\Program Files\Java\bin\javacpl.exe"),
            Some("-tab about"),
            EntryKind::Helper,
        ),
        (
            "Telemetry Log for Office",
            Some(r"C:\Program Files\Microsoft Office\root\Office16\msoev.exe"),
            None,
            EntryKind::Helper,
        ),
        (
            "Reset settings",
            Some(r"C:\Program Files\Cheat Engine\ceregreset.exe"),
            None,
            EntryKind::Helper,
        ),
        (
            "Unload kernel module",
            Some(r"C:\Program Files\Cheat Engine\Kernelmoduleunloader.exe"),
            None,
            EntryKind::Helper,
        ),
        (
            "Install Additional Tools for Node.js",
            Some(r"C:\Windows\System32\cmd.exe"),
            Some(r#"/d /c "C:\Program Files\nodejs\install_tools.bat""#),
            EntryKind::Helper,
        ),
        (
            "Crash Reporter",
            Some(r"C:\Program Files\Thing\crash.exe"),
            None,
            EntryKind::Helper,
        ),
        (
            "Thing Repair Tool",
            Some(r"C:\Program Files\Thing\repair.exe"),
            None,
            EntryKind::Helper,
        ),
        // Windows' own tools
        (
            "Services",
            Some(r"C:\Windows\System32\services.msc"),
            None,
            EntryKind::SystemTool,
        ),
        (
            "Registry Editor",
            Some(r"C:\Windows\regedit.exe"),
            None,
            EntryKind::SystemTool,
        ),
        (
            "Character Map",
            Some(r"C:\Windows\System32\charmap.exe"),
            None,
            EntryKind::SystemTool,
        ),
        (
            "Control Panel",
            Some("::{26EE0668-A00A-44D7-9371-BEB064C98683}"),
            None,
            EntryKind::SystemTool,
        ),
        (
            "Run",
            Some("::{2559A1F3-21D7-11D4-BDAF-00C04F60B9F0}"),
            None,
            EntryKind::SystemTool,
        ),
        (
            "Windows PowerShell (x86)",
            Some(r"C:\Windows\SysWOW64\WindowsPowerShell\v1.0\powershell.exe"),
            None,
            EntryKind::SystemTool,
        ),
        // Windows programs people use
        (
            "Notepad",
            Some(r"C:\Windows\System32\notepad.exe"),
            None,
            EntryKind::App,
        ),
        (
            "Paint",
            Some(r"C:\Windows\System32\mspaint.exe"),
            None,
            EntryKind::App,
        ),
        (
            "Command Prompt",
            Some(r"C:\Windows\System32\cmd.exe"),
            None,
            EntryKind::App,
        ),
        (
            "Windows PowerShell",
            Some(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"),
            None,
            EntryKind::App,
        ),
        (
            "Task Manager",
            Some(r"C:\Windows\System32\taskmgr.exe"),
            Some("/7"),
            EntryKind::App,
        ),
        (
            "Node.js command prompt",
            Some(r"C:\Windows\System32\cmd.exe"),
            Some(r#"/k "C:\Program Files\nodejs\nodevars.bat""#),
            EntryKind::App,
        ),
        // Games
        (
            "Dead Space",
            Some("steam://rungameid/1693980"),
            None,
            EntryKind::Game,
        ),
        (
            "Call of Duty",
            Some("battlenet://game/auks"),
            None,
            EntryKind::Game,
        ),
        (
            "Overwatch",
            Some(r"G:\Battle.net\Overwatch\Overwatch Launcher.exe"),
            Some("--productcode=pro"),
            EntryKind::Game,
        ),
        (
            "VALORANT",
            Some(r"C:\Riot Games\Riot Client\RiotClientServices.exe"),
            Some("--launch-product=valorant --launch-patchline=live"),
            EntryKind::Game,
        ),
        (
            "Riot Client",
            Some(r"C:\Riot Games\Riot Client\RiotClientServices.exe"),
            None,
            EntryKind::App,
        ),
        (
            "Epic Games Launcher",
            Some(
                r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win32\EpicGamesLauncher.exe",
            ),
            None,
            EntryKind::App,
        ),
        // Ordinary apps with suspicious words
        (
            "DaVinci Control Panels",
            Some(
                r"C:\Program Files (x86)\Blackmagic Design\DaVinci Control Panels\Setup Utility\DaVinci Control Panels Setup.exe",
            ),
            None,
            EntryKind::App,
        ),
        (
            "Help & Manual",
            Some(r"C:\Program Files\EC Software\helpman.exe"),
            None,
            EntryKind::App,
        ),
        (
            "My Script",
            Some(r"C:\Users\me\Desktop\My Script.bat"),
            None,
            EntryKind::App,
        ),
    ];
    for (name, target, arguments, expected) in cases {
        assert_eq!(kind(name, target, arguments), expected, "{name}");
    }
}

#[test]
fn classifies_packages() {
    let cases = [
        (
            "Settings",
            "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
            EntryKind::App,
        ),
        (
            "Calculator",
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
            EntryKind::App,
        ),
        (
            "Windows Security",
            "Microsoft.SecHealthUI_8wekyb3d8bbwe!SecHealthUI",
            EntryKind::SystemTool,
        ),
        (
            "Get Help",
            "Microsoft.GetHelp_8wekyb3d8bbwe!App",
            EntryKind::App,
        ),
    ];
    for (name, aumid, expected) in cases {
        assert_eq!(packaged_kind(name, aumid), expected, "{name}");
    }
}

#[test]
fn file_explorer_is_an_app_although_it_is_a_shell_object() {
    let explorer = ClassifierInput {
        name: "File Explorer",
        target: Some("::{52205FD8-5DFB-447D-801A-D0B52F2E83E1}"),
        aumid: Some("Microsoft.Windows.Explorer"),
        ..D
    };
    assert_eq!(classify(explorer).kind, EntryKind::App);
}

#[test]
fn uninstallers_are_known_in_other_languages() {
    let names = [
        // What Inno Setup calls the shortcut in its own translations, for a program whose name gives nothing away
        "إزالة تثبيت Foto",
        "Деинсталиране на Foto",
        "Desinstal·la Foto",
        "Odinstalovat aplikaci Foto",
        "Afinstaller (fjern) Foto",
        "Désinstaller Foto",
        "Disinstalla Foto",
        "Foto をアンインストールする",
        "Dezinstalacja aplikacji Foto",
        "Деинсталлировать Foto",
        "Odinštalovať aplikáciu Foto",
        "Desinstalar Foto",
        "Avinstallera Foto",
        "ถอนการติดตั้ง Foto",
        "Foto uygulamasını kaldır",
        "Видалити Foto",
        // Others
        "Uninstall-Foto",
        "Foto deinstallieren",
        "Odinstaluj Foto",
        "卸载Foto",
        "Foto 卸载",
        "解除安裝 Foto",
        "Foto アンインストール",
        "프로그램 제거",
        "Gỡ cài đặt Foto",
        "حذف نصب Foto",
    ];
    for name in names {
        assert_eq!(
            kind(name, Some(r"C:\Program Files\Foto\fmclean.exe"), None),
            EntryKind::Uninstaller,
            "{name}"
        );
    }
}

#[test]
fn a_word_for_remove_needs_a_program_that_agrees() {
    let cases = [
        (
            "Foto entfernen",
            Some(r"C:\Program Files\Foto\setup.exe"),
            EntryKind::Uninstaller,
        ),
        (
            "Verwijder Foto",
            Some(r"C:\Program Files\Foto\remove.exe"),
            EntryKind::Uninstaller,
        ),
        ("Foto 제거", None, EntryKind::Uninstaller),
        (
            "Hintergrund entfernen",
            Some(r"C:\Program Files\Freisteller\freisteller.exe"),
            EntryKind::App,
        ),
        (
            "배경 제거",
            Some(r"C:\Program Files\Cutout\cutout.exe"),
            EntryKind::App,
        ),
        (
            "Remove Background",
            Some("Studio.RemoveBackground_abc!App"),
            EntryKind::App,
        ),
    ];
    for (name, target, expected) in cases {
        let kind = match target.filter(|t| t.contains('!')) {
            Some(aumid) => packaged_kind(name, aumid),
            None => kind(name, target, None),
        };
        assert_eq!(kind, expected, "{name}");
    }
}

#[test]
fn uninstallers_are_known_by_file_and_arguments() {
    let cases = [
        (
            r"C:\Program Files\Foto\Desinstalar.exe",
            None,
            EntryKind::Uninstaller,
        ),
        (
            r"C:\Program Files\Foto\Deinstallation.exe",
            None,
            EntryKind::Uninstaller,
        ),
        (
            r"C:\Program Files\Foto\卸载Foto.exe",
            None,
            EntryKind::Uninstaller,
        ),
        (
            r"C:\Program Files\Foto\FotoUninst.exe",
            None,
            EntryKind::Uninstaller,
        ),
        (
            r"C:\Program Files\Foto\Foto.exe",
            Some("/uninst"),
            EntryKind::Uninstaller,
        ),
        (
            r"C:\Program Files\Foto\Foto.exe",
            Some("-removeonly"),
            EntryKind::Uninstaller,
        ),
        (
            r"C:\Program Files (x86)\InstallShield Installation Information\{1}\setup.exe",
            None,
            EntryKind::Helper,
        ),
        (
            r"C:\ProgramData\Package Cache\{1}\FotoBundle.exe",
            Some("/modify"),
            EntryKind::Helper,
        ),
        (r"C:\Program Files\Foto\Foto.exe", None, EntryKind::App),
    ];
    for (target, arguments, expected) in cases {
        assert_eq!(kind("名前", Some(target), arguments), expected, "{target}");
    }
}

#[test]
fn products_that_uninstall_other_programs_are_apps() {
    let cases = [
        (
            "IObit Uninstaller",
            r"C:\Program Files (x86)\IObit\IObit Uninstaller\IObitUninstaler.exe",
        ),
        ("Geek Uninstaller", r"D:\Tools\geek.exe"),
        (
            "Ashampoo UnInstaller",
            r"C:\Program Files\Ashampoo\UI12.exe",
        ),
        (
            "HiBit Uninstaller",
            r"C:\Program Files (x86)\HiBit Uninstaller\HiBitUninstaller.exe",
        ),
        ("Revo деинсталлятор", r"C:\Program Files\Revo\RevoUnin.exe"),
        ("卸载大师", r"C:\Program Files\XieZai\master.exe"),
        ("Eliminator", r"C:\Program Files\Eliminator\eliminator.exe"),
        ("Remover Pro", r"C:\Program Files\Remover Pro\remover.exe"),
        (
            "Total Uninstall",
            r"C:\Program Files\Total Uninstall\Tu.exe",
        ),
    ];
    for (name, target) in cases {
        assert_eq!(kind(name, Some(target), None), EntryKind::App, "{name}");
    }
}

#[test]
fn update_checks_are_helpers_in_other_languages() {
    let names = [
        "Nach Updates suchen",
        "Rechercher les mises à jour",
        "Buscar actualizaciones",
        "Проверить обновления",
        "检查更新",
    ];
    for name in names {
        assert_eq!(
            kind(name, Some(r"C:\Program Files\Foto\foto.exe"), None),
            EntryKind::Helper,
            "{name}"
        );
    }
}

#[test]
fn folder_is_not_an_app() {
    let folder = ClassifierInput {
        name: "Samples",
        target: Some(r"C:\Program Files\Thing\Samples"),
        target_is_folder: true,
        ..D
    };
    assert_eq!(classify(folder).kind, EntryKind::Document);
}

#[test]
fn every_helper_says_why() {
    let cases = [
        ("Uninstall X", r"C:\X\unins000.exe"),
        ("Site", "https://x"),
        ("Manual", r"C:\X\x.pdf"),
        ("Check for updates", r"C:\X\x.exe"),
    ];
    for (name, target) in cases {
        let found = classify(ClassifierInput {
            name,
            target: Some(target),
            ..D
        });
        assert!(found.reason.is_some_and(|r| !r.is_empty()), "{name}");
    }
}

// ---- Names -----------------------------------------------------------------------------------------

#[test]
fn strips_what_the_shell_added() {
    let cases = [
        ("steam - Shortcut", "steam"),
        ("Spotify - اختصار", "Spotify"),
        ("Foto — ярлык", "Foto"),
        ("Foto — skrót (2)", "Foto"),
        ("Foto – zástupce", "Foto"),
        ("Foto - 바로 가기", "Foto"),
        ("Foto - 捷徑", "Foto"),
        ("Foto - קיצור דרך", "Foto"),
        ("Shortcut to Thing", "Thing"),
        ("Some Tool V1.3.exe", "Some Tool V1.3"),
        ("Node.js", "Node.js"),
        ("  Two   spaces ", "Two spaces"),
    ];
    for (raw, expected) in cases {
        assert_eq!(strip_decorations(raw), expected);
    }
}

#[test]
fn registry_names_lose_versions() {
    let cases = [
        ("7-Zip 25.01 (x64)", "7-Zip"),
        ("WinRAR 7.13 (64-bit)", "WinRAR"),
        ("Mozilla Firefox (x64 ar)", "Mozilla Firefox"),
        ("SoundSwitch 7.3.3.0", "SoundSwitch"),
        ("Some Remote version 1.2.0", "Some Remote"),
        (
            "Microsoft Visual Studio Code (User)",
            "Microsoft Visual Studio Code",
        ),
        ("Foto, версия 1.2", "Foto"),
        ("Foto versión 1.2.3", "Foto"),
        ("Foto (wersja 1.2)", "Foto"),
        ("Foto, verzió: 1.2", "Foto"),
        ("Foto バージョン 1.2", "Foto"),
        ("Foto الإصدار 1.2", "Foto"),
        ("Foto 1.2.3 sürümü", "Foto"),
        ("Foto 1.2 (64 位)", "Foto"),
        ("Dead Space 2", "Dead Space 2"),
        ("Windows 7 Games", "Windows 7 Games"),
        ("3DMark", "3DMark"),
        ("Half-Life 2", "Half-Life 2"),
    ];
    for (raw, expected) in cases {
        assert_eq!(clean_all_versions(raw), expected);
    }
}

#[test]
fn vendor_names_keep_the_short_version() {
    let cases = [
        ("Blender 5.1", "Blender 5.1"),
        ("KiCad 10.0", "KiCad 10.0"),
        ("PotPlayer 64 bit", "PotPlayer"),
        ("Movie Box 8.7.0", "Movie Box"),
    ];
    for (raw, expected) in cases {
        assert_eq!(clean(raw), expected);
    }
}

#[test]
fn key_separates_version_and_architecture() {
    let key = NameKey::of("7-Zip 25.01 (x64)");
    assert_eq!(
        (key.base.as_str(), key.version.as_deref(), key.architecture),
        ("7zip", Some("25.01"), Some("x64"))
    );
    let key = NameKey::of("Blender 5.1");
    assert_eq!(
        (key.base.as_str(), key.version.as_deref(), key.architecture),
        ("blender", Some("5.1"), None)
    );
    assert_eq!(
        NameKey::of("NVIDIA® App™").base,
        NameKey::of("NVIDIA App").base
    );
    assert_ne!(NameKey::of("Notepad++").base, NameKey::of("Notepad").base);
    assert_ne!(NameKey::of("الآلة الحاسبة").base, "");
}

#[test]
fn knows_when_versions_differ() {
    assert!(versions_conflict(Some("5.0"), Some("5.1")));
    assert!(!versions_conflict(Some("10.0"), Some("10.0.1")));
    assert!(!versions_conflict(Some("5"), None));
}

#[test]
fn recognises_initials() {
    assert!(is_acronym("RTSS", "RivaTuner Statistics Server"));
    assert!(is_acronym("fdm", "Free Download Manager"));
    assert!(!is_acronym("abc", "Free Download Manager"));
}

// ---- Paths -----------------------------------------------------------------------------------------

#[test]
fn finds_the_install_folder() {
    let cases = [
        (
            r"C:\Program Files\Mozilla Firefox\firefox.exe",
            Some(r"c:\program files\mozilla firefox"),
        ),
        (r"C:\PCSX2\pcsx2-qt.exe", Some(r"c:\pcsx2")),
        (
            r"G:\SteamLibrary\steamapps\common\ELDEN RING\Game\eldenring.exe",
            Some(r"g:\steamlibrary\steamapps\common\elden ring"),
        ),
        (
            r"C:\Users\me\AppData\Local\Programs\Contoso\Contoso.exe",
            Some(r"c:\users\me\appdata\local\programs\contoso"),
        ),
        (
            r"C:\Users\me\AppData\Local\Discord\app-1.0\Discord.exe",
            Some(r"c:\users\me\appdata\local\discord"),
        ),
        (
            r"C:\Users\me\AppData\Roaming\Spotify\Spotify.exe",
            Some(r"c:\users\me\appdata\roaming\spotify"),
        ),
        (r"C:\Users\me\Desktop\tool.exe", None),
        (r"C:\tool.exe", None),
    ];
    for (file, expected) in cases {
        assert_eq!(install_root(file).as_deref(), expected);
    }
}

#[test]
fn finds_the_product_folder() {
    let cases = [
        (
            r"C:\Program Files\Blackmagic Design\DaVinci Resolve\Resolve.exe",
            r"c:\program files\blackmagic design\davinci resolve",
        ),
        (
            r"C:\Program Files\obs-studio\bin\64bit\obs64.exe",
            r"c:\program files\obs-studio",
        ),
        (
            r"C:\Program Files\KiCad\10.0\bin\kicad.exe",
            r"c:\program files\kicad",
        ),
    ];
    for (file, expected) in cases {
        assert_eq!(product_folder(file).as_deref(), Some(expected));
    }
}

#[test]
fn normalises_paths() {
    assert_eq!(
        normalize("\"C:/Riot Games//Client/./sub/../x.exe\""),
        r"c:\riot games\client\x.exe"
    );
    assert_eq!(normalize(r"\\Server\share\\a\"), r"\\server\share\a");
    assert_eq!(normalize(r"C:\"), r"c:\");
}

#[test]
fn knows_what_is_inside_what() {
    assert!(is_under(r"C:\App\x.exe", r"c:\app\"));
    assert!(!is_under(r"C:\Application\x.exe", r"C:\App"));
    assert!(is_under(r"D:\x.exe", r"D:\"));
    assert!(is_windows_path(r"C:\WINDOWS\system32\cmd.exe"));
    assert!(!is_windows_path(r"C:\WindowsApps\x.exe"));
}

#[test]
fn spots_paths_that_change_with_updates() {
    let cases = [
        (r"C:\X\app-1.0.9001\x.exe", true),
        (r"C:\X\6a0c9611291d45bb9226980209917c3d\x.exe", true),
        (r"C:\X\bin\x.exe", false),
    ];
    for (path, versioned) in cases {
        assert_eq!(is_versioned(path), versioned, "{path}");
    }
}

#[test]
fn knows_paths_on_servers() {
    for path in [r"\\server\share", "//server/share", r"\??\UNC\server\share"] {
        assert!(is_on_server(path), "{path}");
    }
    assert!(!is_on_server(r"C:\share") && !is_on_server(r"\") && !is_on_server(""));
}

// ---- Keys ------------------------------------------------------------------------------------------

#[test]
fn shortcut_yields_file_and_link_keys() {
    let keys = identity_keys(&find::start_menu("X", r"C:\X\X.exe"));
    assert_eq!(keys, [r"exe:c:\x\x.exe|", r"lnk:c:\start\x.lnk"]);
}

#[test]
fn steam_game_has_the_same_key_however_it_is_started() {
    let by_program = find::with_arguments(
        find::desktop("a", r"C:\Steam\steam.exe"),
        "-silent -applaunch 381210",
    );
    let ways = [
        find::desktop("a", "steam://rungameid/381210"),
        find::desktop("a", "steam://run/381210"),
        by_program,
    ];
    for way in ways {
        assert!(
            identity_keys(&way).iter().any(|k| k == "steam:381210"),
            "{way:?}"
        );
    }
}

#[test]
fn keeps_only_arguments_that_matter() {
    let cases = [
        (Some("--source-shortcut-location=start-menu"), ""),
        (
            Some("--profile-directory=Default --app-id=abc"),
            "--app-id=abc",
        ),
        (
            Some("--profile-directory=\"Profile 2\""),
            "--profile-directory=profile 2",
        ),
        (Some("/prefetch:1"), ""),
        (Some("  /k  \"C:\\A B\\x.bat\" "), r"/k c:\a b\x.bat"),
        (None, ""),
    ];
    for (arguments, expected) in cases {
        assert_eq!(meaningful_arguments(arguments, None), expected);
    }
}

#[test]
fn every_kind_of_finding_has_a_key() {
    let has =
        |candidate: AppCandidate, key: &str| identity_keys(&candidate).iter().any(|k| k == key);
    assert!(has(find::manual("m", r"C:\m.exe", "7"), "manual:7"));
    assert!(has(find::packaged("p", "A_b!C"), "aumid:a_b!c"));
    assert!(has(
        find::desktop("Call of Duty", "battlenet://game/auks"),
        "uri:battlenet://game/auks"
    ));
    let odd = AppCandidate {
        launch: Some(LaunchSpec::new(
            LaunchKind::AppsFolder,
            "Microsoft.AutoGenerated.{1}",
        )),
        ..AppCandidate::new(Source::AppsFolder, "odd")
    };
    assert!(!identity_keys(&odd).is_empty());
}

// ---- Programs in a folder --------------------------------------------------------------------------

fn exe(path: &str) -> ExeFacts {
    ExeFacts {
        path: path.into(),
        is_gui: true,
        has_icon: true,
        company_name: Some("Vendor".into()),
        size: 1000,
        ..ExeFacts::default()
    }
}

fn exe_of(path: &str, product: &str) -> ExeFacts {
    ExeFacts {
        product_name: Some(product.into()),
        ..exe(path)
    }
}

fn best_of(
    folder: &str,
    threshold: f64,
    needs_name_match: bool,
    programs: &[ExeFacts],
) -> Option<ExeFacts> {
    let files = programs.iter().map(|p| ProgramFile {
        path: p.path.clone(),
        size: p.size,
        folders: vec![folder.into()],
    });
    let read = |path: &str| programs.iter().find(|p| p.path == path).cloned();
    pick_best(files, read, threshold, needs_name_match)
}

#[test]
fn picks_the_main_program_among_its_helpers() {
    let f = |name: &str| format!(r"C:\Program Files\NZXT CAM\{name}");
    let programs = [
        exe_of(&f("NZXT CAM.exe"), "NZXT CAM"),
        exe_of(&f("Uninstall NZXT CAM.exe"), "NZXT CAM"),
        exe_of(&f("cam_helper.exe"), "NZXT CAM"),
        exe_of(&f("service.exe"), "NZXT CAM service"),
        ExeFacts {
            is_gui: false,
            ..exe_of(&f("nzxt-cli.exe"), "NZXT CAM")
        },
        exe(&f("updater.exe")),
        exe(&f("crashpad_handler.exe")),
    ];
    let best = best_of("NZXT CAM", PROGRAM_FILES_THRESHOLD, false, &programs);
    assert_eq!(best.unwrap().path, f("NZXT CAM.exe"));
}

#[test]
fn finds_a_program_named_with_initials() {
    let rtss = exe_of(
        r"C:\Program Files (x86)\RivaTuner Statistics Server\RTSS.exe",
        "RivaTuner Statistics Server",
    );
    assert!(
        best_of(
            "RivaTuner Statistics Server",
            PROGRAM_FILES_THRESHOLD,
            false,
            &[rtss]
        )
        .is_some()
    );
}

#[test]
fn knows_files_that_are_never_the_app() {
    let files = [
        "unins000.exe",
        "setup.exe",
        "vc_redist.x64.exe",
        "AMDSoftwareCompatibilityTool.exe",
        "crashpad_handler.exe",
        "OneDriveStandaloneUpdater.exe",
        "7z.exe",
        "gitk.exe",
        "chromedriver.exe",
    ];
    for file in files {
        assert!(is_never_an_app(file), "{file}");
    }
}

#[test]
fn does_not_condemn_real_apps() {
    let files = [
        "Discord.exe",
        "7zFM.exe",
        "obs64.exe",
        "Streamlabs OBS.exe",
        "SoundSwitch.exe",
        "Postman.exe",
        "TeamViewer.exe",
        "GIMP-3.exe",
    ];
    for file in files {
        assert!(!is_never_an_app(file), "{file}");
    }
}

#[test]
fn stray_programs_in_app_data_are_ignored() {
    let stray = ExeFacts {
        company_name: None,
        ..exe_of(
            r"C:\Users\me\AppData\Local\QxzkWVbn\setup64.exe",
            "Something",
        )
    };
    assert_eq!(
        best_of("QxzkWVbn", APP_DATA_THRESHOLD, true, &[stray]),
        None
    );
    let named = exe(r"C:\Users\me\AppData\Local\QxzkWVbn\payload.exe");
    assert_eq!(
        best_of("QxzkWVbn", APP_DATA_THRESHOLD, true, &[named]),
        None
    );
}

#[test]
fn opens_no_more_files_than_needed() {
    let opened = RefCell::new(Vec::new());
    let files = [
        ("extra.exe", 9),
        ("Tool.exe", 5),
        ("other.exe", 7),
        ("unins000.exe", 7),
    ];
    let files = files.map(|(name, size)| ProgramFile {
        path: format!(r"C:\Program Files\Tool\{name}"),
        size,
        folders: vec!["Tool".into()],
    });
    let read = |path: &str| {
        opened.borrow_mut().push(path.to_owned());
        Some(ExeFacts {
            file_description: Some("Tool".into()),
            ..exe_of(path, "Tool")
        })
    };
    let best = pick_best(files, read, PROGRAM_FILES_THRESHOLD, false);
    assert_eq!(best.unwrap().path, r"C:\Program Files\Tool\Tool.exe");
    assert_eq!(*opened.borrow(), [r"C:\Program Files\Tool\Tool.exe"]);
}

#[test]
fn picking_agrees_with_scoring_every_file() {
    let stems = [
        "Tool", "ToolBox", "Tool64", "main", "other", "Big Tool", "tl",
    ];
    let texts = [None, Some("Tool"), Some("Tool Suite"), Some("Unrelated")];
    let folder = ["Tool".to_owned()];
    let mut random = find::Random::new(7);
    for _ in 0..200 {
        let mut programs = stems.map(|stem| ExeFacts {
            is_gui: random.below(4) > 0,
            has_icon: random.below(3) > 0,
            product_name: texts[random.below(4)].map(str::to_owned),
            file_description: texts[random.below(4)].map(str::to_owned),
            size: random.below(5) as u64,
            ..exe(&format!(r"C:\X\{stem}.exe"))
        });
        random.shuffle(&mut programs);
        let highest = programs
            .iter()
            .filter_map(|p| score(p, &folder))
            .max_by(f64::total_cmp);
        let best = best_of("Tool", PROGRAM_FILES_THRESHOLD, false, &programs);
        assert_eq!(
            best.and_then(|b| score(&b, &folder)),
            highest.filter(|&s| s >= PROGRAM_FILES_THRESHOLD)
        );
    }
}

#[test]
fn chooses_a_presentable_name() {
    let cases = [
        (
            "excel.exe",
            Some("Microsoft Office"),
            Some("Microsoft Excel"),
            "Microsoft Office",
            "Microsoft Excel",
        ),
        (
            "RTSS.exe",
            Some("RivaTuner Statistics Server"),
            None,
            "RivaTuner Statistics Server",
            "RivaTuner Statistics Server",
        ),
        (
            "app.exe",
            Some("Electron"),
            Some("Electron"),
            "My Tool",
            "My Tool",
        ),
        (
            "obs64.exe",
            Some("OBS Studio"),
            Some("OBS Studio"),
            "obs-studio",
            "OBS Studio",
        ),
    ];
    for (file, product, description, folder, expected) in cases {
        let facts = ExeFacts {
            product_name: product.map(str::to_owned),
            file_description: description.map(str::to_owned),
            ..exe(&format!(r"C:\X\{file}"))
        };
        assert_eq!(display_name(&facts, Some(folder)), expected);
    }
}

// ---- Publishers ------------------------------------------------------------------------------------

#[test]
fn cleans_publishers() {
    let cases = [
        ("Valve Corporation", Some("Valve Corporation")),
        ("CN=Someone, O=Org", None),
        ("ms-resource:PublisherDisplayName", None),
        (r"BraveSoftware\Brave-Browser", None),
        ("  ", None),
        ("\"Quoted\"", Some("Quoted")),
    ];
    for (raw, expected) in cases {
        assert_eq!(clean_publisher(Some(raw)).as_deref(), expected);
    }
}

#[test]
fn compares_by_company() {
    assert!(same_publisher(Some("Mozilla"), Some("Mozilla Corporation")));
    assert!(!same_publisher(Some("Mozilla"), Some("Google LLC")));
    assert!(!same_publisher(None, Some("Google LLC")));
}

// ---- Differences between two scans -----------------------------------------------------------------

fn entry(id: &str) -> AppEntry {
    AppEntry {
        keys: vec!["exe:a".into()],
        origin_paths: vec!["x".into()],
        ..AppEntry::new(id, "A", LaunchSpec::new(LaunchKind::ShellItem, r"C:\a.lnk"))
    }
}

#[test]
fn reports_added_removed_and_updated() {
    let before = [entry("1"), entry("2"), entry("3")];
    let after = [
        entry("2"),
        AppEntry {
            name: "renamed".into(),
            ..entry("3")
        },
        entry("4"),
    ];
    let difference = compare(&before, &after);
    assert_eq!(difference.added, [&after[2]]);
    assert_eq!(difference.removed, [&before[0]]);
    assert_eq!(difference.updated, [&after[1]]);
}

#[test]
fn bookkeeping_is_not_an_update_but_is_worth_saving() {
    let a = [entry("1")];
    let b = [AppEntry {
        keys: vec!["exe:a".into(), "lnk:b".into()],
        sources: Source::Desktop.into(),
        ..entry("1")
    }];
    assert!(compare(&a, &b).updated.is_empty());
    assert!(!identical(&a, &b));
    assert!(identical(&a, &[entry("1")]));
}

#[test]
fn new_version_or_launch_route_is_an_update() {
    let version = AppEntry {
        version: Some("2".into()),
        ..entry("1")
    };
    let route = AppEntry {
        launch: LaunchSpec::new(LaunchKind::ShellItem, r"C:\b.lnk"),
        ..entry("1")
    };
    assert_eq!(compare(&[entry("1")], &[version]).updated.len(), 1);
    assert_eq!(compare(&[entry("1")], &[route]).updated.len(), 1);
}

// ---- Games -----------------------------------------------------------------------------------------

const ACF: &str = r#"
"AppState"
{
    "appid"  "381210"
    "name"   "Dead by Daylight"
    "StateFlags"  "4"
    "installdir"  "Dead by Daylight"
    "UserConfig" { "language" "english" }
}
"#;

#[test]
fn reads_an_installed_steam_game() {
    let expected = GameManifest {
        id: "381210".into(),
        name: "Dead by Daylight".into(),
        install_folder: "Dead by Daylight".into(),
        launch_uri: "steam://rungameid/381210".into(),
        kind: EntryKind::Game,
        executable: None,
    };
    assert_eq!(steam_game(ACF), Some(expected));
}

#[test]
fn skips_what_cannot_be_played() {
    let cases = [
        ("\"StateFlags\"  \"4\"", "\"StateFlags\"  \"1026\""),
        ("Dead by Daylight", "Steamworks Common Redistributables"),
        ("Dead by Daylight", "Proton 9.0 (Beta)"),
        ("Dead by Daylight", "Proton Experimental"),
        ("Dead by Daylight", "SILENT HILL 2 Soundtrack"),
        (
            "Dead by Daylight",
            "Counter-Strike Global Offensive - Dedicated Server",
        ),
        ("Dead by Daylight", "Steam Linux Runtime 3.0 (sniper)"),
        ("\"name\"", "\"nom\""),
    ];
    for (replace, with) in cases {
        assert_eq!(steam_game(&ACF.replace(replace, with)), None, "{with}");
    }
}

#[test]
fn updating_game_is_still_installed() {
    assert!(steam_game(&ACF.replace("\"4\"", "\"1030\"")).is_some());
}

#[test]
fn software_on_steam_is_an_app_not_a_game() {
    assert_eq!(
        steam_game(&ACF.replace("381210", "431960")).unwrap().kind,
        EntryKind::App
    );
}

#[test]
fn damaged_manifest_is_skipped() {
    let deep = "\"AppState\" {".repeat(200_000); // must not end the program either
    for text in [
        "",
        "\"AppState\" {",
        "}}}\"",
        "\0\0\0\0",
        "\"",
        "\"\\",
        &deep,
    ] {
        assert_eq!(steam_game(text), None);
    }
}

#[test]
fn reads_library_folders_of_both_layouts() {
    let today = r#"
        "libraryfolders" { "0" { "path" "C:\\Program Files (x86)\\Steam" "apps" { "228980" "1" } } "1" { "path" "G:\\SteamLibrary" } }
    "#;
    assert_eq!(
        steam_libraries(today),
        [r"C:\Program Files (x86)\Steam", r"G:\SteamLibrary"]
    );
    let before = r#""LibraryFolders" { "TimeNextStatsReport" "123" "1" "D:\\Games\\Steam" }"#;
    assert_eq!(steam_libraries(before), [r"D:\Games\Steam"]);
}

const ITEM: &str = r#"
{ "AppName": "Eel", "DisplayName": "Kena", "InstallLocation": "D:/Epic/Kena", "LaunchExecutable": "Kena/Kena.exe", "CatalogNamespace": "ns", "CatalogItemId": "cat",
  "MainGameAppName": "Eel", "bIsIncompleteInstall": false, "AppCategories": ["public", "games", "applications"] }
"#;

#[test]
fn reads_an_installed_epic_game() {
    let expected = GameManifest {
        id: "Eel".into(),
        name: "Kena".into(),
        install_folder: r"D:\Epic\Kena".into(),
        launch_uri: "com.epicgames.launcher://apps/ns%3Acat%3AEel?action=launch&silent=true".into(),
        kind: EntryKind::Game,
        executable: Some(r"Kena\Kena.exe".into()),
    };
    assert_eq!(epic_game(ITEM), Some(expected));
}

#[test]
fn skips_epic_add_ons_and_unfinished_installs() {
    let cases = [
        ("false", "true"),
        (
            "\"MainGameAppName\": \"Eel\"",
            "\"MainGameAppName\": \"Other\"",
        ),
        ("\"games\"", "\"addons\""),
        ("{ \"AppName\"", "\"AppName\""),
    ];
    for (replace, with) in cases {
        assert_eq!(epic_game(&ITEM.replace(replace, with)), None, "{with}");
    }
}

#[test]
fn hostile_texts_take_no_longer_than_their_length() {
    let start = std::time::Instant::now();
    let vdf: String = (0..50_000).map(|i| format!("{i} a {i} {{}} ")).collect();
    assert!(steam_game(&vdf).is_none());
    let dashes = "-".repeat(200_000);
    assert_eq!(clean(&dashes), dashes);
    // Before, each of them took minutes.
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}
