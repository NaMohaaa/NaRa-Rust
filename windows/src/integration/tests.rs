#![allow(clippy::unwrap_used)]
//! The desktop tests work in temporary folders that play the desktops of the user and of the PC. The real ones are never touched.

use super::desktop_tidy::is_app_shortcut;
use super::load::{Times, busiest};
use super::startup::from_command;
use super::*;
use crate::system::{
    Folder, Hive, ItemList, Key, LinkTarget, LinkWriter, Value, delete_key, on_shell_thread,
    read_link, set_value,
};
use crate::testing::TestFolder;
use nara_core::chars::compare;
use nara_core::diary::ThisPc;
use nara_core::discovery::file_name;
use nara_core::model::{ArchivedShortcut, Moment};
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

// ---- Desktop --------------------------------------------------------------------------------------

struct Desktops {
    test: TestFolder,
    user: String,
    public: String,
    archive: String,
    tidy: DesktopTidy,
}

fn windows(file: &str) -> String {
    format!(r"{}\{file}", Folder::Windows.path().unwrap())
}

impl Desktops {
    fn new() -> Self {
        let test = TestFolder::new();
        let (user, public) = (test.folder("سطح المكتب"), test.folder("Public Desktop"));
        Self {
            archive: test.at(r"Documents\NaRa\Desktop shortcuts"),
            tidy: DesktopTidy::new(&user, &public),
            test,
            user,
            public,
        }
    }

    fn link(&self, folder: &str, name: &str, target: &str, arguments: Option<&str>) -> String {
        let link = LinkWriter {
            target: LinkTarget::Path(target),
            arguments,
            working_directory: None,
            description: None,
            icon: None,
        };
        let path = format!(r"{folder}\{name}.lnk");
        on_shell_thread(|| link.save(&path).unwrap());
        path
    }

    fn app(&self, folder: &str, name: &str) -> String {
        self.link(folder, name, &windows(r"System32\cmd.exe"), None)
    }

    fn all(&self) -> Vec<DesktopShortcut> {
        self.tidy.find(|_| true)
    }
}

fn write(folder: &str, name: &str, content: &str) -> String {
    let path = format!(r"{folder}\{name}");
    fs::write(&path, content).unwrap();
    path
}

fn names_in(folder: &str) -> Vec<String> {
    let files = fs::read_dir(folder).unwrap();
    let names = files.map(|f| f.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names.collect();
    names.sort_by(|a, b| compare(a, b));
    names
}

fn is_file(path: &str) -> bool {
    Path::new(path).is_file()
}

#[test]
fn lists_app_shortcuts_and_nothing_else() {
    let d = Desktops::new();
    let explorer = windows("explorer.exe");
    d.app(&d.user, "Tool");
    d.app(&d.public, "Shared");
    d.link(&d.user, "Gone", &d.test.at(r"removed\app.exe"), None);
    let game = "[InternetShortcut]\r\nURL=steam://rungameid/1\r\n";
    write(&d.user, "Game.url", game);
    write(&d.user, "ClickOnce.appref-ms", "x");
    let store = Some(r"shell:AppsFolder\X!App");
    d.link(&d.user, "Store", &explorer, store);

    write(&d.user, "Report.docx", "x");
    write(&d.user, "setup.exe", "x");
    let site = "[InternetShortcut]\r\nURL=https://example.com/\r\n";
    write(&d.user, "Site.url", site);
    d.test.folder(r"سطح المكتب\Folder.lnk");
    d.link(&d.user, "To folder", &d.test.folder("Photos"), None);
    d.link(&d.user, "To document", &d.test.file("notes.txt"), None);
    d.link(&d.user, "In disguise", &explorer, Some(d.test.path()));
    for own in ["NaRa", "NEXUS", "NaRa Rust"] {
        d.link(&d.user, own, &format!(r"C:\Apps\{own}\{own}.exe"), None);
    }
    d.app(&d.user, "Unknown");

    let found = d.tidy.find(|path| file_name(path) != "Unknown.lnk");
    let names: Vec<_> = found.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        ["ClickOnce", "Game", "Gone", "Shared", "Store", "Tool"]
    );
    let public: Vec<_> = found.iter().filter(|f| f.is_public).collect();
    assert_eq!(public.len(), 1);
    assert_eq!(public[0].name, "Shared");
}

