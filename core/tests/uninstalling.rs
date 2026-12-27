//! What belongs to an app and to nothing else, on ordinary and on unlucky PCs.

#![allow(clippy::unwrap_used)]

mod data;
mod pc;

use data::texts;
use nara_core::language::Language;
use nara_core::model::{AppEntry, EntryKind, LaunchKind, LaunchSpec, Source};
use nara_core::uninstalling::*;
use pc::*;

const EXE: &str = r"C:\Program Files\Super App\super.exe";
const SUPER: &str = r"C:\Program Files\Super App";
const UNINSTALLER: &str = r"C:\Program Files\Super App\unins000.exe";
const LNK: &str = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Super App.lnk";
const LNK_2: &str = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Super App.lnk2";
const WEB_APP: &str = "--app-id=abcdefghijklmnopabcdefghijklmnop";
const PRODUCT: &str = "{01234567-89AB-CDEF-0123-456789ABCDEF}";

struct World {
    pc: FakePc,
    places: ProtectedPlaces,
    registry: RegistryPlaces,
}

impl World {
    /// With only Windows on it.
    fn empty() -> Self {
        let mut pc = FakePc::new();
        pc.add(r"C:\Windows\system32\msiexec.exe");
        Self {
            pc,
            places: places(),
            registry: registry(),
        }
    }

    fn new() -> Self {
        let mut world = Self::empty();
        world.pc.add(EXE);
        world.pc.add(UNINSTALLER);
        world
    }

    fn planner(&self) -> Planner<'_> {
        Planner {
            places: &self.places,
            registry: &self.registry,
            pc: &self.pc,
            system_folder: SYSTEM,
            names: &|a, b| a.cmp(b),
        }
    }

    fn plan(&self, entry: &AppEntry, facts: &PcFacts) -> Plan {
        let mut facts = facts.clone();
        facts.entries.insert(0, entry.clone());
        self.planner().plan(entry, &entry.name, &facts)
    }

    fn run(&self, entry: &AppEntry, facts: &PcFacts) -> (Plan, Leftovers) {
        let plan = self.plan(entry, facts);
        let left = self.planner().leftovers(&plan, facts);
        (plan, left)
    }
}

fn app(name: &str, target: &str) -> AppEntry {
    let launch = LaunchSpec::new(LaunchKind::ShellItem, target);
    AppEntry {
        target_path: Some(target.into()),
        sources: Source::StartMenu.into(),
        ..AppEntry::new(format!("{name}|{target}"), name, launch)
    }
}

fn packaged(name: &str, family: &str) -> AppEntry {
    AppEntry {
        target_path: None,
        package_family_name: Some(family.into()),
        ..app(name, "x")
    }
}

fn made_by(publisher: &str, entry: AppEntry) -> AppEntry {
    AppEntry {
        publisher: Some(publisher.into()),
        ..entry
    }
}

fn known_by(origin: &str, entry: AppEntry) -> AppEntry {
    AppEntry {
        origin_paths: vec![origin.into()],
        ..entry
    }
}

fn started_with(arguments: &str, entry: AppEntry) -> AppEntry {
    AppEntry {
        id: format!("{}|{arguments}", entry.id),
        arguments: Some(arguments.into()),
        ..entry
    }
}

fn from(source: Source, entry: AppEntry) -> AppEntry {
    AppEntry {
        sources: source.into(),
        ..entry
    }
}

fn super_app() -> AppEntry {
    known_by(LNK, made_by("Maker Inc.", app("Super App", EXE)))
}

fn some(text: impl Into<String>) -> Option<String> {
    Some(text.into())
}

fn key() -> String {
    format!(r"{MACHINE}\Uninstall\SuperApp_is1")
}

fn quoted(program: &str) -> Option<String> {
    Some(format!("\"{program}\""))
}

fn record() -> UninstallRecord {
    UninstallRecord {
        key: key(),
        name: some("Super App 2.1"),
        publisher: some("Maker Inc."),
        install_location: some(SUPER),
        uninstall_string: quoted(UNINSTALLER),
        icon: some(EXE),
        ..Default::default()
    }
}

/// Of another app, with nothing but a folder.
fn other_record(name: &str, location: &str) -> UninstallRecord {
    UninstallRecord {
        key: format!(r"{MACHINE}\Uninstall\{name}"),
        name: some(name),
        install_location: some(location),
        ..Default::default()
    }
}

fn recorded(records: &[UninstallRecord]) -> PcFacts {
    PcFacts {
        records: records.to_vec(),
        ..Default::default()
    }
}

fn shortcut(path: &str, target: &str) -> ShortcutFact {
    ShortcutFact {
        path: path.into(),
        target: some(target),
        ..Default::default()
    }
}

fn registered(key: String, value: Option<&str>, program: &str) -> RegisteredProgram {
    RegisteredProgram {
        key,
        value_name: value.map(String::from),
        program: program.into(),
    }
}

fn app_path(name: &str, program: &str) -> RegisteredProgram {
    registered(format!(r"{MACHINE}\App Paths\{name}"), None, program)
}

fn run_entry(name: &str, program: &str) -> RegisteredProgram {
    registered(format!(r"{USER}\Run"), Some(name), program)
}

fn find(left: &Leftovers, kind: LeftoverKind) -> Option<&Leftover> {
    left.items.iter().find(|i| i.kind == kind)
}

fn folder(left: &Leftovers) -> Option<&Leftover> {
    find(left, LeftoverKind::InstallFolder)
}

