//! The cases of the C# CategorizerTests, under the same names. That the rules do not contradict each other is tested beside them.

#![allow(clippy::unwrap_used)]

use nara_core::categories::categorize;
use nara_core::discovery::steam_game;
use nara_core::model::*;

fn app(name: &str) -> AppEntry {
    AppEntry::new(
        "x",
        name,
        LaunchSpec::new(LaunchKind::ShellItem, r"C:\x.lnk"),
    )
}

fn at(name: &str, target: &str) -> AppEntry {
    AppEntry {
        launch: LaunchSpec::new(LaunchKind::ShellItem, target),
        target_path: Some(target.into()),
        ..app(name)
    }
}

fn category(entry: AppEntry) -> &'static str {
    categorize(&entry).id()
}

#[test]
fn apps_of_windows_are_known_without_their_name() {
    let cases = [
        ("Microsoft.BingSports", "internet"),
        ("Microsoft.BingFinance", "internet"),
        ("Microsoft.Microsoft3DViewer", "creative"),
        ("Microsoft.Print3D", "creative"),
        ("Microsoft.RemoteDesktop", "utilities"),
        ("Microsoft.WindowsCalculator", "productivity"),
    ];
    for (package, expected) in cases {
        let family = format!("{package}_8wekyb3d8bbwe");
        let entry = AppEntry {
            aumid: Some(format!("{family}!App")),
            package_family_name: Some(family),
            ..app("名前")
        };
        assert_eq!(category(entry), expected, "{package}");
    }
}

#[test]
fn what_the_scanner_knows_for_certain_is_not_second_guessed() {
    assert_eq!(
        category(AppEntry {
            kind: EntryKind::Game,
            ..app("Blender")
        }),
        "games"
    );
    assert_eq!(
        category(AppEntry {
            kind: EntryKind::SystemTool,
            ..app("Notepad")
        }),
        "system"
    );
}

#[test]
fn well_known_apps_are_recognised_by_name_alone() {
    let cases = [
        (
            "communication",
            &[
                "Discord",
                "WhatsApp",
                "Microsoft Teams",
                "Outlook",
                "Outlook (classic)",
                "Telegram Desktop",
                "Slack",
                "Zoom Workplace",
                "Skype for Business",
                "Signal",
                "Thunderbird",
            ][..],
        ),
        (
            "internet",
            &[
                "Brave",
                "Google Chrome",
                "Firefox",
                "Mozilla Firefox (x64 ar)",
                "Comet",
                "Microsoft Edge",
                "Opera GX",
                "UrbanVPN",
                "qBittorrent 5.0",
                "Free Download Manager",
                "Tor Browser",
            ][..],
        ),
        (
            "creative",
            &[
                "Blender 5.1",
                "DaVinci Resolve",
                "Canva",
                "Autodesk Fusion",
                "Shapr3D",
                "Bambu Studio",
                "OBS Studio",
                "Streamlabs Desktop",
                "Adobe Photoshop 2025",
                "GIMP 3.0",
                "Paint",
                "Microsoft Clipchamp",
                "CapCut",
                "FL Studio 2025",
                "TikTok LIVE Studio",
                "Video2X",
            ][..],
        ),
        (
            "development",
            &[
                "Visual Studio Code",
                "Microsoft Visual Studio Code (User)",
                "Arduino IDE",
                "Node.js",
                "Python 3.14",
                "KiCad 10.0",
                "Git",
                "Git Bash",
                "Terminal",
                "Windows Terminal",
                "Docker Desktop",
                "IntelliJ IDEA 2025.1",
                "GitHub Desktop",
                "Inno Setup Compiler",
                "Ollama",
                "Notepad++ (64-bit x64)",
                "JLCONE",
                "Unity Hub",
                "uv",
            ][..],
        ),
        (
            "media",
            &[
                "Spotify",
                "PotPlayer 64 bit",
                "iTunes",
                "SoundCloud - Music & Songs",
                "VLC media player",
                "Media Player",
                "Windows Media Player Legacy",
                "Netflix",
                "Photos",
                "TikTok",
                "Kodi",
                "MovieBoxPro.exe",
            ][..],
        ),
        (
            "productivity",
            &[
                "Word",
                "Microsoft Word 2024 - en-us",
                "Excel",
                "PowerPoint",
                "OneNote",
                "ChatGPT",
                "Claude",
                "Notepad",
                "Calculator",
                "Adobe Acrobat Reader",
                "Notion",
                "Obsidian",
                "LibreOffice Writer",
                "Microsoft OneDrive",
                "Copilot",
                "Sticky Notes (new)",
            ][..],
        ),
        (
            "hardware",
            &[
                "NVIDIA App",
                "Logitech G HUB",
                "NZXT CAM 4.76.9",
                "MSI Afterburner 4.6.6",
                "RGBFusion",
                "Realtek Audio Console",
                "FURY CTRL",
                "Razer Synapse",
                "HWiNFO64",
                "CPU-Z",
                "Elgato Stream Deck",
                "ASUS DriverHub",
                "vJoy Device List",
                "RivaTuner Statistics Server 7.3.7",
            ][..],
        ),
        (
            "games",
            &[
                "Steam",
                "Battle.net",
                "Riot Client",
                "Epic Games Launcher",
                "Rockstar Games Launcher",
                "XBOX",
                "PCSX2",
                "GOG GALAXY",
                "Overwatch",
                "Call of Duty: Black Ops 6",
                "Dead by Daylight",
                "Minecraft Launcher",
                "EA app",
                "Ubisoft Connect",
                "Playnite",
            ][..],
        ),
        (
            "utilities",
            &[
                "7-Zip File Manager",
                "7-Zip 25.01 (x64)",
                "WinRAR",
                "Revo Uninstaller 2.7.5",
                "SoundSwitch",
                "EarTrumpet",
                "PowerToys (Preview)",
                "Everything",
                "ShareX",
                "Snipping Tool",
                "Clock",
                "Phone Link",
                "Bitwarden",
                "Malwarebytes",
                "Cheat Engine 7.6",
                "TeamViewer",
            ][..],
        ),
        (
            "system",
            &[
                "Settings",
                "Control Panel",
                "Task Manager",
                "Microsoft Store",
                "File Explorer",
                "Windows Security",
                "Microsoft Visual C++ 2013 Redistributable (x64) - 12.0.40664",
                "Get Help",
                "Registry Editor",
            ][..],
        ),
    ];
    for (expected, names) in cases {
        for name in names {
            assert_eq!(category(app(name)), expected, "{name}");
        }
    }
}