#[test]
fn tells_store_apps_from_places() {
    let test = TestFolder::new();
    let link = |name: &str, item: &str| {
        on_shell_thread(|| {
            let item = ItemList::parse(item).unwrap();
            let link = LinkWriter {
                target: LinkTarget::Item(&item),
                arguments: None,
                working_directory: None,
                description: None,
                icon: None,
            };
            let path = test.at(name);
            link.save(&path).unwrap();
            is_app_shortcut(&path)
        })
    };
    let settings =
        "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
    assert!(link(
        "Settings.lnk",
        &format!(r"shell:AppsFolder\{settings}")
    ));
    assert!(!link("Bin.lnk", "shell:RecycleBinFolder"));
    assert!(!link("PC.lnk", "shell:MyComputerFolder"));
}

#[test]
fn moves_shortcuts_away_and_back() {
    let d = Desktops::new();
    let cmd = windows(r"System32\cmd.exe");
    d.app(&d.user, "Tool");
    d.link(&d.public, "Tool", &cmd, Some("/public"));
    d.app(&d.user, "لعبة");
    write(&d.user, "Report.docx", "keep me");
    fs::create_dir_all(&d.archive).unwrap();
    write(&d.archive, "Tool.lnk", "from an earlier run");

    let tidied = d.tidy.archive(&d.all(), &d.archive, None);
    assert!(!tidied.is_cancelled);
    assert_eq!(tidied.failed, Vec::<String>::new());
    assert_eq!(tidied.moved.len(), 3);
    assert_eq!(names_in(&d.user), ["Report.docx"]);
    assert!(names_in(&d.public).is_empty());
    for moved in &tidied.moved {
        assert!(moved.archived_path.starts_with(&d.archive) && is_file(&moved.archived_path));
    }
    let earlier = fs::read_to_string(format!(r"{}\Tool.lnk", d.archive)).unwrap();
    assert_eq!(earlier, "from an earlier run");
    let archived = names_in(&d.archive);
    assert_eq!(
        archived,
        ["Tool (2).lnk", "Tool (3).lnk", "Tool.lnk", "لعبة.lnk"]
    );

    // A new shortcut took the old name in the meantime.
    let newer = write(&d.user, "Tool.lnk", "newer");
    let back = d.tidy.restore(&tidied.moved, &d.archive, None);
    assert_eq!(back.failed, Vec::<String>::new());
    assert_eq!(back.moved, tidied.moved);
    assert_eq!(fs::read_to_string(newer).unwrap(), "newer");
    let user = names_in(&d.user);
    assert_eq!(
        user,
        ["Report.docx", "Tool (2).lnk", "Tool.lnk", "لعبة.lnk"]
    );
    let shared = on_shell_thread(|| read_link(&format!(r"{}\Tool.lnk", d.public)));
    assert_eq!(shared.unwrap().arguments.as_deref(), Some("/public"));
    assert_eq!(names_in(&d.archive), ["Tool.lnk"]);
}

#[test]
fn what_cannot_be_moved_is_reported_and_the_rest_still_moves() {
    let d = Desktops::new();
    let shortcut = |path: &str| DesktopShortcut {
        path: path.to_owned(),
        name: String::new(),
        is_public: false,
    };
    let (locked, free) = (d.app(&d.user, "Locked"), d.app(&d.user, "Free"));
    let missing = format!(r"{}\Missing.lnk", d.user);
    let hold = OpenOptions::new().read(true).share_mode(0).open(&locked);
    let all = [&locked, &free, &missing].map(|path| shortcut(path));
    let result = d.tidy.archive(&all, &d.archive, None);
    drop(hold.unwrap());
    let moved: Vec<_> = result.moved.iter().map(|m| &m.original_path).collect();
    assert_eq!(moved, [&free]);
    assert_eq!(result.failed, [locked.clone(), missing]);
    assert!(!result.is_cancelled);
    assert!(is_file(&locked));
}

fn record(from: String, to: String) -> ArchivedShortcut {
    ArchivedShortcut {
        original_path: from,
        archived_path: to,
        moved_at: Moment::now(),
    }
}

