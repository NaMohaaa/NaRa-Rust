#![allow(clippy::unwrap_used)]
//! The real thing, on a PC made of one temporary folder and one key of its own below HKEY_CURRENT_USER\Software.

use super::registry_remover::RegistryRemover;
use super::*;
use crate::system::{Folder, Value, delete_key, set_value};
use crate::system::{Hive, Key};
use crate::testing::TestFolder;
use nara_core::language::Language;
use nara_core::model::{LaunchKind, LaunchSpec, Source, Sources};
use nara_core::uninstalling::{ProtectedPlaces, Reclaimed, RegistryPlaces};
use std::cell::Cell;
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command as Program};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::core::HSTRING;

struct FakePc {
    test: TestFolder,
    /// Without the hive.
    key: String,
    places: UninstallPlaces,
    uninstaller: Uninstaller,
    app: String,
    exe: String,
    entry: AppEntry,
    binned: Mutex<Vec<String>>,
}

impl Drop for FakePc {
    /// Takes out of the Recycle Bin exactly what the test put there: the item, and Windows' note about it.
    fn drop(&mut self) {
        let _ = delete_key(Hive::CurrentUser, &self.key);
        for item in self.binned.lock().unwrap().iter() {
            let Some((folder, name)) = item.rsplit_once('\\') else {
                continue;
            };
            let Some(id) = name.strip_prefix("$R") else {
                continue;
            };
            let _ = fs::remove_dir_all(item).or_else(|_| fs::remove_file(item));
            let _ = fs::remove_file(format!(r"{folder}\$I{id}"));
        }
    }
}

fn never(_: &str) -> bool {
    panic!("Tests never ask for administrator rights.")
}

fn remover(places: &UninstallPlaces) -> RegistryRemover {
    RegistryRemover {
        import: Box::new(never),
        ..RegistryRemover::new(places.registry.clone())
    }
}

fn exists(path: &str) -> bool {
    Path::new(path).exists()
}

fn run(program: &str, arguments: &str) {
    let mut program = Program::new(program);
    program.creation_flags(CREATE_NO_WINDOW.0);
    let output = program.raw_arg(arguments).output().unwrap();
    assert!(output.status.success(), "{arguments}");
}

fn import(file: &str) {
    run("reg.exe", &format!("import \"{file}\" /reg:64"));
}

impl FakePc {
    fn new() -> Self {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let test = TestFolder::new();
        let key = format!(
            r"Software\NaRa-Rust-Tests\uninstall {} {number}",
            std::process::id()
        );
        let full = |name: &str| format!(r"HKEY_CURRENT_USER\{key}\{name}");
        let places = UninstallPlaces {
            folders: ProtectedPlaces {
                program_roots: vec![test.folder("Program Files")],
                data_roots: vec![test.folder("Roaming")],
                sealed: vec![test.folder("Backups")],
                personal: vec![test.folder("Documents")],
                ..ProtectedPlaces::default()
            },
            registry: RegistryPlaces {
                uninstall: vec![full("Uninstall")],
                app_paths: vec![full("App Paths")],
                run: vec![full("Run")],
                software: full("Software"),
            },
            shortcut_folders: vec![test.folder("Start Menu")],
            flat_shortcut_folders: Vec::new(),
            backup_folder: test.at("Backups"),
        };
        let app = test.at(r"Program Files\Super App");
        let exe = test.file(r"Program Files\Super App\super.exe");
        test.file(r"Roaming\Super App\settings.json");
        test.file(r"Documents\thesis.txt");
        let shortcut = test.link(r"Start Menu\Super App", &exe);
        let entry = AppEntry {
            target_path: Some(exe.clone()),
            sources: Sources::from(Source::StartMenu),
            origin_paths: vec![shortcut],
            ..AppEntry::new(
                "super",
                "Super App",
                LaunchSpec::new(LaunchKind::ShellItem, exe.clone()),
            )
        };
        let pc = Self {
            uninstaller: Uninstaller::with(places.clone(), remover(&places)),
            test,
            key,
            places,
            entry,
            binned: Mutex::default(),
            app,
            exe,
        };
        pc.set(r"Uninstall\SuperApp", "DisplayName", "Super App");
        pc.set(r"Uninstall\SuperApp", "InstallLocation", &pc.app);
        let gone = format!("\"{}\\gone.exe\"", pc.app);
        pc.set(r"Uninstall\SuperApp", "UninstallString", &gone);
        pc.set("Run", "Super", &format!("\"{}\" --hidden", pc.exe));
        pc.set("Run", "Other", "\"C:\\Other\\other.exe\"");
        pc.set(r"Software\Super App", "Theme", "dark");
        pc
    }

