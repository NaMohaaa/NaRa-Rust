//! What may never be removed, how uninstall commands are read, and what is said about the space.

#![allow(clippy::unwrap_used)]

mod data;
mod pc;

use data::texts;
use nara_core::discovery::fold;
use nara_core::language::Language;
use nara_core::model::{AppEntry, LaunchKind, LaunchSpec};
use nara_core::uninstalling::*;
use pc::*;

// ---- Folders and files --------------------------------------------------------------------------

#[test]
fn unclear_paths_are_never_accepted() {
    let (places, pc) = (places(), FakePc::new());
    for path in [
        "",
        "   ",
        "App",
        r"..\App",
        r"\App",
        "C:",
        "C:App",
        r"\\server\share\App",
        r"\\?\UNC\server\share\App",
        r"\\.\C:\App",
        r"%ProgramFiles%\App",
        r"C:\%name%\App",
        r"C:\Program Files\App\..",
        r"C:\Program Files\App\..\..",
        r"C:\Program Files\App\.",
        r"C:\Program Files\App.",
        r"C:\Program Files\App ",
        r"C:\Program Files.\App",
        r"C:\Program Files \App",
        r"C:\Program Files\App:stream",
        r"C:\Program Files\*",
        r"C:\Program Files\App?",
        "C:\\Program Files\\App\nX",
        "C:\\Program Files\\App\0",
        r"C:\Program Files\CON",
        r"C:\Program Files\nul.txt",
        r"C:\Program Files\com1",
        r"C:\Program Files\a|b",
        "C:\\a\"b\\c",
    ] {
        assert_eq!(canonical(path), None, "{path}");
        assert!(refuse(path, &places, &pc).is_some(), "{path}");
        assert!(
            refuse_install_folder(path, &places, &pc).is_some(),
            "{path}"
        );
        assert!(refuse_gone_folder(path, &places, &pc).is_some(), "{path}");
        assert!(refuse_program_file(path, &places, &pc).is_some(), "{path}");
    }
}