#[test]
fn restoring_copes_with_changes_in_between() {
    let d = Desktops::new();
    fs::create_dir_all(&d.archive).unwrap();
    let archived = |name: &str| format!(r"{}\{name}.lnk", d.archive);
    let gone = record(format!(r"{}\A.lnk", d.user), archived("A"));
    let undone = record(d.app(&d.user, "B"), archived("B"));
    let old_desktop = record(d.test.at(r"old desktop\C.lnk"), d.app(&d.archive, "C"));

    let all = [gone.clone(), undone.clone(), old_desktop.clone()];
    let result = d.tidy.restore(&all, &d.archive, None);
    assert_eq!(result.moved, [undone, old_desktop]);
    assert_eq!(result.failed, [gone.archived_path]);
    assert!(is_file(&format!(r"{}\C.lnk", d.user)));
}

#[test]
fn restoring_works_after_onedrive_moved_the_desktop_and_documents() {
    let d = Desktops::new();
    d.app(&d.user, "Tool");
    d.app(&d.public, "Shared");
    let moved = d.tidy.archive(&d.all(), &d.archive, None).moved;
    assert_eq!(moved.len(), 2);

    // OneDrive takes the documents along, while the old folder of the desktop stays behind.
    d.test.folder("OneDrive");
    let documents = d.test.at(r"OneDrive\Documents");
    fs::rename(d.test.at("Documents"), &documents).unwrap();
    let archive = format!(r"{documents}\NaRa\Desktop shortcuts");
    let desktop = d.test.folder(r"OneDrive\Desktop");
    assert!(moved.iter().all(|m| find_archived(m, &archive).is_some()));

    let result = DesktopTidy::new(&desktop, &d.public).restore(&moved, &archive, None);
    assert_eq!(result.failed, Vec::<String>::new());
    assert_eq!(result.moved, moved);
    assert_eq!(names_in(&desktop), ["Tool.lnk"]);
    assert_eq!(names_in(&d.public), ["Shared.lnk"]);
    assert!(names_in(&d.user).is_empty());
    assert!(moved.iter().all(|m| find_archived(m, &archive).is_none()));
}

// ---- Start with Windows ---------------------------------------------------------------------------

const PARENT: &str = r"Software\NaRa-Rust-Tests";

/// A key of its own, which removes itself.
struct TestKey(String);

impl TestKey {
    fn new() -> Self {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        Self(format!(r"{PARENT}\startup {} {number}", std::process::id()))
    }

    fn command(&self) -> Option<Value> {
        Key::open(Hive::CurrentUser, &format!(r"{}\Run", self.0))?.value("NaRa")
    }
}

impl Drop for TestKey {
    fn drop(&mut self) {
        let _ = delete_key(Hive::CurrentUser, &self.0);
    }
}

#[test]
fn switches_on_and_off() {
    let key = TestKey::new();
    let startup = Startup::below("NaRa", &key.0);
    assert_eq!(startup.state(), StartupState::Off);
    assert!(startup.switch_on(r"C:\Program Files\NaRa\NaRa.exe", "--minimized"));
    let command = "\"C:\\Program Files\\NaRa\\NaRa.exe\" --minimized";
    assert_eq!(key.command(), Some(Value::Text(command.into())));
    assert_eq!(startup.state(), StartupState::On);
    assert!(startup.switch_on(r"D:\NaRa.exe", ""));
    assert_eq!(key.command(), Some(Value::Text("\"D:\\NaRa.exe\"".into())));
    assert!(startup.switch_off());
    assert_eq!(key.command(), None);
    assert_eq!(startup.state(), StartupState::Off);
    assert!(startup.switch_off());
}

#[test]
fn respects_task_manager_until_switched_on_again() {
    use StartupState::{BlockedInWindows, On};
    for (flag, expected) in [
        (2, On),
        (6, On),
        (3, BlockedInWindows),
        (7, BlockedInWindows),
    ] {
        let key = TestKey::new();
        let startup = Startup::below("NaRa", &key.0);
        assert!(startup.switch_on(r"C:\NaRa.exe", ""));
        let approved = format!(r"{}\Explorer\StartupApproved\Run", key.0);
        let set = |name, bytes: &[u8]| {
            let value = Value::Other(bytes.to_vec());
            set_value(Hive::CurrentUser, &approved, name, &value).unwrap();
        };
        set("NaRa", &[flag, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]);
        set("Other", &[3]);
        assert_eq!(startup.state(), expected, "{flag}");
        assert!(startup.switch_on(r"C:\NaRa.exe", ""));
        assert_eq!(startup.state(), On);
        let approved = Key::open(Hive::CurrentUser, &approved).unwrap();
        assert_eq!(approved.value("Other"), Some(Value::Other(vec![3])));
    }
}