    fn set(&self, path: &str, name: &str, text: &str) {
        let path = format!(r"{}\{path}", self.key);
        set_value(Hive::CurrentUser, &path, name, &Value::Text(text.into())).unwrap();
    }

    fn get(&self, path: &str, name: &str) -> Option<String> {
        let key = Key::open(Hive::CurrentUser, &format!(r"{}\{path}", self.key))?;
        key.text(name)
    }

    fn full(&self, name: &str) -> String {
        format!(r"HKEY_CURRENT_USER\{}\{name}", self.key)
    }

    fn record(&self) -> Leftover {
        let key = self.full(r"Uninstall\SuperApp");
        Leftover::new(LeftoverKind::UninstallRecord, key)
    }

    fn run_entry(&self, name: &str) -> Leftover {
        Leftover {
            value_name: Some(name.into()),
            ..Leftover::new(LeftoverKind::RunEntry, self.full("Run"))
        }
    }

    fn folder(&self) -> Leftover {
        Leftover::new(LeftoverKind::InstallFolder, self.app.clone())
    }

    fn plan(&self) -> Plan {
        let all = [self.entry.clone()];
        let mut plans = self.uninstaller.plans(&[(&self.entry, "Super App")], &all);
        assert_eq!(plans.len(), 1);
        plans.remove(0)
    }

    fn remove(&self, plan: &Plan, chosen: &[Leftover]) -> Removal {
        let removal = self.uninstaller.remove(plan, chosen, None, false);
        let places = removal.items.iter().filter_map(|item| item.in_bin.clone());
        self.binned.lock().unwrap().extend(places);
        removal
    }

    fn all_of(&self, plan: &Plan, kinds: &[LeftoverKind]) -> Vec<Leftover> {
        let mut items = self.uninstaller.leftovers(plan).items;
        items.retain(|item| kinds.contains(&item.kind));
        assert_eq!(items.len(), kinds.len());
        items
    }
}

fn whys(removal: &Removal) -> Vec<Option<WhyStayed>> {
    removal.items.iter().map(|item| item.why_stayed).collect()
}

use LeftoverKind::{
    DataFolder, InstallFolder, ProgramFile, RunEntry, Shortcut, SoftwareKey, UninstallRecord,
};

#[test]
fn ticked_things_go_to_the_bin_and_the_rest_stays() {
    let pc = FakePc::new();
    let plan = pc.plan();
    assert_eq!(plan.command, None);
    let (ticked, others): (Vec<_>, Vec<_>) = pc
        .uninstaller
        .leftovers(&plan)
        .items
        .into_iter()
        .partition(|item| item.is_ticked);
    let kinds = |items: &[Leftover]| items.iter().map(|item| item.kind).collect::<Vec<_>>();
    let expected = [InstallFolder, Shortcut, UninstallRecord, RunEntry];
    assert_eq!(kinds(&ticked), expected);
    assert_eq!(kinds(&others), [DataFolder, SoftwareKey]);

    let removal = pc.remove(&plan, &ticked);
    assert_eq!(whys(&removal), [None; 4]);
    assert!(!exists(&pc.app));
    assert_eq!(fs::read_dir(pc.test.at("Start Menu")).unwrap().count(), 0);
    assert!(exists(&pc.test.at(r"Roaming\Super App\settings.json")));
    assert!(exists(&pc.test.at(r"Documents\thesis.txt")));
    assert_eq!(pc.get(r"Uninstall\SuperApp", "DisplayName"), None);
    assert_eq!(pc.get("Run", "Super"), None);
    assert!(pc.get("Run", "Other").is_some());
    assert_eq!(pc.get(r"Software\Super App", "Theme").unwrap(), "dark");

    // In the Recycle Bin, not gone.
    let place = removal.items[0].in_bin.as_ref().unwrap();
    assert!(place.to_lowercase().contains("$recycle.bin"));
    assert!(exists(&format!(r"{place}\super.exe")));

    // And what was saved puts the registry back.
    let backup = removal.backup_folder.unwrap();
    assert!(backup.starts_with(&pc.test.at(r"Backups\Super App ")));
    for file in fs::read_dir(backup).unwrap() {
        import(file.unwrap().path().to_str().unwrap());
    }
    let name = pc.get(r"Uninstall\SuperApp", "DisplayName");
    assert_eq!(name.unwrap(), "Super App");
    let run = pc.get("Run", "Super").unwrap();
    assert_eq!(run, format!("\"{}\" --hidden", pc.exe));
}