#[test]
fn parts_of_words_do_not_count() {
    let cases = [
        ("Call of Duty: Codename", "games"),
        ("Codename Eagle", "other"),
        ("Wordle Unlimited", "other"),
        ("Teamspirit", "other"),
        ("Excelsior", "other"),
        ("Discordant", "other"),
        ("The Steamer", "other"),
        ("Gitarren Trainer", "other"),
        ("Paintball Arena", "other"),
    ];
    for (name, expected) in cases {
        assert_eq!(category(app(name)), expected, "{name}");
    }
}

#[test]
fn the_most_specific_rule_wins() {
    let cases = [
        ("Claude Code", "development"),
        ("TikTok LIVE Studio", "creative"),
        ("Elgato Studio", "creative"),
        ("iCloud Passwords", "utilities"),
        ("Chrome Remote Desktop", "utilities"),
        ("GitHub Copilot", "development"),
        ("Roblox Studio", "development"),
    ];
    for (name, expected) in cases {
        assert_eq!(category(app(name)), expected, "{name}");
    }
}

#[test]
fn program_package_folder_and_publisher_are_used_when_the_name_says_nothing() {
    let by_program = [
        (
            "development",
            "Calculator Tools 10.0",
            r"C:\Program Files\KiCad\10.0\bin\pcb_calculator.exe",
        ),
        (
            "development",
            "Whatever",
            r"C:\Program Files\KiCad\10.0\bin\new-tool.exe",
        ),
        (
            "creative",
            "Proxy Thing",
            r"C:\Program Files\Blackmagic Design\DaVinci Resolve\Helper.exe",
        ),
        (
            "games",
            "Unheard Of",
            r"G:\SteamLibrary\steamapps\common\Unheard Of\run.exe",
        ),
        (
            "system",
            "Some Console",
            r"C:\Windows\System32\something.exe",
        ),
        ("system", "Hilfe", r"C:\Windows\hh.exe"),
    ];
    for (expected, name, target) in by_program {
        assert_eq!(category(at(name, target)), expected, "{target}");
    }
    let by_publisher = [
        ("games", "Unheard Of", "CAPCOM Co., Ltd."),
        ("hardware", "Control Utility", "Logitech, Inc."),
    ];
    for (expected, name, publisher) in by_publisher {
        assert_eq!(
            category(AppEntry {
                publisher: Some(publisher.into()),
                ..app(name)
            }),
            expected
        );
    }
    let companions = "Microsoft.M365Companions_8wekyb3d8bbwe";
    let by_id = [
        (
            "productivity",
            "Untitled",
            "Anthropic.Claude.ArtifactApp.0001".to_owned(),
            None,
        ),
        (
            "communication",
            "Contacts",
            format!("{companions}!People"),
            Some(companions.to_owned()),
        ),
        (
            "productivity",
            "Cal",
            format!("{companions}!Calendar"),
            Some(companions.to_owned()),
        ),
        (
            "system",
            "Some Console",
            r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\something.exe".to_owned(),
            None,
        ),
    ];
    for (expected, name, aumid, package_family_name) in by_id {
        assert_eq!(
            category(AppEntry {
                aumid: Some(aumid),
                package_family_name,
                ..app(name)
            }),
            expected,
            "{name}"
        );
    }
    let folder = AppEntry {
        install_location: Some("C:/Riot Games/Unheard Of".into()),
        ..app("Unheard Of")
    };
    assert_eq!(category(folder), "games");
    let described = AppEntry {
        description: Some("A tiny music player for your desktop".into()),
        ..app("Tunes")
    };
    assert_eq!(category(described), "media");
    let unknown = AppEntry {
        publisher: Some("Zyx GmbH".into()),
        description: Some("Zyx".into()),
        ..at("Zyx", r"D:\Zyx\zyx.exe")
    };
    assert_eq!(category(unknown), "other");
}