fn has_folder(left: &Leftovers) -> bool {
    left.items.iter().any(|i| i.kind.is_folder())
}

fn has_ticked(left: &Leftovers) -> bool {
    left.items.iter().any(|i| i.is_ticked)
}

fn paths(left: &Leftovers) -> Vec<&str> {
    left.items.iter().map(|i| i.path.as_str()).collect()
}

fn notes(left: &Leftovers) -> String {
    let notes = left.notes.iter().map(|n| n.text(Language::English));
    notes.collect::<Vec<_>>().join("\n")
}

// ---- The ordinary case --------------------------------------------------------------------------

#[test]
fn an_installed_app_is_found_with_all_its_parts() {
    let mut world = World::new();
    for path in [
        format!(r"{ROAMING}\Super App\settings.json"),
        format!(r"{LOCAL}\Maker\SuperApp\cache"),
        format!(r"{LOCAL}\Maker\Other\x"),
        format!(r"{ROAMING}\Other\x"),
    ] {
        world.pc.add(path);
    }
    for key in [r"Maker\Super App", r"Maker\Other", "Other"] {
        world.pc.keys.push(format!(r"{SOFTWARE}\{key}"));
    }
    let other = format!(r"{FILES}\Other\other.exe");
    let other_lnk = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Other.lnk";
    let facts = PcFacts {
        entries: Vec::new(),
        records: vec![record(), other_record("Other", r"C:\Program Files\Other")],
        app_paths: vec![app_path("super.exe", EXE), app_path("other.exe", &other)],
        run_entries: vec![run_entry("Super", EXE), run_entry("Other", &other)],
        shortcuts: vec![shortcut(LNK, EXE), shortcut(other_lnk, &other)],
    };
    let (plan, left) = world.run(&super_app(), &facts);

    assert_eq!(plan.command.as_ref().unwrap().target, UNINSTALLER);
    use LeftoverKind::*;
    let expected = [
        (InstallFolder, SUPER.into(), true),
        (Shortcut, LNK.into(), true),
        (UninstallRecord, key(), true),
        (AppPath, format!(r"{MACHINE}\App Paths\super.exe"), true),
        (RunEntry, format!(r"{USER}\Run"), true),
        (DataFolder, format!(r"{ROAMING}\Super App"), false),
        (DataFolder, format!(r"{LOCAL}\Maker\SuperApp"), false),
        (SoftwareKey, format!(r"{SOFTWARE}\Maker\Super App"), false),
    ];
    let found = left
        .items
        .iter()
        .map(|i| (i.kind, i.path.clone(), i.is_ticked));
    assert_eq!(found.collect::<Vec<_>>(), expected);
    for item in &left.items {
        let is_data = matches!(item.kind, DataFolder | SoftwareKey);
        assert_eq!(item.may_hold_user_data, is_data);
        assert_eq!(world.planner().refuse_now(item, &plan), None);
    }
}

#[test]
fn office_apps_find_the_uninstaller_they_share() {
    let root = r"C:\Program Files\Microsoft Office";
    let office_app = |name, file: &str| {
        made_by(
            "Microsoft Corporation",
            app(name, &format!(r"{root}\{file}")),
        )
    };
    let word = office_app("Word", r"root\Office16\WINWORD.EXE");
    let excel = office_app("Excel", r"root\Office16\EXCEL.EXE");
    // An older one beside them.
    let old = office_app("Visio 2010", r"Office14\VISIO.EXE");
    let remover = r"C:\Program Files\Common Files\Microsoft Shared\ClickToRun\OfficeClickToRun.exe";
    let mut world = World::new();
    world.pc.add(remover);
    for entry in [&word, &excel] {
        world.pc.add(entry.target_path.clone().unwrap());
    }
    let office = |key: &str, name: &str, product: &str| UninstallRecord {
        key: format!(r"{MACHINE}\Uninstall\{key}"),
        name: some(name),
        publisher: some("Microsoft Corporation"),
        install_location: some(root),
        uninstall_string: Some(format!(
            "\"{remover}\" scenario=install productstoremove={product}.16_en-us_x-none"
        )),
        icon: some(remover),
        ..Default::default()
    };
    let suite = office(
        "O365ProPlusRetail - en-us",
        "Microsoft 365",
        "O365ProPlusRetail",
    );
    let facts = PcFacts {
        entries: vec![excel],
        ..recorded(std::slice::from_ref(&suite))
    };
    let plan = world.plan(&word, &facts);
    assert_eq!(plan.command.unwrap().target, remover);
    assert_eq!(plan.together, ["Excel"]);

    // With Visio beside it, nothing says which of the two uninstallers is meant.
    let visio = office("VisioProRetail - en-us", "Visio", "VisioProRetail");
    let both = PcFacts {
        records: vec![suite, visio],
        ..facts.clone()
    };
    assert_eq!(world.plan(&word, &both).command, None);

    // The older one was not installed by it, and must not take it along.
    world.pc.add(old.target_path.clone().unwrap());
    assert_eq!(world.plan(&old, &facts).command, None);
    let with_old = PcFacts {
        entries: vec![old],
        ..facts
    };
    let together = world.plan(&word, &with_old).together;
    assert!(!together.contains(&"Visio 2010".into()));
}