#[test]
fn what_changed_since_the_list_was_made_is_left_alone() {
    let pc = FakePc::new();
    let plan = pc.plan();
    let chosen = pc.all_of(&plan, &[InstallFolder, UninstallRecord]);
    // Another program moves in while the list is on the screen.
    pc.test.file(r"Program Files\Super App\Guest\guest.exe");
    pc.set(r"Uninstall\Guest", "DisplayName", "Guest");
    let guest = format!(r"{}\Guest", pc.app);
    pc.set(r"Uninstall\Guest", "InstallLocation", &guest);

    let removal = pc.remove(&plan, &chosen);
    assert!(whys(&removal).iter().all(Option::is_some));
    assert!(exists(&pc.exe));
    assert!(pc.get(r"Uninstall\SuperApp", "DisplayName").is_some());
    assert_eq!(removal.backup_folder, None);
}

#[test]
fn things_that_were_never_offered_are_refused() {
    let pc = FakePc::new();
    let plan = pc.plan();
    let thesis = pc.test.at(r"Documents\thesis.txt");
    let chosen = [
        Leftover::new(InstallFolder, pc.test.at("Documents")),
        Leftover::new(DataFolder, pc.test.at("Roaming")),
        pc.run_entry("Other"),
        Leftover::new(Shortcut, thesis.clone()),
    ];
    let removal = pc.remove(&plan, &chosen);
    assert_eq!(whys(&removal), [Some(WhyStayed::Changed); 4]);
    assert!(exists(&thesis));
    assert!(pc.get("Run", "Other").is_some());
}

fn junction(link: &str, target: &str) {
    run("cmd.exe", &format!("/c mklink /J \"{link}\" \"{target}\""));
}

#[test]
fn a_junction_is_never_followed() {
    let pc = FakePc::new();
    let elsewhere = pc.test.at(r"Documents\Elsewhere");
    fs::rename(&pc.app, &elsewhere).unwrap();
    junction(&pc.app, &elsewhere);
    assert!(exists(&pc.exe));
    let plan = pc.plan();
    let left = pc.uninstaller.leftovers(&plan).items;
    assert!(left.iter().all(|item| item.kind != InstallFolder));
    let removal = pc.remove(&plan, &[pc.folder()]);
    assert_eq!(whys(&removal), [Some(WhyStayed::Changed)]);
    assert!(exists(&format!(r"{elsewhere}\super.exe")));
    // Only the link.
    fs::remove_dir(&pc.app).unwrap();
}

#[test]
fn a_file_in_use_keeps_the_folder_and_its_entries() {
    let pc = FakePc::new();
    let plan = pc.plan();
    let chosen = pc.all_of(&plan, &[InstallFolder, UninstallRecord, RunEntry]);
    let hold = OpenOptions::new().read(true).share_mode(0).open(&pc.exe);
    let removal = pc.remove(&plan, &chosen);
    drop(hold.unwrap());
    let stays = Some(WhyStayed::FolderStays);
    assert_eq!(whys(&removal), [Some(WhyStayed::InUse), stays, stays]);
    assert_eq!(removal.backup_folder, None);
    assert!(exists(&pc.exe));
    assert!(pc.get(r"Uninstall\SuperApp", "DisplayName").is_some());
    assert!(pc.get("Run", "Super").is_some());
}

#[test]
fn what_cannot_be_told_counts_as_there() {
    let pc = FakePc::new();
    let there = |name: &str| WindowsPc.exists(&format!(r"{}\{name}", pc.app));
    assert!(there("super.exe"));
    assert!(!there("gone.exe"));
    assert!(!there(r"gone\gone.exe"));
    assert!(!WindowsPc.exists(""));
    // Windows answers neither yes nor no.
    assert!(there(&"x".repeat(300)));
}