#[test]
fn software_from_steam_is_not_a_game() {
    let cases = [
        ("431960", "Wallpaper Engine", "utilities"),
        ("365670", "Blender", "creative"),
        ("993090", "Lossless Scaling", "utilities"),
        ("629520", "Soundpad", "utilities"),
        ("250820", "SteamVR", "hardware"),
        ("381210", "Dead by Daylight", "games"),
    ];
    for (id, name, expected) in cases {
        let acf = format!(
            r#""AppState" {{ "appid" "{id}" "name" "{name}" "installdir" "{name}" "StateFlags" "4" }}"#
        );
        let game = steam_game(&acf).unwrap();
        let entry = AppEntry {
            install_location: Some(format!(
                r"G:\SteamLibrary\steamapps\common\{}",
                game.install_folder
            )),
            kind: game.kind,
            ..at(&game.name, &game.launch_uri)
        };
        assert_eq!(category(entry), expected, "{name}");
    }
}

#[test]
fn programs_that_only_start_something_else_are_ignored() {
    let cases = [
        (
            "media",
            "Some music bot",
            r"C:\Windows\System32\conhost.exe",
            Some("--headless run.cmd"),
        ),
        (
            "other",
            "Zyx",
            r"C:\Program Files\BraveSoftware\Brave-Browser\Application\chrome_proxy.exe",
            Some("--profile-directory=Default --app-id=abc"),
        ),
        (
            "internet",
            "Zyx",
            r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
            None,
        ),
        (
            "development",
            "Node.js command prompt",
            r"C:\Windows\System32\cmd.exe",
            Some("/k nodevars.bat"),
        ),
    ];
    for (expected, name, target, arguments) in cases {
        let entry = AppEntry {
            arguments: arguments.map(str::to_owned),
            ..at(name, target)
        };
        assert_eq!(category(entry), expected, "{name}");
    }
}

#[test]
fn user_names_in_paths_mean_nothing() {
    assert_eq!(
        category(at(
            "Zyx",
            r"C:\Users\git\AppData\Local\Programs\Zyx\zyx.exe"
        )),
        "other"
    );
    let vpn = r"C:\WINDOWS\Installer\{7998CAE9-FE17-41C2-97D8-294C383653A3}\urbanvpnapp.exe";
    assert_eq!(category(at("UrbanVPN", vpn)), "internet");
}

#[test]
fn empty_names_are_other() {
    for name in ["", "   ", "🚀", "---"] {
        let entry = AppEntry {
            publisher: Some(String::new()),
            install_location: Some(String::new()),
            description: Some(String::new()),
            ..at(name, "")
        };
        assert_eq!(category(entry), "other");
    }
}

#[test]
fn works_from_many_threads() {
    let ask = |i: usize| category(app(if i % 2 == 0 { "Discord" } else { "Steam" }));
    let found: Vec<&str> = std::thread::scope(|threads| {
        let ask = &ask;
        let asked: Vec<_> = (0..8)
            .map(|t| threads.spawn(move || (0..250).map(|i| ask(t + i)).collect::<Vec<_>>()))
            .collect();
        asked.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(found.len(), 2000);
    assert_eq!(
        found.iter().filter(|&&c| c == "communication").count(),
        1000
    );
    assert_eq!(found.iter().filter(|&&c| c == "games").count(), 1000);
}