#[test]
fn after_its_uninstaller_ran_only_what_is_left_is_listed() {
    let mut world = World::new();
    let facts = PcFacts {
        shortcuts: vec![shortcut(LNK, EXE)],
        ..recorded(&[record()])
    };
    let plan = world.plan(&super_app(), &facts);
    assert!(world.planner().is_still_installed(&plan, &facts.records));

    world.pc.remove(EXE);
    world.pc.remove(UNINSTALLER);
    assert!(!world.planner().is_still_installed(&plan, &facts.records));
    let now = PcFacts {
        shortcuts: facts.shortcuts,
        ..Default::default()
    };
    let left = world.planner().leftovers(&plan, &now);
    assert_eq!(paths(&left), [LNK]);
    assert!(has_ticked(&left));
}

#[test]
fn still_installed_means_program_and_record() {
    let world = World::new();
    let is_still_installed =
        |plan: &Plan, now: &[UninstallRecord]| world.planner().is_still_installed(plan, now);
    let plan = world.plan(&super_app(), &recorded(&[record()]));
    assert!(!is_still_installed(&plan, &[]));
    assert!(is_still_installed(&plan, &[record()]));
    let uninstall = format!("\"{EXE}\" --uninstall-app-id=abcdefghijklmnopabcdefghijklmnop");
    let page = UninstallRecord {
        uninstall_string: Some(uninstall),
        ..record()
    };
    let entry = started_with(WEB_APP, app("Page", EXE));
    let web = world.plan(&entry, &recorded(std::slice::from_ref(&page)));
    assert!(is_still_installed(&web, &[page]));
    assert!(!is_still_installed(&web, &[]));
}

// ---- Never offered ------------------------------------------------------------------------------

#[test]
fn windows_nara_and_helpers_are_not_offered() {
    let of_kind = |kind| AppEntry {
        kind,
        ..super_app()
    };
    let nowhere = AppEntry {
        target_path: None,
        ..app("Nowhere", "x")
    };
    assert!(is_offered(&super_app()));
    let of_others = AppEntry {
        publisher: Some("Other Works".into()),
        ..app("Nexus", r"C:\Program Files\Nexus\Nexus.exe")
    };
    assert!(is_offered(&of_others), "others use that name too");
    let ours = AppEntry {
        publisher: Some("NaMoha".into()),
        ..of_others
    };
    for entry in [
        ours,
        app("Notepad", r"C:\Windows\notepad.exe"),
        of_kind(EntryKind::Helper),
        of_kind(EntryKind::SystemTool),
        app("NaRa", r"C:\Users\me\AppData\Local\Programs\NaRa\NaRa.exe"),
        app("Remote", r"\\server\share\app.exe"),
        nowhere,
        packaged("Store", "Microsoft.WindowsStore_8wekyb3d8bbwe"),
        packaged("Settings", "windows.immersivecontrolpanel_cw5n1h2txyewy"),
    ] {
        assert!(!is_offered(&entry), "{}", entry.name);
    }
    assert!(is_offered(&packaged(
        "Spotify",
        "SpotifyAB.SpotifyMusic_zpdnekdrzrea0"
    )));
    let player = app(
        "Media Player",
        r"C:\Program Files\Windows Media Player\wmplayer.exe",
    );
    let refusal = World::new().plan(&player, &PcFacts::default()).refusal;
    assert_eq!(refusal, Some(Refusal::PartOfWindows));
}

#[test]
fn an_app_whose_maker_forbids_it_is_refused() {
    let no_remove = UninstallRecord {
        no_remove: true,
        ..record()
    };
    let hidden = UninstallRecord {
        is_hidden: true,
        ..record()
    };
    for record in [no_remove, hidden] {
        let (plan, left) = World::new().run(&super_app(), &recorded(&[record]));
        assert_eq!(plan.refusal, Some(Refusal::ForbiddenByMaker));
        assert!(left.items.is_empty());
    }
}

// ---- Records from strangers ---------------------------------------------------------------------

#[test]
fn a_hostile_install_location_leads_to_no_folder_at_all() {
    for location in [
        r"C:\",
        r"C:\Users\me",
        r"C:\Users",
        "%ProgramFiles%",
        FILES,
        FILES_86,
        r"C:\Program Files\Common Files",
        r"C:\Windows",
        r"C:\Users\me\Documents",
        r"C:\Program Files\Super App\..",
        r"\\server\share",
        r"C:\ProgramData",
        LOCAL,
        ROAMING,
        r"D:\Games",
        "relative",
    ] {
        let record = UninstallRecord {
            install_location: some(location),
            ..record()
        };
        let (_, left) = World::new().run(&super_app(), &recorded(&[record]));
        assert!(!has_folder(&left), "{location}");
        assert!(!left.notes.is_empty(), "{location}");
        // The program stays, so nothing around it is ticked either.
        assert!(!has_ticked(&left), "{location}");
    }
}

#[test]
fn a_hostile_location_stays_harmless_when_the_program_is_gone() {
    let other = r"C:\Program Files\Other\other.exe";
    let mut world = World::empty();
    world.pc.paths = texts(&[other]);
    let hostile = UninstallRecord {
        install_location: some(FILES),
        ..record()
    };
    let facts = PcFacts {
        app_paths: vec![app_path("other.exe", other)],
        run_entries: vec![run_entry("Other", other)],
        shortcuts: vec![shortcut(LNK, other)],
        ..recorded(&[hostile])
    };
    let (_, left) = world.run(&super_app(), &facts);
    let is_record = |i: &Leftover| i.kind == LeftoverKind::UninstallRecord;
    assert!(left.items.iter().all(is_record), "{left:?}");
}