#[test]
fn everything_is_checked_again_when_windows_is_about_to_remove_it() {
    // Between handing it over and removing it lies the question for administrator rights, and with it any amount of time.
    let pc = FakePc::new();
    let first = pc.test.file(r"Program Files\one.txt");
    let second = pc.test.file(r"Program Files\two.txt");
    let paths = [first.clone(), second.clone()];
    let mut fates = on_shell_thread(|| {
        let asked = Cell::new(0);
        let check: recycler::Check = Rc::new(move |path| {
            asked.set(asked.get() + u32::from(path.ends_with("one.txt")));
            (path.ends_with("one.txt") && asked.get() > 1).then_some(WhyStayed::Changed)
        });
        recycler::recycle(&paths, &check, None, false)
    });
    assert_eq!(fates.take(&first), Fate::Stays(WhyStayed::Changed));
    assert!(exists(&first) && !exists(&second));
    let Fate::Gone(Some(place)) = fates.take(&second) else {
        panic!("not in the bin");
    };
    pc.binned.lock().unwrap().push(place);
}

#[test]
fn a_link_inside_the_folder_goes_without_what_it_leads_to() {
    let pc = FakePc::new();
    let documents = pc.test.at("Documents");
    junction(&format!(r"{}\linked", pc.app), &documents);
    let removal = pc.remove(&pc.plan(), &[pc.folder()]);
    assert_eq!(whys(&removal), [None]);
    assert!(!exists(&pc.app));
    assert!(exists(&format!(r"{documents}\thesis.txt")));
    // Only the link, before the bin is cleaned.
    let place = removal.items[0].in_bin.as_ref().unwrap();
    fs::remove_dir(format!(r"{place}\linked")).unwrap();
}

/// Ends with the test.
struct Running(Child);

impl Running {
    fn start(program: &str) -> Self {
        let mut program = Program::new(program);
        program.args(["-n", "60", "127.0.0.1"]);
        program.creation_flags(CREATE_NO_WINDOW.0);
        Self(program.stdout(std::process::Stdio::null()).spawn().unwrap())
    }