#[test]
fn one_folder_has_one_spelling() {
    for (path, plain) in [
        ("c:/Program Files//App/", r"C:\Program Files\App"),
        (r"\\?\C:\Program Files\App", r"C:\Program Files\App"),
        (r"C:\100% real\App", r"C:\100% real\App"),
        (r"C:\com0\lpt10", r"C:\com0\lpt10"),
        (r"C:\", r"C:\"),
    ] {
        assert_eq!(canonical(path).as_deref(), Some(plain));
    }
}

#[test]
fn protected_folders_are_never_offered() {
    let (places, pc) = (places(), FakePc::new());
    for path in [
        r"C:\",
        r"D:\",
        r"C:\Windows",
        r"c:\WINDOWS\System32",
        r"C:\Windows\Temp\App",
        r"D:\Windows\App",
        r"C:\Windows.old\App",
        r"C:\Recovery\App",
        r"C:\$Recycle.Bin\App",
        r"D:\System Volume Information\App",
        r"C:\Program Files",
        r"C:\Program Files (x86)",
        r"C:\PROGRAM FILES",
        r"C:\Program Files\Common Files",
        r"C:\Program Files\Common Files\App",
        r"C:\Program Files\WindowsApps",
        r"C:\Program Files\WindowsApps\App_1.0",
        r"C:\Program Files\Windows Defender",
        r"C:\Program Files\Windows NT\Accessories",
        r"C:\Program Files\Internet Explorer",
        r"C:\Program Files\dotnet",
        r"C:\Program Files (x86)\InstallShield Installation Information\{1}",
        r"D:\WindowsApps\App",
        r"C:\ProgramData",
        r"C:\ProgramData\Package Cache\{1}",
        r"C:\ProgramData\Package Cache",
        r"C:\Users",
        r"C:\Users\me",
        r"C:\Users\me\AppData",
        r"C:\Users\me\AppData\Local",
        r"C:\Users\me\AppData\Roaming",
        r"C:\Users\me\AppData\LocalLow",
        r"C:\Users\me\AppData\Local\Programs",
        r"C:\Users\me\AppData\Local\Microsoft",
        r"C:\Users\me\AppData\Local\Microsoft\App",
        r"C:\Users\me\AppData\Roaming\Microsoft\Windows",
        r"C:\Users\me\AppData\Local\Packages\App",
        r"C:\Users\me\AppData\Local\Temp\App",
        r"C:\Users\other\AppData\Local\App",
        r"C:\Users\Public\App",
        r"C:\Users\me\App",
        r"C:\Users\me\source\App",
        r"C:\Users\me\Documents",
        r"C:\Users\me\Documents\App",
        r"C:\Users\me\Desktop\App",
        r"C:\Users\me\OneDrive\Tools\App",
        r"D:\My Pictures\App",
        r"D:\My Pictures",
        r"C:\Users\me\AppData\Local\NaRa",
        r"C:\Users\me\AppData\Local\Programs\NaRa",
        r"C:\Users\me\AppData\Local\Programs\NaRa\sub",
        r"D:\Games",
        r"D:\SteamLibrary",
        r"D:\SteamLibrary\steamapps",
        r"D:\SteamLibrary\steamapps\common",
        r"C:\Other\steamapps\common",
        r"C:\Other\steamapps",
        r"D:\App",
        r"C:\PCSX2",
        r"E:\Stick\App",
        r"Z:\Net\App",
    ] {
        let names = [fold(path.rsplit('\\').next().unwrap())];
        assert!(
            refuse_install_folder(path, &places, &pc).is_some(),
            "{path}"
        );
        assert!(refuse_gone_folder(path, &places, &pc).is_some(), "{path}");
        let refusal = refuse_data_folder(path, &names, &[], &places, &pc);
        assert!(refusal.is_some(), "{path}");
    }
}

#[test]
fn folders_of_apps_are_fine() {
    for path in [
        r"C:\Program Files\App",
        r"C:\Program Files (x86)\Maker\App",
        r"C:\Users\me\AppData\Local\Programs\App",
        r"C:\Users\me\AppData\Local\App",
        r"D:\Games\App",
        r"D:\SteamLibrary\steamapps\common\App",
        r"C:\Program Files\تطبيق",
    ] {
        let refusal = refuse_install_folder(path, &places(), &FakePc::new());
        assert_eq!(refusal, None, "{path}");
    }
}

#[test]
fn links_and_other_drives_in_disguise_are_refused() {
    let mut pc = FakePc::new();
    pc.links.push(r"C:\Program Files\Link".into());
    let moved = (r"C:\Program Files\Moved".into(), r"D:\My Pictures".into());
    pc.real.push(moved);
    let short = (r"C:\PROGRA~1".into(), r"C:\Program Files".into());
    pc.long.push(short);
    for (path, reason) in [
        (r"C:\Program Files\Link", Reason::Link),
        (r"C:\Program Files\Link\App", Reason::Link),
        (r"C:\Program Files\Moved", Reason::Link),
        (r"C:\PROGRA~1\App", Reason::Unclear),
        (r"E:\Stick\App", Reason::Drive),
    ] {
        assert_eq!(refuse_install_folder(path, &places(), &pc), Some(reason));
    }
}

#[test]
fn data_folders_need_the_apps_own_name_right_below_a_data_root() {
    let (places, pc) = (places(), FakePc::new());
    let (names, vendors) = (texts(&["superapp"]), texts(&["maker"]));
    let check = |path: String| refuse_data_folder(&path, &names, &vendors, &places, &pc);
    assert_eq!(check(format!(r"{ROAMING}\Super App")), None);
    assert_eq!(check(format!(r"{LOCAL}\Maker\SuperApp")), None);
    for path in [
        r"Other",
        "Maker",
        r"Someone\SuperApp",
        r"Maker\Deep\SuperApp",
    ] {
        assert!(check(format!(r"{LOCAL}\{path}")).is_some(), "{path}");
    }
    assert!(check(format!(r"{FILES}\SuperApp")).is_some());
}

#[test]
fn a_program_file_may_be_personal_but_not_part_of_windows() {
    let (places, mut pc) = (places(), FakePc::new());
    let desk = r"C:\Users\me\Desktop\tool.exe";
    assert!(refuse_program_file(desk, &places, &pc).is_some());
    pc.add(desk);
    assert_eq!(refuse_program_file(desk, &places, &pc), None);
    assert_eq!(refuse(desk, &places, &pc), Some(Reason::Yours));
    for path in [
        r"C:\Windows\notepad.exe",
        r"C:\Users\other\Desktop\tool.exe",
    ] {
        assert!(refuse_program_file(path, &places, &pc).is_some());
    }
}

// ---- The registry -------------------------------------------------------------------------------

fn key(kind: LeftoverKind, path: impl Into<String>, value: Option<&str>) -> Leftover {
    Leftover {
        value_name: value.map(String::from),
        ..Leftover::new(kind, path)
    }
}

#[test]
fn keys_of_one_app_are_fine() {
    use LeftoverKind::*;
    for item in [
        key(UninstallRecord, format!(r"{USER}\Uninstall\App"), None),
        key(UninstallRecord, format!(r"{MACHINE}\Uninstall\{{1}}"), None),
        key(AppPath, format!(r"{MACHINE}\App Paths\app.exe"), None),
        key(RunEntry, format!(r"{USER}\Run"), Some("App")),
        key(SoftwareKey, format!(r"{SOFTWARE}\App"), None),
        key(SoftwareKey, format!(r"{SOFTWARE}\Maker\App"), None),
    ] {
        assert!(allows_key(&item, &registry()), "{item:?}");
    }
}

#[test]
fn everything_else_is_not() {
    use LeftoverKind::*;
    let uninstall = |rest: &str| format!(r"{USER}\Uninstall{rest}");
    let run = || format!(r"{USER}\Run");
    let software = |rest: &str| format!("{SOFTWARE}{rest}");
    for item in [
        key(UninstallRecord, uninstall(""), None),
        key(UninstallRecord, uninstall(r"\"), None),
        key(UninstallRecord, uninstall(r"\ "), None),
        key(UninstallRecord, uninstall(r"\App\Sub"), None),
        key(
            UninstallRecord,
            uninstall("\\App]\r\n[-HKEY_CURRENT_USER\\Software"),
            None,
        ),
        key(UninstallRecord, uninstall(r"\A[pp]"), None),
        key(UninstallRecord, uninstall(r"X\App"), None),
        key(UninstallRecord, uninstall(r"\App"), Some("Value")),
        key(UninstallRecord, r"HKEY_LOCAL_MACHINE\SYSTEM\App", None),
        key(AppPath, format!(r"{MACHINE}\App Paths"), None),
        key(AppPath, uninstall(r"\App"), None),
        key(RunEntry, run(), None),
        key(RunEntry, run(), Some("")),
        key(RunEntry, run(), Some(" ")),
        key(RunEntry, run() + r"\App", Some("App")),
        key(RunEntry, run(), Some("a\nb")),
        key(RunEntry, uninstall(""), Some("App")),
        key(SoftwareKey, software(""), None),
        key(SoftwareKey, software(r"\"), None),
        key(SoftwareKey, software(r"\Microsoft"), None),
        key(SoftwareKey, software(r"\microsoft\App"), None),
        key(SoftwareKey, software(r"\Classes\App"), None),
        key(SoftwareKey, software(r"\App\Policies"), None),
        key(SoftwareKey, software(r"\A\B\C"), None),
        key(SoftwareKey, r"HKEY_LOCAL_MACHINE\SOFTWARE\App", None),
        key(SoftwareKey, software(r"\NaRa"), None),
        key(SoftwareKey, r"HKEY_CURRENT_USER\Environment", None),
        key(SoftwareKey, software(r"\\App"), None),
        key(InstallFolder, uninstall(r"\App"), None),
    ] {
        assert!(!allows_key(&item, &registry()), "{item:?}");
    }
}

#[test]
fn reg_files_cannot_be_led_astray_by_names() {
    let run = format!(r"{USER}\Run");
    let text = removal_file(&[
        key(
            LeftoverKind::UninstallRecord,
            format!(r"{USER}\Uninstall\App"),
            None,
        ),
        key(LeftoverKind::RunEntry, run.clone(), Some("a\"b\\c")),
    ]);
    let expected = format!(
        "Windows Registry Editor Version 5.00\r\n\r\n[-{USER}\\Uninstall\\App]\r\n\r\n[{run}]\r\n\"a\\\"b\\\\c\"=-\r\n"
    );
    assert_eq!(text, expected);
    for (value, is_expandable, ending) in [
        (
            "\"C:\\a.exe\" /x",
            false,
            "\"App\"=\"\\\"C:\\\\a.exe\\\" /x\"\r\n",
        ),
        ("%", true, "\"App\"=hex(2):25,00,00,00\r\n"),
        ("a\n", false, "\"App\"=hex(1):61,00,0a,00,00,00\r\n"),
    ] {
        assert!(value_file(&run, "App", value, is_expandable).ends_with(ending));
    }
}

// ---- Commands -----------------------------------------------------------------------------------

const PRODUCT: &str = "{01234567-89AB-CDEF-0123-456789ABCDEF}";

fn is_file(path: &str) -> bool {
    [
        r"c:\program files\my app\un inst.exe",
        r"c:\app\u.exe",
        r"c:\windows\system32\msiexec.exe",
        r"c:\windows\system32\rundll32.exe",
        r"c:\program.exe",
    ]
    .contains(&path.to_lowercase().as_str())
}

fn parse(text: &str) -> Option<Command> {
    Command::parse(text, SYSTEM, &is_file)
}

#[test]
fn commands_are_split_into_program_and_arguments() {
    let my_app = r"C:\Program Files\My App\un inst.exe";
    let msiexec = r"C:\Windows\system32\msiexec.exe";
    for (text, program, arguments) in [
        (
            "\"C:\\Program Files\\My App\\un inst.exe\" /S",
            my_app,
            Some("/S"),
        ),
        (
            r"C:\Program Files\My App\un inst.exe /S _?=C:\x.exe",
            my_app,
            Some(r"/S _?=C:\x.exe"),
        ),
        (r"C:\App\u.exe", r"C:\App\u.exe", None),
        ("  \"C:/App/u.exe\"  ", r"C:\App\u.exe", None),
        (
            "rundll32 a.dll,Remove",
            r"C:\Windows\system32\rundll32.exe",
            Some("a.dll,Remove"),
        ),
        (
            "MsiExec.exe /I{01234567-89ab-CDEF-0123-456789abcdef}",
            msiexec,
            Some("/X{01234567-89ab-CDEF-0123-456789abcdef}"),
        ),
        (
            "\"C:\\Windows\\system32\\msiexec.exe\" /x {01234567-89AB-CDEF-0123-456789ABCDEF} A=1",
            msiexec,
            Some("/x {01234567-89AB-CDEF-0123-456789ABCDEF} A=1"),
        ),
    ] {
        assert_eq!(
            parse(text),
            Some(Command::new(program, arguments)),
            "{text}"
        );
    }
}

#[test]
fn what_cannot_be_started_safely_is_no_uninstaller() {
    for text in [
        "",
        r"C:\Gone\u.exe /S",
        "\"C:\\App\\u.exe",
        "u.exe",
        r"..\u.exe",
        r"\\server\u.exe",
        "msiexec.exe /I setup.msi",
        "MsiExec.exe",
        "C:\\App\\u.exe\n/x",
        "steam://uninstall/1 & calc",
        // Only launchers are known to uninstall something.
        "file:///C:/Downloads/tool.exe",
        "https://example.com/uninstall",
        "unknown://uninstall/1",
        &format!("\"C:\\App\\u.exe\" {}", "x".repeat(40_000)),
    ] {
        assert_eq!(parse(text), None, "{text}");
    }
}

#[test]
fn addresses_stay_as_they_are() {
    let address = "steam://uninstall/440";
    assert_eq!(parse(address), Some(Command::address(address)));
}

fn quiet(key: &str, quiet: Option<&str>, visible: &Command) -> Command {
    let record = UninstallRecord {
        key: key.into(),
        quiet_uninstall_string: quiet.map(String::from),
        ..Default::default()
    };
    visible.quiet(&record, SYSTEM, &is_file)
}

#[test]
fn unattended_runs_use_the_quiet_command() {
    let visible = Command::new(r"C:\App\u.exe", None);
    let arguments = |text: &str, visible: &Command| quiet("k", Some(text), visible).arguments;
    let quiet_text = r"C:\App\u.exe /quiet";
    assert_eq!(arguments(quiet_text, &visible).as_deref(), Some("/quiet"));
    // Windows Installer has to be able to ask for permission, so its window stays.
    let installer = Command::new(r"C:\Windows\system32\msiexec.exe", Some("/X{1}"));
    let expected = Some("/X{1} /passive /norestart");
    assert_eq!(arguments(quiet_text, &installer).as_deref(), expected);
    let expected = format!("/X{PRODUCT} /passive /norestart");
    let given = arguments(&format!("msiexec /x {PRODUCT} /qn"), &visible);
    assert_eq!(given, Some(expected));
}

#[test]
fn without_a_quiet_command_the_visible_one_runs() {
    let visible = Command::new(r"C:\App\u.exe", Some("/ask"));
    for text in [None, Some(r"C:\Gone\u.exe /S"), Some("steam://uninstall/1")] {
        assert_eq!(quiet("k", text, &visible), visible);
    }
}

#[test]
fn inno_setup_is_told_not_to_restart_the_pc() {
    let visible = Command::new(r"C:\App\u.exe", None);
    for (text, arguments) in [
        (r"C:\App\u.exe /VERYSILENT", "/VERYSILENT /NORESTART"),
        (r"C:\App\u.exe /SILENT /norestart", "/SILENT /norestart"),
    ] {
        let command = quiet(
            r"HKEY_LOCAL_MACHINE\Uninstall\App_is1",
            Some(text),
            &visible,
        );
        assert_eq!(command.arguments.as_deref(), Some(arguments));
    }
}

// ---- Names --------------------------------------------------------------------------------------

#[test]
fn common_words_are_not_an_apps_own_name() {
    for name in [
        "App",
        "Player",
        "Microsoft",
        "Google",
        "2024",
        "bin",
        "NVIDIA Corporation",
        "OneDrive",
    ] {
        assert!(own_names([name]).is_empty(), "{name}");
    }
}

#[test]
fn own_names_and_makers_are_compared_without_ornament() {
    assert!(own_names(["Super-App 2.1 (x64)"]).contains(&"superapp".into()));
    assert!(vendor_names(["Discord Inc."]).contains(&"discord".into()));
}

// ---- The space ----------------------------------------------------------------------------------

const MB: u64 = 1 << 20;
const APP: &str = r"C:\Program Files\Super App";
const DATA: &str = r"C:\Users\me\AppData\Roaming\Super App";

fn place(path: &str, before: Option<u64>, after: Option<u64>) -> MeasuredPlace {
    MeasuredPlace {
        path: path.into(),
        before,
        after,
    }
}

fn emptied(path: &str, megabytes: u64) -> MeasuredPlace {
    place(path, Some(megabytes * MB), Some(0))
}

fn binned(path: &str, bytes: Option<u64>) -> BinnedItem {
    BinnedItem {
        path: path.into(),
        bytes,
    }
}

fn reclaimed(total: u64, in_bin: Option<u64>) -> Reclaimed {
    Reclaimed { total, in_bin }
}

#[test]
fn what_the_uninstaller_deleted_is_free_and_the_bin_is_not() {
    let places = [emptied(APP, 300), emptied(DATA, 50)];
    let all = Reclaimed::measure(&places, &[binned(DATA, Some(50 * MB))]).unwrap();
    assert_eq!(all, reclaimed(350 * MB, Some(50 * MB)));
    let expected = "350 MB burned. 50 MB of it is in the Recycle Bin, and free once you empty it.";
    assert_eq!(all.sentence(Language::English).as_deref(), Some(expected));
}

#[test]
fn it_is_said_in_one_sentence() {
    for (total, in_bin, sentence) in [
        (
            300 * MB,
            0,
            Some("300 MB burned, and that space is free again."),
        ),
        // A shortcut is not worth a word.
        (
            300 * MB,
            2000,
            Some("300 MB burned, and that space is free again."),
        ),
        (
            300 * MB,
            300 * MB,
            Some("300 MB burned. That space is free once you empty the Recycle Bin."),
        ),
        (
            300 * MB,
            300 * MB - 2000,
            Some("300 MB burned. That space is free once you empty the Recycle Bin."),
        ),
        (
            3 * 512 * MB,
            512 * MB,
            Some("1.5 GB burned. 512 MB of it is in the Recycle Bin, and free once you empty it."),
        ),
        (2000, 0, Some("1 KB burned, and that space is free again.")),
        (0, 0, None),
    ] {
        let said = reclaimed(total, Some(in_bin)).sentence(Language::English);
        assert_eq!(said.as_deref(), sentence);
    }
}

#[test]
fn where_things_went_is_not_guessed() {
    // Windows may have deleted what is too big for the bin, after asking.
    let some = Reclaimed::measure(&[emptied(APP, 300)], &[binned(APP, None)]).unwrap();
    assert_eq!(some, reclaimed(300 * MB, None));
    let expected = "300 MB burned. What went to the Recycle Bin is free once you empty it.";
    assert_eq!(some.sentence(Language::English).as_deref(), Some(expected));
}

#[test]
fn half_a_measurement_says_nothing() {
    let app = || emptied(APP, 300);
    let unknown_before = place(DATA, None, Some(0));
    assert_eq!(Reclaimed::measure(&[app(), unknown_before], &[]), None);
    assert_eq!(Reclaimed::measure(&[place(APP, Some(MB), None)], &[]), None);
    assert_eq!(Reclaimed::measure(&[app()], &[binned(DATA, None)]), None);
}

#[test]
fn what_stays_or_grows_does_not_count() {
    let places = [
        place(APP, Some(300 * MB), Some(200 * MB)),
        place(DATA, Some(MB), Some(9 * MB)),
    ];
    let expected = Some(reclaimed(100 * MB, Some(0)));
    assert_eq!(Reclaimed::measure(&places, &[]), expected);
    let nothing = Reclaimed::measure(&[place(APP, Some(MB), Some(MB))], &[]);
    assert_eq!(nothing.unwrap().sentence(Language::English), None);
}

#[test]
fn things_that_turned_up_later_are_counted_once() {
    let places = [emptied(APP, 10)];
    // Inside a measured folder, and somewhere else.
    let inside = binned(&format!(r"{APP}\logs"), Some(5 * MB));
    let all = Reclaimed::measure(&places, &[inside, binned(DATA, Some(2 * MB))]);
    assert_eq!(all, Some(reclaimed(12 * MB, Some(7 * MB))));
    // It grew before it went to the bin.
    let all = Reclaimed::measure(&places, &[binned(APP, Some(11 * MB))]);
    assert_eq!(all, Some(reclaimed(10 * MB, Some(10 * MB))));
}

#[test]
fn several_apps_are_added_up_only_when_all_are_known() {
    let some = |total, in_bin: Option<u64>| Some(reclaimed(total * MB, in_bin.map(|b| b * MB)));
    let sum = |all: &[Option<Reclaimed>]| Reclaimed::sum(all);
    assert_eq!(
        sum(&[some(200, Some(50)), some(100, Some(0))]),
        some(300, Some(50))
    );
    assert_eq!(sum(&[some(200, None), some(100, Some(0))]), some(300, None));
    assert_eq!(sum(&[some(200, Some(0)), None]), None);
    assert_eq!(sum(&[]), None);
}

// ---- Several at once, and what burns ------------------------------------------------------------

fn plan(name: &str) -> Plan {
    let launch = LaunchSpec::new(LaunchKind::ShellItem, name);
    Plan::new(name, AppEntry::new(name, name, launch))
}

fn with_program(name: &str, program: &str) -> Plan {
    Plan {
        program: Some(program.into()),
        ..plan(name)
    }
}

fn with_command(name: &str, command: &str) -> Plan {
    Plan {
        command: Some(Command::new(command, None)),
        ..plan(name)
    }
}

fn with_record(key: &str, plan: Plan) -> Plan {
    let record = UninstallRecord {
        key: key.into(),
        ..Default::default()
    };
    Plan {
        records: vec![record],
        ..plan
    }
}

fn hosted(plan: Plan) -> Plan {
    Plan {
        is_hosted: true,
        ..plan
    }
}

fn names<'a>(batch: &Batch<'a>) -> Vec<&'a str> {
    batch.plans.iter().map(|p| p.name.as_str()).collect()
}

#[test]
fn what_nara_may_not_remove_stays_and_says_why() {
    let windows = Plan {
        refusal: Some(Refusal::PartOfWindows),
        ..plan("Windows")
    };
    let chosen = [with_command("A", r"C:\A\u.exe"), windows];
    let batch = Batch::new(&chosen, true);
    assert_eq!(names(&batch), ["A"]);
    let kept = KeptApp {
        name: "Windows".into(),
        why: WhyKept::Refused(Refusal::PartOfWindows),
    };
    assert_eq!(batch.kept, [kept]);
}

#[test]
fn without_an_uninstaller_only_burning_helps() {
    let store = Plan {
        package_family: Some("Maker.App_1".into()),
        ..plan("Store app")
    };
    let chosen = [with_program("Portable", r"C:\P\p.exe"), store];
    let batch = Batch::new(&chosen, false);
    assert_eq!(names(&batch), ["Store app"]);
    assert_eq!(batch.kept.len(), 1);
    assert_eq!(batch.kept[0].name, "Portable");
    assert_eq!(batch.kept[0].why, WhyKept::NoUninstaller);
    assert_eq!(names(&Batch::new(&chosen, true)), ["Portable", "Store app"]);
}

#[test]
fn what_windows_lists_under_a_similar_name_is_said() {
    let word = Plan {
        namesake: Some("Microsoft 365".into()),
        ..with_program("Word", r"C:\O\word.exe")
    };
    let chosen = [word.clone()];
    let why = Batch::new(&chosen, false).kept.remove(0).why;
    assert!(why.text(Language::English).contains("“Microsoft 365”"));
    let command = Some(Command::new(r"C:\O\u.exe", None));
    assert_eq!(seen_elsewhere(&Plan { command, ..word }), None);
}

#[test]
fn programs_of_one_uninstaller_are_asked_once() {
    let word = || with_record("k1", with_command("Word", r"C:\O\u.exe"));
    let same_command = with_record("k2", with_command("Excel", r"C:\O\u.exe"));
    assert_eq!(names(&Batch::new(&[word(), same_command], false)), ["Word"]);
    let same_record = with_record("K1", with_command("Excel", r"C:\O\u2.exe"));
    assert_eq!(names(&Batch::new(&[word(), same_record], false)), ["Word"]);
    let b = Plan {
        program: Some(r"c:\p\P.exe".into()),
        ..with_command("B", r"C:\P\u.exe")
    };
    let chosen = [with_program("A", r"C:\P\p.exe"), b];
    assert_eq!(names(&Batch::new(&chosen, true)), ["B"]);
}

#[test]
fn apps_that_only_share_a_host_are_not_the_same() {
    let browser = r"C:\B\browser.exe";
    let chosen = [
        hosted(with_program("Page 1", browser)),
        hosted(with_program("Page 2", browser)),
        Plan {
            command: Some(Command::new(r"C:\B\u.exe", None)),
            ..with_program("Browser", browser)
        },
    ];
    assert_eq!(Batch::new(&chosen, true).plans.len(), 3);
    let store = Plan {
        package_family: Some("A_1".into()),
        ..plan("A")
    };
    assert!(!is_same_program(&store, &with_command("B", r"C:\B\u.exe")));
    assert!(!is_same_program(&plan("A"), &plan("B")));
}

fn super_app() -> Plan {
    with_program("Super App", &format!(r"{APP}\super.exe"))
}

fn shortcut() -> Leftover {
    Leftover::new(LeftoverKind::Shortcut, r"C:\Menu\Super App.lnk")
}

#[test]
fn only_a_program_that_goes_burns() {
    let folder = |path| Leftover::new(LeftoverKind::InstallFolder, path);
    let data = Leftover::new(LeftoverKind::DataFolder, DATA);
    let plan = super_app();
    assert!(will_go(&plan, &[folder(APP)], 3, |_| true));
    assert!(!will_go(&plan, &[shortcut(), data], 3, |_| true));
    assert!(will_go(&plan, &[shortcut()], 3, |_| false)); // its uninstaller took it
    let similar = [folder(r"C:\Program Files\Super")];
    assert!(!will_go(&plan, &similar, 3, |_| true));

    assert!(is_gone(&plan, 1, 3, |_| false));
    assert!(!is_gone(&plan, 2, 3, |_| true));
    assert!(!is_gone(&plan, 0, 3, |_| false));
}

#[test]
fn web_apps_burn_with_their_last_shortcut_although_the_browser_stays() {
    let web = Plan {
        is_web_app: true,
        ..hosted(with_program(
            "Page",
            r"C:\Program Files\Browser\browser.exe",
        ))
    };
    assert!(will_go(&web, &[shortcut()], 1, |_| true));
    assert!(!will_go(&web, &[shortcut()], 2, |_| true));
    assert!(is_gone(&web, 1, 1, |_| true));
    assert!(!is_gone(&plan("Game"), 1, 2, |_| false));
}

#[test]
fn a_game_that_a_launcher_starts_does_not_burn_with_its_shortcuts() {
    let game = hosted(with_program("Game", r"C:\Riot\RiotClientServices.exe"));
    assert!(!will_go(&game, &[shortcut()], 1, |_| true));
    assert!(!is_gone(&game, 1, 1, |_| true));
    assert!(!is_gone(&plan("Game"), 1, 1, |_| false));
}