#[test]
fn the_same_name_alone_does_not_connect_a_record() {
    let record = UninstallRecord {
        install_location: None,
        uninstall_string: Some(format!("MsiExec.exe /X{PRODUCT}")),
        icon: None,
        ..record()
    };
    let (plan, left) = World::new().run(&super_app(), &recorded(&[record]));
    assert!(plan.records.is_empty());
    assert_eq!(plan.command, None);
    assert_eq!(plan.namesake.as_deref(), Some("Super App 2.1"));
    assert!(find(&left, LeftoverKind::UninstallRecord).is_none());
    assert!(!folder(&left).unwrap().is_ticked);
}

#[test]
fn a_product_code_in_its_shortcut_connects_a_record() {
    let record = UninstallRecord {
        key: format!(r"{MACHINE}\Uninstall\{PRODUCT}"),
        install_location: None,
        uninstall_string: Some(format!("MsiExec.exe /I{PRODUCT}")),
        icon: None,
        ..record()
    };
    let shortcut = ShortcutFact {
        product_code: some(PRODUCT),
        ..shortcut(LNK, EXE)
    };
    let facts = PcFacts {
        shortcuts: vec![shortcut],
        ..recorded(&[record])
    };
    let command = World::new().plan(&super_app(), &facts).command.unwrap();
    assert_eq!(command.arguments, Some(format!("/X{PRODUCT}")));
}

#[test]
fn two_different_uninstallers_for_one_program_are_one_too_many() {
    let same = UninstallRecord {
        key: format!(r"{MACHINE}\Uninstall\Second"),
        ..record()
    };
    let different = UninstallRecord {
        uninstall_string: Some(format!("\"{UNINSTALLER}\" /other")),
        ..same.clone()
    };
    let world = World::new();
    let plan = world.plan(&super_app(), &recorded(&[record(), different]));
    assert_eq!(plan.command, None);
    assert!(plan.records.is_empty());
    let plan = world.plan(&super_app(), &recorded(&[record(), same]));
    assert_eq!(plan.records.len(), 2);
}

#[test]
fn an_uninstaller_that_is_gone_is_no_uninstaller() {
    let mut world = World::new();
    world.pc.remove(UNINSTALLER);
    let (plan, left) = world.run(&super_app(), &recorded(&[record()]));
    assert_eq!(plan.command, None);
    assert!(folder(&left).unwrap().is_ticked);
    assert!(
        find(&left, LeftoverKind::UninstallRecord)
            .unwrap()
            .is_ticked
    );
}

// ---- Other people's things ----------------------------------------------------------------------

#[test]
fn a_folder_with_another_app_in_it_is_left_alone() {
    let guest = r"C:\Program Files\Super App\Guest\guest.exe";
    let mut world = World::new();
    world.pc.add(guest);
    let guest_record = other_record("Guest", r"C:\Program Files\Super App\Guest");
    let facts = PcFacts {
        entries: vec![known_by(LNK_2, made_by("Else", app("Guest", guest)))],
        ..recorded(&[record(), guest_record])
    };
    let (_, left) = world.run(&super_app(), &facts);
    assert!(!has_folder(&left) && !has_ticked(&left));
    let note = Note::LeftAlone(SUPER.into(), Reason::SharedFolder);
    assert!(left.notes.contains(&note));
}

#[test]
fn a_record_that_appeared_since_the_plan_protects_the_folder_too() {
    let mut world = World::new();
    let plan = world.plan(&super_app(), &recorded(&[record()]));
    world.pc.add(r"C:\Program Files\Super App\New\new.exe");
    let new = other_record("New", r"C:\Program Files\Super App\New");
    let left = world
        .planner()
        .leftovers(&plan, &recorded(&[record(), new]));
    assert!(!has_folder(&left));
}

#[test]
fn the_folder_of_a_maker_is_not_the_apps() {
    let program = r"C:\Program Files\Maker\super.exe";
    let mut world = World::new();
    world.pc.add(program);
    let record = UninstallRecord {
        install_location: some(r"C:\Program Files\Maker"),
        icon: some(program),
        ..record()
    };
    let entry = made_by("Maker Inc.", app("Super App", program));
    let (_, left) = world.run(&entry, &recorded(&[record]));
    assert!(!has_folder(&left));
}

#[test]
fn a_folder_only_the_program_points_to_is_named_but_not_ticked() {
    let mut world = World::new();
    let nothing = PcFacts::default();
    let (_, left) = world.run(&super_app(), &nothing);
    assert!(!folder(&left).unwrap().is_ticked);
    let suite = r"C:\Program Files\Big Suite\super.exe";
    world.pc.add(suite);
    assert!(folder(&world.run(&app("Super App", suite), &nothing).1).is_none());
}

#[test]
fn folders_that_may_hold_work_are_not_ticked() {
    let mut world = World::new();
    world.pc.add(r"C:\Program Files\Super App\Saves\1.sav");
    let (_, left) = world.run(&super_app(), &recorded(&[record()]));
    let item = folder(&left).unwrap();
    assert!(!item.is_ticked && item.may_hold_user_data);

    let roaming = r"C:\Users\me\AppData\Roaming\Super App\super.exe";
    world.pc.add(roaming);
    let record = UninstallRecord {
        install_location: some(r"C:\Users\me\AppData\Roaming\Super App"),
        icon: some(roaming),
        ..record()
    };
    let (_, left) = world.run(&app("Super App", roaming), &recorded(&[record]));
    assert!(!folder(&left).unwrap().is_ticked);
}