    fn has_ended(&mut self) -> bool {
        self.0.try_wait().unwrap().is_some()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn programs_in_the_folder_are_found_and_closed() {
    let pc = FakePc::new();
    let ping = format!(r"{}\System32\ping.exe", Folder::Windows.path().unwrap());
    let worker = format!(r"{}\worker.exe", pc.app);
    fs::copy(&ping, &worker).unwrap();
    let (mut inside, mut outside) = (Running::start(&worker), Running::start(&ping));
    let chosen = [pc.folder()];
    let found = pc.uninstaller.running(&chosen);
    let expected = RunningProgram {
        id: inside.0.id(),
        name: "worker".into(),
        path: worker.clone(),
    };
    assert_eq!(found, std::slice::from_ref(&expected));
    let same = Leftover::new(ProgramFile, worker);
    assert_eq!(pc.uninstaller.running(&[pc.folder(), same]), [expected]);
    let left = pc.uninstaller.close(&chosen, Duration::from_millis(300));
    assert_eq!(left, []);
    assert!(inside.has_ended());
    assert!(!outside.has_ended());
}

#[test]
fn entries_of_the_whole_pc_are_removed_in_one_import() {
    let pc = FakePc::new();
    let backup = pc.test.at(r"Backups\one");
    let texts = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&texts);
    let remover = RegistryRemover {
        needs_admin: |_| true,
        import: Box::new(move |file| {
            // Nobody can change it now.
            assert!(fs::write(file, "something else").is_err());
            seen.lock()
                .unwrap()
                .push(crate::system::decode(&fs::read(file).unwrap()));
            import(file);
            true
        }),
        ..remover(&pc.places)
    };
    let items = [pc.record(), pc.run_entry("Super")];
    let results = remover.remove(&[&items[0], &items[1]], &backup);
    assert_eq!(results, [None, None]);
    let texts = texts.lock().unwrap();
    assert_eq!(texts.len(), 1);
    assert!(texts[0].contains(&format!("[-{}]", items[0].path)));
    assert_eq!(pc.get(r"Uninstall\SuperApp", "DisplayName"), None);
    assert!(pc.get("Run", "Other").is_some());
    assert_eq!(fs::read_dir(backup).unwrap().count(), 2);
}

fn lead(link: &str, folder: &str) {
    let _ = fs::remove_dir(link);
    fs::create_dir_all(folder).unwrap();
    let mklink = Program::new("cmd")
        .args(["/c", "mklink", "/J", link, folder])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output();
    assert!(mklink.unwrap().status.success());
}

/// Whoever can write to Documents could lead the folder somewhere else while Windows asks for administrator rights.
#[test]
fn what_runs_with_all_rights_is_the_file_that_was_checked() {
    let pc = FakePc::new();
    let (link, evil) = (pc.test.at("link"), pc.test.at("evil"));
    lead(&link, &pc.test.at("real"));
    let seen = Arc::new(Mutex::new(String::new()));
    let (into, to_swap) = (Arc::clone(&seen), (link.clone(), evil));
    let remover = RegistryRemover {
        needs_admin: |_| true,
        import: Box::new(move |file| {
            let (link, evil) = &to_swap;
            lead(link, evil);
            fs::create_dir_all(format!(r"{link}\one")).unwrap();
            fs::write(format!(r"{link}\one\removal.tmp.reg"), "evil").unwrap();
            *into.lock().unwrap() = crate::system::decode(&fs::read(file).unwrap());
            false
        }),
        ..remover(&pc.places)
    };
    remover.remove(&[&pc.record()], &format!(r"{link}\one"));
    let seen = seen.lock().unwrap();
    assert!(seen.contains(&format!("[-{}]", pc.record().path)), "{seen}");
    fs::remove_dir(&link).unwrap();
}

/// Documents can be on a server that is away. Windows then neither says that a name is free nor that it is taken.
#[test]
fn a_backup_folder_nobody_can_look_at_ends_the_removal() {
    let pc = FakePc::new();
    let places = UninstallPlaces {
        backup_folder: pc.test.at("no|name"),
        ..pc.places.clone()
    };
    let uninstaller = Uninstaller::with(places.clone(), remover(&places));
    let plan = pc.plan();
    let record = pc.record();
    let removal = uninstaller.remove(&plan, &[record], None, false);
    assert_eq!(removal.items[0].why_stayed, Some(WhyStayed::NotSaved));
    assert!(pc.get(r"Uninstall\SuperApp", "DisplayName").is_some());
}

#[test]
fn refused_rights_leave_the_entries_where_they_are() {
    let pc = FakePc::new();
    let remover = RegistryRemover {
        needs_admin: |_| true,
        import: Box::new(|_| false),
        ..remover(&pc.places)
    };
    let results = remover.remove(&[&pc.record()], &pc.test.at(r"Backups\two"));
    assert_eq!(results, [Some(WhyStayed::NoAdminRights)]);
    assert!(pc.get(r"Uninstall\SuperApp", "DisplayName").is_some());
}

#[test]
fn without_a_backup_nothing_is_removed() {
    let pc = FakePc::new();
    // A file where the folder should go.
    let blocked = pc.test.file(r"Backups\blocked");
    let remover = remover(&pc.places);
    let results = remover.remove(&[&pc.record(), &pc.run_entry("Super")], &blocked);
    assert_eq!(results, [Some(WhyStayed::NotSaved); 2]);
    assert!(pc.get(r"Uninstall\SuperApp", "DisplayName").is_some());

    // And what a file cannot hold exactly is not saved either.
    let odd = Value::Other(vec![1, 2, 3]);
    let run = format!(r"{}\Run", pc.key);
    set_value(Hive::CurrentUser, &run, "Super", &odd).unwrap();
    let backup = pc.test.at(r"Backups\three");
    let results = remover.remove(&[&pc.run_entry("Super")], &backup);
    assert_eq!(results, [Some(WhyStayed::NotSaved)]);
    let run = Key::open(Hive::CurrentUser, &run).unwrap();
    assert_eq!(run.value("Super"), Some(odd));
}

#[test]
fn sizes_are_added_up_and_can_be_cut_short() {
    let pc = FakePc::new();
    let data = r"Program Files\Super App\more\data.bin";
    pc.test.write(data, &[b'x'; 1000]);
    let nobody = Cancellation::default();
    let whole = Duration::from_secs(10);
    assert_eq!(folder_size(&pc.app, whole, &nobody), (1001, true));
    assert_eq!(folder_size(&pc.exe, whole, &nobody), (1, true));
    assert!(!folder_size(&pc.app, Duration::ZERO, &nobody).1);
}

#[test]
fn what_it_took_up_is_measured_before_and_after() {
    let pc = FakePc::new();
    let data = pc
        .test
        .write(r"Program Files\Super App\data.bin", &[b'x'; 5000]);
    pc.test
        .write(r"Program Files\Super App\more.bin", &[b'x'; 3000]);
    let nobody = Cancellation::default();
    let plan = pc.plan();
    let meter = SpaceMeter::start(&pc.uninstaller, &plan, &nobody).unwrap();
    // Its own uninstaller.
    fs::remove_file(data).unwrap();
    let mut chosen = pc.uninstaller.leftovers(&plan).items;
    chosen.retain(|item| item.is_ticked);
    let shortcut = chosen.iter().find(|item| item.kind == Shortcut).unwrap();
    let shortcut = fs::metadata(&shortcut.path).unwrap().len();
    let removal = pc.remove(&plan, &chosen);
    let expected = Reclaimed {
        total: 8001 + shortcut,
        in_bin: Some(3001 + shortcut),
    };
    assert_eq!(meter.finish(&removal.items, &nobody), Some(expected));
}

#[test]
fn what_is_not_measured_in_time_stays_unknown() {
    let pc = FakePc::new();
    let plan = pc.plan();
    let cancelled = Cancellation::default();
    cancelled.cancel();
    assert!(SpaceMeter::start(&pc.uninstaller, &plan, &cancelled).is_none());
    // The program lies where NaRa does not look.
    let elsewhere = Plan {
        folder: None,
        ..plan
    };
    let nobody = Cancellation::default();
    assert!(SpaceMeter::start(&pc.uninstaller, &elsewhere, &nobody).is_none());
}

#[test]
fn files_that_are_only_in_the_cloud_take_no_room() {
    let pc = FakePc::new();
    let file = pc
        .test
        .write(r"Program Files\Super App\cloud.bin", &[b'x'; 1000]);
    // SAFETY: the path lives as long as the call.
    unsafe { SetFileAttributesW(&HSTRING::from(file), FILE_ATTRIBUTE_OFFLINE) }.unwrap();
    let nobody = Cancellation::default();
    let size = folder_size(&pc.app, Duration::from_secs(10), &nobody);
    assert_eq!(size, (1, true));
}

// ---- Not in the C# version ------------------------------------------------------------------------

#[test]
fn the_real_places_seal_every_version_of_nara() {
    let test = TestFolder::new();
    let places = UninstallPlaces::of_this_pc(&test.paths());
    let local = Folder::LocalAppData.path().unwrap();
    for name in ["NaRa", "NEXUS", "NaRa Rust"] {
        for folder in [
            format!(r"{local}\{name}"),
            format!(r"{local}\Programs\{name}"),
        ] {
            assert!(places.folders.sealed.contains(&folder), "{folder}");
        }
    }
    assert!(places.folders.sealed.contains(&test.at("data")));
    assert!(places.folders.program_roots.len() >= 2);
    assert_eq!(places.folders.data_roots.len(), 4);
    assert!(places.folders.personal.len() >= 8);
    assert_eq!(places.registry.run.len(), 6);
    assert_eq!(places.backup_folder, test.at("Removed apps"));
}

#[test]
fn hints_and_waiting_only_look() {
    let services = on_shell_thread(|| mentions::of(&Folder::Windows.path().unwrap()));
    // Every Windows has both in its own folder.
    let is_service = |m: &nara_core::uninstalling::Mention| {
        m.text(Language::English).starts_with("the service ")
    };
    assert!(services.iter().any(is_service));
    let cancelled = Cancellation::default();
    cancelled.cancel();
    assert!(!wait_for_windows_installer(&cancelled));
}

#[test]
fn parts_of_windows_are_never_removed_from_the_store() {
    let launch = LaunchSpec::new(LaunchKind::AppsFolder, "a");
    let plan = Plan {
        package_family: Some("Microsoft.WindowsStore_8wekyb3d8bbwe".into()),
        ..Plan::new("Store", AppEntry::new("a", "Store", launch))
    };
    let uninstaller = FakePc::new();
    let result = uninstaller.uninstaller.remove_store_app(&plan);
    assert_eq!(result, Err(UninstallError::PartOfWindows));
    let missing = Plan {
        package_family: Some("Nobody.HasThis_0123456789abc".into()),
        ..plan
    };
    let result = uninstaller.uninstaller.remove_store_app(&missing);
    assert_eq!(result, Err(UninstallError::NotInstalled("Store".into())));
}

#[test]
fn names_of_files_are_safe() {
    use super::registry_remover::file_name;
    assert_eq!(file_name(r#"a\b:c*"d""#), "a_b_c__d_");
    assert_eq!(file_name(" .. "), "app");
    assert_eq!(file_name(&"ي".repeat(80)), "ي".repeat(60));
}