#[test]
fn takes_a_command_apart() {
    let chat = r"C:\Program Files\Chat\chat.exe";
    for (command, path, arguments) in [
        (
            format!("\"{chat}\" --minimized"),
            Some(chat),
            Some("--minimized"),
        ),
        (format!("{chat} /start"), Some(chat), Some("/start")),
        (r"C:\Chat\chat.exe".into(), Some(r"C:\Chat\chat.exe"), None),
        ("something else".into(), None, None),
    ] {
        let program = from_command("key".into(), "Chat", &command, false);
        assert_eq!(program.path.as_deref(), path, "{command}");
        assert_eq!(program.arguments.as_deref(), arguments, "{command}");
        assert!(!program.is_allowed);
    }
}

#[test]
fn reads_what_this_pc_starts() {
    let programs = startup_programs().unwrap();
    let mut keys: Vec<_> = programs.iter().map(|p| p.key.to_lowercase()).collect();
    assert!(keys.iter().all(|key| !key.is_empty()));
    let all = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), all);
}

// ---- The PC ---------------------------------------------------------------------------------------

#[test]
fn idle_time_is_a_part_of_the_kernel_time() {
    let start = Times {
        idle: 100,
        kernel: 200,
        user: 50,
    };
    let look = |idle, kernel, user| {
        let now = Times {
            idle: start.idle + idle,
            kernel: start.kernel + kernel,
            user: start.user + user,
        };
        now.busy_since(&start)
    };
    assert_eq!(look(0, 0, 0), 0.0);
    assert_eq!(look(100, 100, 0), 0.0);
    assert_eq!(look(0, 50, 50), 1.0);
    assert_eq!(look(50, 60, 40), 0.5);
    // Processors do not agree on the time to the last digit.
    assert_eq!(look(101, 100, 0), 0.0);
}

#[test]
fn programs_on_one_engine_are_added_up() {
    let value = |program: u32, chip: u32, load| {
        let name = format!("pid_{program}_luid_0x0_0x{chip:08X}_phys_0_eng_0_engtype_3D");
        (name, load)
    };
    let values = [value(1, 1, 20.0), value(2, 1, 25.0), value(1, 2, 30.0)];
    assert_eq!(busiest(values.into_iter()), Some(0.45));
    assert_eq!(busiest([value(1, 1, 180.0)].into_iter()), Some(1.0));
    assert_eq!(busiest(std::iter::empty()), None);
}

#[test]
fn the_load_is_measured_while_somebody_wants_it() {
    let meter = LoadMeter::start();
    let start = Instant::now();
    let usage = loop {
        if let Some(usage) = meter.current() {
            break usage;
        }
        assert!(start.elapsed() < Duration::from_secs(20));
        thread::sleep(Duration::from_millis(50));
    };
    assert!((0.0..=1.0).contains(&usage.highest()));
}

#[test]
fn the_diary_hears_what_it_asks_about_this_pc() {
    let pc = DiaryPc::default();
    let cmd = windows(r"System32\cmd.exe");
    assert!(pc.describe(&cmd).is_some());
    assert!(pc.created_at(&cmd).is_some());
    // The disk with Windows stays, and nobody asks a server.
    assert_eq!(pc.disk_of(&cmd), None);
    assert_eq!(pc.disk_of(r"\\server\share\a"), None);
    assert_eq!(pc.describe(r"\\server\share\a.exe"), None);
}

#[test]
fn the_desktop_says_whether_it_shows_its_icons() {
    // Asked for what it already is, it changes nothing.
    let are_visible = are_desktop_icons_visible();
    assert!(show_desktop_icons(are_visible));
    assert_eq!(are_desktop_icons_visible(), are_visible);
}