#[test]
fn data_another_app_could_own_is_not_listed() {
    let other = r"C:\Program Files\Other\Super App.exe";
    let mut world = World::new();
    world.pc.add(format!(r"{ROAMING}\Super App\x"));
    world.pc.add(other);
    let entry = known_by(LNK_2, made_by("Else", app("Super-App", other)));
    let facts = PcFacts {
        entries: vec![entry],
        ..recorded(&[record()])
    };
    let (_, left) = world.run(&super_app(), &facts);
    assert!(find(&left, LeftoverKind::DataFolder).is_none());
}

#[test]
fn links_in_place_of_folders_are_not_followed() {
    let mut world = World::new();
    let data = format!(r"{ROAMING}\Super App");
    world.pc.add(format!(r"{data}\x"));
    world.pc.links = vec![SUPER.into(), data];
    let (_, left) = world.run(&super_app(), &recorded(&[record()]));
    assert!(!has_folder(&left));
}

// ---- Special kinds of apps ----------------------------------------------------------------------

#[test]
fn a_loose_program_is_only_its_file() {
    let (tool, desk) = (r"D:\Stuff\Tools\tool.exe", r"C:\Users\me\Desktop\tool.exe");
    let mut world = World::new();
    for path in [tool, desk, r"D:\Stuff\Tools\thesis.docx"] {
        world.pc.add(path);
    }
    for (source, path, is_ticked) in [(Source::Manual, tool, true), (Source::Desktop, desk, false)]
    {
        let entry = from(source, app("Tool", path));
        let (_, left) = world.run(&entry, &PcFacts::default());
        let expected = Leftover {
            is_ticked,
            ..Leftover::new(LeftoverKind::ProgramFile, path)
        };
        assert_eq!(left.items, [expected]);
    }
}

#[test]
fn a_web_app_never_takes_its_browser_along() {
    let browser = r"C:\Program Files\Browser\browser.exe";
    let link = r"C:\Users\me\Desktop\Page.lnk";
    let own = format!(r"{USER}\Uninstall\page");
    let mut world = World::new();
    world.pc.add(browser);
    let page = known_by(link, started_with(WEB_APP, app("Page", browser)));
    let entry = known_by(LNK, made_by("Browser Inc", app("Browser", browser)));
    let uninstall = format!("\"{browser}\" --uninstall-app-id=abcdefghijklmnopabcdefghijklmnop");
    let browsers = UninstallRecord {
        uninstall_string: Some(format!("\"{browser}\" --uninstall")),
        icon: some(browser),
        ..other_record("Browser", r"C:\Program Files\Browser")
    };
    let pages = UninstallRecord {
        key: own.clone(),
        name: some("Page"),
        uninstall_string: Some(uninstall),
        icon: some(browser),
        ..Default::default()
    };
    let page_shortcut = ShortcutFact {
        arguments: some(WEB_APP),
        ..shortcut(link, browser)
    };
    let facts = PcFacts {
        entries: vec![entry.clone()],
        shortcuts: vec![shortcut(LNK, browser), page_shortcut],
        run_entries: vec![run_entry("Browser", browser)],
        ..recorded(&[browsers, pages])
    };
    let (plan, left) = world.run(&page, &facts);
    assert_eq!(plan.records.len(), 1);
    assert_eq!(plan.records[0].key, own);
    assert_eq!(paths(&left), [link, &own]);

    // And the browser is not taken from under the web app.
    let facts = PcFacts {
        entries: vec![page],
        ..facts
    };
    let (_, left) = world.run(&entry, &facts);
    assert!(!has_folder(&left) && !has_ticked(&left));
    assert!(!paths(&left).contains(&link) && !paths(&left).contains(&own.as_str()));
}

#[test]
fn a_steam_game_goes_through_steam_and_keeps_its_folder_unticked() {
    let game = r"D:\SteamLibrary\steamapps\common\Game";
    let mut world = World::new();
    world.pc.add(format!(r"{game}\game.exe"));
    let at = |location: &str| AppEntry {
        target_path: None,
        kind: EntryKind::Game,
        keys: texts(&["steam:440"]),
        install_location: some(location),
        ..app("Game", "x")
    };
    let facts = PcFacts {
        shortcuts: vec![
            shortcut(LNK, "steam://rungameid/440"),
            shortcut(LNK_2, "steam://rungameid/441"),
        ],
        ..Default::default()
    };
    let (plan, left) = world.run(&at(game), &facts);
    let command = Command::address("steam://uninstall/440");
    assert_eq!(plan.command, Some(command));
    assert_eq!(paths(&left), [game, LNK]);
    assert!(!has_ticked(&left));
    let library = at(r"D:\SteamLibrary\steamapps\common");
    assert!(!has_folder(&world.run(&library, &PcFacts::default()).1));
}

#[test]
fn entries_of_the_same_program_are_named() {
    let second = r"C:\Program Files\Super App\editor.exe";
    let mut world = World::new();
    world.pc.add(second);
    let editor = known_by(LNK_2, made_by("Maker Inc.", app("Super Editor", second)));
    let facts = PcFacts {
        entries: vec![editor],
        ..recorded(&[record()])
    };
    let (plan, left) = world.run(&super_app(), &facts);
    assert_eq!(plan.together, ["Super Editor"]);
    assert!(folder(&left).unwrap().is_ticked);
}

#[test]
fn store_apps_have_no_leftovers_step() {
    let family = "SpotifyAB.SpotifyMusic_zpdnekdrzrea0";
    let (plan, left) = World::new().run(&packaged("Spotify", family), &PcFacts::default());
    assert_eq!(plan.package_family.as_deref(), Some(family));
    assert!(left.items.is_empty());
}

// ---- A game that its launcher starts ------------------------------------------------------------

#[test]
fn a_game_started_by_a_launcher_does_not_take_the_launcher_along() {
    let client = r"C:\Riot Games\Riot Client\RiotClientServices.exe";
    let arguments = "--launch-product=valorant --launch-patchline=live";
    let riot = |entry| made_by("Riot Games, Inc", entry);
    let launcher = known_by(LNK_2, riot(app("Riot Client", client)));
    let game = known_by(LNK, started_with(arguments, riot(app("VALORANT", client))));
    let riot_record = |name, folder, product: &str, icon| UninstallRecord {
        publisher: some("Riot Games, Inc"),
        uninstall_string: Some(format!("\"{client}\" --uninstall-product={product}")),
        icon: some(icon),
        ..other_record(name, folder)
    };
    let of_client = riot_record(
        "Riot Client",
        r"C:\Riot Games\Riot Client",
        "Riot_Client",
        client,
    );
    let of_game = riot_record(
        "VALORANT",
        r"C:\Riot Games\VALORANT\live",
        "valorant",
        r"C:\ProgramData\Riot Games\valorant.ico",
    );
    let mut world = World::empty();
    world.pc.add(client);
    world.pc.add(r"C:\Riot Games\VALORANT\live\VALORANT.exe");
    let game_shortcut = ShortcutFact {
        arguments: some(arguments),
        ..shortcut(LNK, client)
    };
    let shortcuts = vec![game_shortcut, shortcut(LNK_2, client)];
    let facts = |beside: &AppEntry, records: &[&UninstallRecord]| PcFacts {
        entries: vec![beside.clone()],
        records: records.iter().map(|&r| r.clone()).collect(),
        shortcuts: shortcuts.clone(),
        ..Default::default()
    };

    let (plan, left) = world.run(&game, &facts(&launcher, &[&of_client, &of_game]));
    let command = plan.command.unwrap();
    assert_eq!(
        command.arguments.as_deref(),
        Some("--uninstall-product=valorant")
    );
    assert_eq!(paths(&left), [LNK, &of_game.key]);

    // Without a record of its own there is nothing to run, least of all the launcher's uninstaller.
    let (plan, left) = world.run(&game, &facts(&launcher, &[&of_client]));
    assert_eq!(plan.command, None);
    assert_eq!(paths(&left), [LNK]);

    // And the launcher stays as long as the game needs it.
    let (_, left) = world.run(&launcher, &facts(&game, &[&of_client, &of_game]));
    assert!(folder(&left).is_none());
}

#[test]
fn an_add_on_with_the_picture_of_the_program_is_not_its_uninstaller() {
    let mut world = World::new();
    world.pc.add(r"C:\Program Files\Filter Pack\filter.dll");
    world.pc.add(r"C:\Program Files\Filter Pack\unins000.exe");
    let add_on = UninstallRecord {
        uninstall_string: quoted(r"C:\Program Files\Filter Pack\unins000.exe"),
        icon: some(EXE),
        ..other_record("Filter Pack for Super App", r"C:\Program Files\Filter Pack")
    };
    let plan = world.plan(&app("Super App", EXE), &recorded(&[add_on]));
    assert_eq!(plan.command, None);
    assert!(plan.records.is_empty());
}

#[test]
fn arguments_alone_do_not_make_an_app_a_guest() {
    let entry = started_with("--from-menu", app("Super App", EXE));
    let facts = recorded(&[other_record("Super App", SUPER)]);
    assert!(folder(&World::new().run(&entry, &facts).1).is_some());
}

// ---- Work of the user inside the program folder -------------------------------------------------

#[test]
fn a_program_folder_with_work_in_it_is_never_ticked() {
    for (place, program, inside) in [
        (
            r"C:\Program Files\PostgreSQL\16",
            r"bin\postgres.exe",
            r"data\base",
        ),
        (
            r"C:\Program Files\Microsoft SQL Server\MSSQL16",
            r"MSSQL\Binn\sqlservr.exe",
            r"MSSQL\DATA\x",
        ),
        (
            r"C:\Users\me\AppData\Local\Programs\Code App",
            "code.exe",
            r"data\user-data",
        ),
        (
            r"C:\Program Files (x86)\Game Launcher",
            "launcher.exe",
            r"games\Big Game\x",
        ),
        (
            r"C:\Program Files\Paint App",
            "paint.exe",
            r"app\My Projects\x",
        ),
        (
            r"C:\Program Files\Machines",
            "vm.exe",
            r"Virtual Machines\x",
        ),
    ] {
        let mut world = World::empty();
        let program = format!(r"{place}\{program}");
        world.pc.add(&program);
        world.pc.add(format!(r"{place}\{inside}"));
        let entry = app(place.rsplit('\\').next().unwrap(), &program);
        let (_, left) = world.run(&entry, &recorded(&[other_record("App", place)]));
        let is_careful = |i: &Leftover| !i.is_ticked && i.may_hold_user_data;
        assert!(folder(&left).is_none_or(is_careful), "{place}");
    }
}

// ---- Folders for many programs ------------------------------------------------------------------

#[test]
fn a_folder_for_many_programs_is_not_offered() {
    for place in [
        r"D:\Stuff\Tools",
        r"D:\Meine Sachen\Werkzeuge",
        r"D:\Backup\2019",
        r"C:\Program Files\Tools",
        r"C:\Program Files\Adobe",
        r"C:\Program Files\Apps",
        r"C:\Users\me\AppData\Local\bin",
        r"C:\Users\me\AppData\Local\Programs\Portable Apps",
        r"C:\ProgramData\chocolatey",
    ] {
        let mut world = World::empty();
        let program = format!(r"{place}\super.exe");
        world.pc.add(&program);
        let given = UninstallRecord {
            uninstall_string: quoted(&format!(r"{place}\unins000.exe")),
            icon: some(&program),
            ..other_record("Super App", place)
        };
        let not_given = UninstallRecord {
            install_location: None,
            ..given.clone()
        };
        for record in [given, not_given] {
            let (_, left) = world.run(&app("Super App", &program), &recorded(&[record]));
            assert!(folder(&left).is_none(), "{place}");
        }
    }
}

#[test]
fn a_program_with_a_common_name_does_not_own_a_common_folder() {
    for (place, program) in [
        (r"D:\Stuff\Tools", "tool"),
        (r"D:\Stuff\Games", "game"),
        (r"D:\Stuff\Programs 2", "program"),
        (r"C:\Program Files\Tools", "tool"),
    ] {
        let mut world = World::empty();
        let program = format!(r"{place}\{program}.exe");
        world.pc.add(&program);
        let facts = recorded(&[other_record("Super App", place)]);
        let (_, left) = world.run(&app("Super App", &program), &facts);
        assert!(folder(&left).is_none(), "{place}");
    }
}

#[test]
fn a_folder_of_its_own_on_another_drive_is_offered_unticked() {
    for place in [
        r"D:\Stuff\Super App",
        r"D:\Stuff\Super",
        r"D:\Stuff\Super App\2.1",
        r"G:\Games\super",
    ] {
        let mut world = World::empty();
        world.pc.fixed_drives = "CDG".into();
        let program = format!(r"{place}\super.exe");
        world.pc.add(&program);
        let facts = recorded(&[other_record("Super App", place)]);
        let (_, left) = world.run(&app("Super App", &program), &facts);
        assert!(!folder(&left).unwrap().is_ticked, "{place}");
    }
}

// ---- Single files -------------------------------------------------------------------------------

#[test]
fn only_a_program_is_ticked_not_a_script_or_document() {
    for file in [
        r"D:\Work\nightly.bat",
        r"D:\Work\thesis.docx",
        r"D:\Work\tool.py",
    ] {
        let mut world = World::empty();
        world.pc.add(file);
        let entry = from(Source::Manual, app("Thing", file));
        assert!(!has_ticked(&world.run(&entry, &PcFacts::default()).1));
    }
}

#[test]
fn a_loose_program_that_others_run_on_stays() {
    let (python, browser) = (r"D:\Stuff\py\python.exe", r"D:\Stuff\browser.exe");
    let mut world = World::empty();
    world.pc.add(python);
    world.pc.add(browser);
    let manual = |entry| from(Source::Manual, entry);
    let script = manual(started_with("script.py", app("My Script", python)));
    let (_, left) = world.run(&script, &PcFacts::default());
    assert!(find(&left, LeftoverKind::ProgramFile).is_none());

    let page = known_by(LNK_2, started_with(WEB_APP, app("Page", browser)));
    let facts = PcFacts {
        entries: vec![page],
        ..Default::default()
    };
    let (_, left) = world.run(&manual(app("Browser", browser)), &facts);
    assert!(find(&left, LeftoverKind::ProgramFile).is_none());
    assert_eq!(left.notes, [Note::StartsOthers(browser.into())]);
}

// ---- A drive that is not connected --------------------------------------------------------------

#[test]
fn a_program_on_a_missing_drive_is_not_gone() {
    let (place, program) = (r"X:\Games\Super App", r"X:\Games\Super App\super.exe");
    let record = UninstallRecord {
        icon: some(program),
        ..other_record("Super App", place)
    };
    let facts = PcFacts {
        shortcuts: vec![shortcut(LNK, program)],
        run_entries: vec![run_entry("Super", program)],
        ..recorded(&[record])
    };
    let entry = known_by(LNK, app("Super App", program));
    let (_, left) = World::empty().run(&entry, &facts);
    assert!(!has_ticked(&left));
    assert!(notes(&left).contains("X:"));
}

// ---- Apps that lie in the folder of another one --------------------------------------------------

const SUITE: &str = r"C:\Program Files\Moonlight Suite";
const AURORA: &str = r"C:\Program Files\Moonlight Suite\Aurora.exe";
const BOREALIS: &str = r"C:\Program Files\Moonlight Suite\Borealis\Borealis.exe";
const UNWISE: &str = r"C:\Program Files\Moonlight Suite\Borealis\unwise.exe";

/// Aurora lies directly in the folder of the suite, Borealis in one below it.
fn suite() -> (World, AppEntry, AppEntry) {
    let mut world = World::empty();
    for path in [AURORA, BOREALIS, UNWISE] {
        world.pc.add(path);
    }
    let aurora = made_by("Aurora Team", app("Aurora", AURORA));
    let borealis = made_by("Borealis Ltd", app("Borealis", BOREALIS));
    (world, aurora, borealis)
}

#[test]
fn the_uninstaller_of_an_app_further_down_is_not_this_apps() {
    let (world, aurora, borealis) = suite();
    let theirs = UninstallRecord {
        icon: some(BOREALIS),
        uninstall_string: quoted(UNWISE),
        install_location: None,
        ..other_record("Borealis", "")
    };
    let facts = PcFacts {
        entries: vec![borealis.clone()],
        ..recorded(&[theirs])
    };
    let (plan, left) = world.run(&aurora, &facts);
    assert_eq!(plan.command, None);
    assert!(plan.records.is_empty() && plan.together.is_empty());
    assert!(!has_folder(&left) && !has_ticked(&left), "{left:?}");
    // Unless somebody has forbidden it, for whatever part.
    let mut forbidden = facts.clone();
    forbidden.records[0].no_remove = true;
    let refusal = world.plan(&aurora, &forbidden).refusal;
    assert_eq!(refusal, Some(Refusal::ForbiddenByMaker));
    // It still is that of the app it belongs to.
    let facts = PcFacts {
        entries: vec![aurora],
        ..facts
    };
    assert_eq!(
        world.plan(&borealis, &facts).command.unwrap().target,
        UNWISE
    );
}

#[test]
fn a_folder_is_shared_however_the_other_uninstaller_is_written() {
    let (mut world, _, _) = suite();
    let moonlight = app("Moonlight", AURORA);
    let short = r"C:\PROGRA~1\MOONLI~1";
    world.pc.long = vec![(short.into(), SUITE.into())];
    let own = UninstallRecord {
        icon: some(AURORA),
        ..other_record("Moonlight", SUITE)
    };
    assert!(has_folder(
        &world
            .run(&moonlight, &recorded(std::slice::from_ref(&own)))
            .1
    ));
    for command in [UNWISE.to_owned(), format!(r"{short}\Borealis\unwise.exe")] {
        let theirs = UninstallRecord {
            uninstall_string: some(command),
            install_location: None,
            ..other_record("Borealis", "")
        };
        let (_, left) = world.run(&moonlight, &recorded(&[own.clone(), theirs]));
        assert!(!has_folder(&left) && !has_ticked(&left), "{left:?}");
        assert!(
            notes(&left).contains("other programs use that folder too"),
            "{left:?}"
        );
    }
}

#[test]
fn a_program_that_is_part_of_an_installation_is_no_loose_file() {
    let program = r"C:\msys64\ucrt64\bin\gimp.exe";
    let mut world = World::empty();
    world.pc.add(program);
    let gimp = from(Source::Desktop, app("GIMP", program));
    let whole = |location| recorded(&[other_record("MSYS2", location)]);
    let (plan, left) = world.run(&gimp, &whole(r"C:\msys64"));
    assert!(plan.is_loose && left.items.is_empty(), "{left:?}");
    assert!(notes(&left).contains("other programs use that folder too"));
    // A record that claims a whole drive says nothing.
    let (_, left) = world.run(&gimp, &whole(r"C:\"));
    assert!(find(&left, LeftoverKind::ProgramFile).unwrap().is_ticked);
}

#[test]
fn a_folder_is_never_offered_as_a_program() {
    let mut world = World::empty();
    let work = r"C:\Users\me\Documents\Thesis v1.2";
    world.pc.add(format!(r"{work}\chapter1.docx"));
    let (plan, left) = world.run(&from(Source::Desktop, app("Thesis", work)), &recorded(&[]));
    assert!(plan.is_loose && left.items.is_empty(), "{left:?}");
    let item = Leftover::new(LeftoverKind::ProgramFile, work);
    assert_eq!(
        world.planner().refuse_now(&item, &plan),
        Some(Reason::Unclear)
    );
}

#[test]
fn a_folder_that_cannot_be_listed_may_hold_work() {
    let mut world = World::new();
    let ticked = |world: &World| {
        let (_, left) = world.run(&super_app(), &recorded(&[record()]));
        folder(&left).unwrap().is_ticked
    };
    assert!(ticked(&world));
    world.pc.closed = vec![SUPER.into()];
    assert!(!ticked(&world));
}

/// One long text in the registry, or many apps, must not make every uninstall wait.
#[test]
fn crowded_pcs_are_answered_quickly() {
    let mut world = World::new();
    let number = |i: usize| format!(r"C:\Program Files\App {i}");
    let entries = (0..500).map(|i| app(&format!("App {i}"), &format!(r"{}\app.exe", number(i))));
    let records = (0..800).map(|i| UninstallRecord {
        uninstall_string: quoted(&format!(r"{}\unins000.exe", number(i))),
        ..other_record(&format!("App {i}"), &number(i))
    });
    let endless = UninstallRecord {
        uninstall_string: some("a.exe ".repeat(200_000)),
        ..other_record("Endless", "")
    };
    let facts = PcFacts {
        entries: entries.collect(),
        ..recorded(&records.chain([record(), endless]).collect::<Vec<_>>())
    };
    world.pc.add(UNINSTALLER);
    let start = std::time::Instant::now();
    let plan = world.plan(&super_app(), &facts);
    assert_eq!(plan.records.len(), 1);
    // Far more than it needs, even here, where nothing is optimised.
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}
