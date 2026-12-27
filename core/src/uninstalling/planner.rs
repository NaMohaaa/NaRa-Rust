use super::command::{is_same, product_code, program_of};
use super::own_names::{is_telling, of_vendors, telling};
use super::path_guard::{self, Reason, canonical};
use super::registry_guard;
use super::{
    Command, FolderNote, Leftover, LeftoverKind, Leftovers, Note, OtherApp, PcFacts, PcView, Plan,
    ProtectedPlaces, Refusal, RegistryPlaces, ShortcutFact, UninstallRecord,
};
use crate::chars::{
    contains_ignoring_case, is_blank, length, same_ignoring_case, starts_ignoring_case, upper,
};
use crate::discovery::{
    NameKey, extension, file_name, file_stem, fold, folder, is_hosted_app, is_structural_folder,
    is_under, is_windows_path, meaningful_arguments, normalize, product_folder, same_path,
    same_publisher, uri_key, web_app_id,
};
use crate::library::query::{NameOrder, is_nara};
use crate::library::rules::unique_by;
use crate::model::{AppEntry, EntryKind, Source};
use crate::own_name;
use crate::pattern::Pattern;
use std::cmp::Ordering;
use std::collections::HashSet;

#[rustfmt::skip]
const SCRIPT_HOSTS: [&str; 22] = [
    "python", "pythonw", "py", "pyw", "java", "javaw", "node", "ruby", "perl", "electron", "wscript",
    "cscript", "powershell", "pwsh", "cmd", "conhost", "mshta", "rundll32", "autohotkey", "dosbox", "scummvm",
    "retroarch",
];

/// Found in program folders of apps that keep the user's work next to the program: databases ("PostgreSQL\\16\\data"), portable
/// editions, launchers that install games into their own folder, virtual machines.
#[rustfmt::skip]
const USER_DATA_FOLDERS: [&str; 40] = [
    "userdata", "users", "saves", "save", "savegames", "savedgames", "saved", "profiles", "profile",
    "projects", "memcards", "sstates", "documents", "mydocuments", "backups", "backup", "worlds", "roms",
    "screenshots", "recordings", "videos", "mods", "portableconfig", "data", "database", "databases", "games",
    "virtualmachines", "vms", "workspace", "workspaces", "myprojects", "myfiles", "captures", "capture",
    "output", "downloads", "library", "www", "htdocs",
];

/// More folders than this are too many to look through.
const MOST_FOLDERS: usize = 3000;

/// Whether the menu should offer it at all. Quick, and without a promise that anything will be found.
pub fn is_offered(entry: &AppEntry) -> bool {
    if is_nara(entry) || entry.kind.is_helper() || entry.kind == EntryKind::SystemTool {
        return false;
    }
    let target = entry.target_path.as_deref();
    // Another copy of NaRa would take the data of this one along.
    if target.is_some_and(|file| own_name::is_ours(file, entry.publisher.as_deref())) {
        return false;
    }
    if let Some(family) = &entry.package_family_name {
        return !is_windows_package(family);
    }
    steam_id(entry).is_some()
        || target.and_then(canonical).is_some_and(|program| {
            !is_windows_path(&program) && !contains_ignoring_case(&program, r"\WindowsApps\")
        })
}

/// Packages Windows needs or cannot get back by itself, such as the Store and Settings.
pub fn is_windows_package(family_name: &str) -> bool {
    WINDOWS_PACKAGE.is_match(family_name)
}

/// Decides what belongs to an app and to nothing else. Pure: it is told what is on the PC and only answers. Wherever evidence is
/// missing or points two ways, the answer is to leave the thing alone.
#[derive(Clone, Copy)]
pub struct Planner<'a> {
    pub places: &'a ProtectedPlaces,
    pub registry: &'a RegistryPlaces,
    pub pc: &'a dyn PcView,
    pub system_folder: &'a str,
    /// How names are sorted for the user.
    pub names: NameOrder<'a>,
}

/// The app that is looked at, with what is asked about it again and again.
struct Subject<'a> {
    entry: &'a AppEntry,
    program: Option<&'a str>,
    /// The folder of the product that the program belongs to.
    product: Option<String>,
    steam: Option<&'a str>,
}

impl<'a> Subject<'a> {
    fn new(entry: &'a AppEntry, program: Option<&'a str>) -> Self {
        Self {
            entry,
            program,
            product: program.and_then(product),
            steam: steam_id(entry),
        }
    }

    fn has_origin(&self, path: &str) -> bool {
        let mut origins = self.entry.origin_paths.iter();
        origins.any(|o| same_ignoring_case(o, path))
    }

    fn is_namesake(&self, record: &UninstallRecord) -> bool {
        let base = |name| NameKey::of(name).base;
        let name = record.name.as_deref();
        name.is_some_and(|name| base(name) == base(&self.entry.name))
    }
}

/// What a record that points into the folder of an app is about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum About {
    It,
    /// An app that lies further down in the same folder. It still counts when its maker forbids something.
    Another,
}

/// What a record of an installer or the path of the program says about the folder.
#[derive(Default)]
struct OwnFolder {
    folder: Option<String>,
    is_confirmed: bool,
    note: Option<FolderNote>,
}

impl OwnFolder {
    fn is(folder: String, is_confirmed: bool) -> Self {
        Self {
            folder: Some(folder),
            is_confirmed,
            note: None,
        }
    }

    fn is_not(note: FolderNote) -> Self {
        Self {
            note: Some(note),
            ..Self::default()
        }
    }
}

impl Planner<'_> {
    pub fn plan(&self, entry: &AppEntry, name: &str, facts: &PcFacts) -> Plan {
        let plan = Plan::new(name, entry.clone());
        let refused = |refusal| Plan {
            refusal: Some(refusal),
            ..plan.clone()
        };
        if !is_offered(entry) {
            return refused(Refusal::PartOfWindows);
        }
        if let Some(family) = &entry.package_family_name {
            let is_part = |e: &&AppEntry| {
                e.id != entry.id
                    && e.package_family_name
                        .as_ref()
                        .is_some_and(|f| same_ignoring_case(f, family))
            };
            let together = self.names_of(facts.entries.iter().filter(is_part), name);
            return Plan {
                package_family: Some(family.clone()),
                together,
                ..plan
            };
        }

        let program = self.plain(entry.target_path.as_deref());
        let is_windows = |program: &String| path_guard::is_windows(program, self.places);
        if program.as_ref().is_some_and(is_windows) {
            return refused(Refusal::PartOfWindows);
        }
        let app = Subject::new(entry, program.as_deref());
        if app.program.is_none() && app.steam.is_none() {
            return refused(Refusal::UnclearLocation);
        }

        let matches = self.matching(&app, facts, facts.records.iter());
        let is_all_hidden = !matches.is_empty() && matches.iter().all(|(r, _)| r.is_hidden);
        if matches.iter().any(|(r, _)| r.no_remove) || is_all_hidden {
            return refused(Refusal::ForbiddenByMaker);
        }
        let visible = matches
            .iter()
            .filter(|(r, about)| !r.is_hidden && *about == About::It);
        let visible: Vec<_> = visible.map(|(r, _)| *r).collect();
        // Several records are fine only when they are the same uninstaller, registered again by an update.
        let is_one = visible.iter().all(|r| is_same_command(r, visible[0]));
        let records = if is_one { &visible[..] } else { &[] };

        let is_hosted = self.is_guest(&app, facts);
        let is_loose = !is_hosted
            && app.steam.is_none()
            && matches.is_empty()
            && (is_hand_placed(entry) || !self.is_in_a_root(app.program));
        let exists = |path: &str| self.pc.exists(path);
        let command = records.iter().find_map(|r| {
            Command::parse(r.uninstall_string.as_deref()?, self.system_folder, &exists)
        });
        let through_steam = || {
            let steam = app.steam?;
            Some(Command::address(format!("steam://uninstall/{steam}")))
        };

        let publishers = records.iter().map(|r| r.publisher.as_deref());
        let publishers: Vec<_> = publishers
            .chain([entry.publisher.as_deref()])
            .flatten()
            .collect();
        let own_names = records.iter().filter_map(|r| r.name.as_deref());
        let own_names: Vec<_> = own_names.chain([entry.name.as_str()]).collect();
        let own = if is_hosted || is_loose {
            OwnFolder::default()
        } else {
            self.own_folder(&app, records, &publishers, &own_names)
        };

        let companions: Vec<_> = facts
            .entries
            .iter()
            .filter(|e| e.id != entry.id && self.is_companion(e, &app, is_hosted, records, facts))
            .collect();
        let product = own.folder.as_deref().or(app.product.as_deref());
        let (names, vendors) = if is_hosted {
            Default::default()
        } else {
            let folders = product.into_iter().flat_map(folder_names);
            let names = own_names.iter().copied().chain(folders);
            let vendor = product
                .filter(|_| !is_loose)
                .and_then(|p| self.vendor_folder(p));
            (
                telling(names.chain(app.program.map(file_stem))),
                of_vendors(publishers.iter().copied().chain(vendor)),
            )
        };
        let has_no_equal = records.is_empty() && app.steam.is_none() && !is_hosted;
        let namesake = has_no_equal
            .then(|| namesake(&app, &visible, facts))
            .flatten();
        Plan {
            command: command.or_else(through_steam),
            is_web_app: is_hosted && web_app_id(entry.arguments.as_deref()).is_some(),
            is_game: app.steam.is_some() || entry.kind == EntryKind::Game,
            others: self.others(entry, &companions, records, facts),
            together: self.names_of(companions.into_iter(), name),
            namesake: namesake.and_then(|r| r.name.clone()),
            records: records.iter().map(|&r| r.clone()).collect(),
            folder: own.folder.clone(),
            is_folder_confirmed: own.is_confirmed,
            folder_note: own.note.clone(),
            is_loose,
            is_hosted,
            names,
            vendors,
            program: program.clone(),
            ..plan
        }
    }

    /// The records that point at the program of this app or into its folder. A similar name proves nothing.
    fn matching<'f>(
        &self,
        app: &Subject,
        facts: &PcFacts,
        among: impl Iterator<Item = &'f UninstallRecord> + Clone,
    ) -> Vec<(&'f UninstallRecord, About)> {
        let those = |is_about: &dyn Fn(&UninstallRecord) -> bool| {
            let those = among.clone().filter(|r| is_about(r));
            those.map(|r| (r, About::It)).collect()
        };
        if let Some(steam) = app.steam {
            let key = format!("Steam App {steam}");
            return those(&|r| same_ignoring_case(r.key_name(), &key));
        }
        if let Some(web_app) = web_app_id(app.entry.arguments.as_deref()) {
            return those(&|r| {
                web_app_id(r.uninstall_string.as_deref()).as_ref() == Some(&web_app)
            });
        }
        let Some(program) = app.program.filter(|p| !is_hosted(app.entry, Some(p))) else {
            return Vec::new();
        };
        // A launcher uninstalls its games itself: "RiotClientServices.exe --uninstall-product=valorant".
        if self.is_guest(app, facts) {
            return those(&|r| {
                let launcher = r.uninstall_string.as_deref().and_then(program_of);
                app.is_namesake(r)
                    && self
                        .plain(launcher.as_deref())
                        .is_some_and(|launcher| same_path(&launcher, program))
            });
        }
        let shortcuts = facts.shortcuts.iter().filter(|s| app.has_origin(&s.path));
        let products: HashSet<_> = shortcuts
            .filter_map(|s| s.product_code.as_deref().map(upper))
            .collect();
        let about = |r| Some((r, self.about(r, app, program, &products, facts)?));
        among.filter_map(about).collect()
    }

    /// `None`: it has nothing to do with the app.
    fn about(
        &self,
        r: &UninstallRecord,
        app: &Subject,
        program: &str,
        products: &HashSet<String>,
        facts: &PcFacts,
    ) -> Option<About> {
        let uninstall = r.uninstall_string.as_deref();
        // Games and web apps are uninstalled through the program that hosts them, which is not what they are.
        if starts_ignoring_case(r.key_name(), "Steam App ") || web_app_id(uninstall).is_some() {
            return None;
        }
        if products.contains(&upper(r.key_name()))
            || uninstall
                .and_then(product_code)
                .is_some_and(|code| products.contains(&code))
        {
            return Some(About::It);
        }
        let product = app.product.as_deref();
        let location = self.plain(r.install_location.as_deref());
        let location = location.as_deref();
        let holder = location.filter(|l| is_under(program, l));
        let other_place = location.filter(|l| holder.is_none() && self.pc.exists(l));
        // An add-on for the program likes to show its picture too, but says that it is somewhere else.
        let is_elsewhere = other_place.is_some_and(|l| !product.is_some_and(|p| is_under(l, p)));
        let icon = self.plain(r.icon.as_deref());
        if !is_elsewhere && icon.as_ref().is_some_and(|icon| same_path(icon, program)) {
            return Some(About::It);
        }
        if holder.is_some() && app.has_origin(&r.key) {
            return Some(About::It);
        }
        let product = product?;
        let names = || {
            [Some(app.entry.name.as_str()), r.name.as_deref()]
                .into_iter()
                .flatten()
        };
        if holder.is_some_and(|l| {
            same_path(l, product) || is_under(l, product) || is_named_like(l, names())
        }) {
            return Some(About::It);
        }
        // Otherwise it says where the app is, and that is somewhere else.
        if other_place.is_some() {
            return None;
        }
        let uninstaller = uninstall.and_then(program_of);
        let uninstaller = uninstaller.map(|p| self.plain(Some(&p)).unwrap_or(p));
        let pointers = [icon, uninstaller].into_iter().flatten();
        let pointers: Vec<_> = pointers.filter(|p| is_under(p, product)).collect();
        if pointers.is_empty() {
            return None;
        }
        let is_its = app.is_namesake(r) || !self.is_of_another(&pointers, product, app, facts);
        Some(if is_its { About::It } else { About::Another })
    }

    /// Whether one of the files is in the folder of another app, which lies in the folder of this one. "Suite\Other\uninstall.exe"
    /// removes Other, and not the program that lies in "Suite".
    fn is_of_another(
        &self,
        files: &[String],
        product_folder: &str,
        app: &Subject,
        facts: &PcFacts,
    ) -> bool {
        let others = facts.entries.iter();
        let mut others = others.filter(|e| e.id != app.entry.id && !e.kind.is_helper());
        others.any(|other| {
            let program = self.plain(other.target_path.as_deref());
            let theirs = program.as_deref().and_then(product);
            theirs.is_some_and(|theirs| {
                is_under(&theirs, product_folder) && files.iter().any(|f| is_under(f, &theirs))
            })
        })
    }

    fn own_folder(
        &self,
        app: &Subject,
        records: &[&UninstallRecord],
        publishers: &[&str],
        names: &[&str],
    ) -> OwnFolder {
        if app.steam.is_some() {
            let recorded = records.first().and_then(|r| r.install_location.as_deref());
            let game = self
                .plain(app.entry.install_location.as_deref())
                .or_else(|| self.plain(recorded));
            let is_in_library = |game: &String| {
                folder(game).is_some_and(|f| normalize(f).ends_with(r"\steamapps\common"))
            };
            return game
                .filter(is_in_library)
                .map_or_else(OwnFolder::default, |game| {
                    OwnFolder::is(game, !records.is_empty())
                });
        }
        let Some(program) = app.program else {
            return OwnFolder::default();
        };

        let is_vendors = |folder: &str| {
            let name = fold(file_name(folder));
            of_vendors(publishers.iter().copied()).contains(&name) && !is_named(&name, names)
        };
        let mut is_elsewhere = false;
        for record in records {
            let given = record.install_location.as_deref();
            let Some(given) = given.filter(|l| !is_blank(Some(l))) else {
                continue;
            };
            // A record that names a folder like "C:\" or "%ProgramFiles%" is broken, and then nothing else in it is good enough to
            // guess from.
            let location = self.plain(Some(given)).filter(|location| {
                let refusal = path_guard::refuse_gone_folder(location, self.places, self.pc);
                matches!(
                    refusal,
                    None | Some(Reason::Drive | Reason::TooHigh | Reason::Link)
                )
            });
            let Some(location) = location else {
                return OwnFolder::is_not(FolderNote::NotOfItsOwn(given.to_owned()));
            };
            if is_vendors(&location) {
                return OwnFolder::is_not(FolderNote::OfItsMaker(location));
            }
            if is_under(program, &location) {
                return if self.is_its_own(&location, program, names) {
                    OwnFolder::is(location, true)
                } else {
                    OwnFolder::is_not(FolderNote::Unproven(location))
                };
            }
            is_elsewhere = true;
        }

        let Some(product) = app.product.clone() else {
            return OwnFolder::default();
        };
        if is_vendors(&product) {
            return OwnFolder::is_not(FolderNote::OfItsMaker(product));
        }
        let points_inside = |r: &&UninstallRecord| {
            let uninstaller = r.uninstall_string.as_deref().and_then(program_of);
            [r.icon.as_deref(), uninstaller.as_deref()]
                .into_iter()
                .any(|p| self.plain(p).is_some_and(|file| is_under(&file, &product)))
        };
        let is_confirmed = !is_elsewhere && records.iter().any(points_inside);
        // Without a record only the name says that the folder is the app's own and not that of a suite or a collection.
        let all_names = || names.iter().copied().chain([file_stem(program)]);
        if !is_confirmed && !is_named_like(&product, all_names())
            || !self.is_its_own(&product, program, names)
        {
            return OwnFolder::is_not(FolderNote::Unproven(product));
        }
        OwnFolder::is(product, is_confirmed)
    }

    /// An installer can be pointed at "D:\Stuff\Tools", where other programs lie loose that no list knows. Only below Program Files
    /// does a folder with an unknown name belong to one program, unless the name is one like "Tools" or "Adobe".
    fn is_its_own(&self, place: &str, program: &str, names: &[&str]) -> bool {
        let is_root = |folder: &str| {
            let mut roots = self.places.program_roots.iter();
            roots.any(|r| same_path(r, folder))
        };
        // "Brave-Browser\Application", but not "Program Files\Apps".
        let parent = folder(place).unwrap_or("");
        let named = if is_structural_folder(file_name(place)) && !is_root(parent) {
            parent
        } else {
            place
        };
        let name = fold(file_name(named));
        let is_name_telling = is_telling(&name);
        // "tool.exe" says nothing about a folder called "Tools", so only telling names count here.
        let own = telling(names.iter().copied().chain([file_stem(program)]));
        let is_like = |own: &String| {
            name.starts_with(own.as_str()) || is_name_telling && own.starts_with(&name)
        };
        own.iter().any(is_like)
            || is_named(&name, names)
            || self.places.program_roots.iter().any(|r| is_under(place, r))
                && (is_name_telling || !is_root(folder(named).unwrap_or("")))
    }

    fn is_companion(
        &self,
        other: &AppEntry,
        app: &Subject,
        is_app_hosted: bool,
        records: &[&UninstallRecord],
        facts: &PcFacts,
    ) -> bool {
        let Some(program) = app
            .program
            .filter(|_| !is_app_hosted && !other.is_packaged())
        else {
            return false;
        };
        let Some(file) = self.plain(other.target_path.as_deref()) else {
            return false;
        };
        if is_hosted(other, Some(&file)) {
            return false;
        }
        if other.kind.is_helper() {
            let product = app.product.as_deref().filter(|_| !records.is_empty());
            return product.is_some_and(|product| is_under(&file, product));
        }
        let theirs = Subject::new(other, Some(&file));
        let own = self.matching(&theirs, facts, records.iter().copied());
        if own.iter().any(|(_, about)| *about == About::It) {
            return true;
        }
        let is_beside = || {
            let folders = folder(&file).zip(folder(program));
            folders.is_some_and(|(theirs, ours)| same_path(theirs, ours))
        };
        let is_together = same_path(&file, program)
            || is_beside()
                && same_publisher(other.publisher.as_deref(), app.entry.publisher.as_deref())
                && !is_hand_placed(other);
        // One with a record of its own is an app of its own. Asked last, because it means looking through all records.
        is_together
            && (records.is_empty()
                || self
                    .matching(&theirs, facts, facts.records.iter())
                    .is_empty())
    }

    fn others(
        &self,
        entry: &AppEntry,
        companions: &[&AppEntry],
        records: &[&UninstallRecord],
        facts: &PcFacts,
    ) -> Vec<OtherApp> {
        let is_other = |e: &&AppEntry| {
            e.id != entry.id
                && !e.kind.is_helper()
                && !companions.iter().any(|c| std::ptr::eq(*c, *e))
        };
        let apps = facts.entries.iter().filter(is_other).map(|e| {
            let file = self.plain(e.target_path.as_deref());
            let product = file.as_deref().and_then(product);
            let program_names = file.as_deref().filter(|f| !is_hosted(e, Some(f)));
            let program_names =
                program_names.map(|f| [file_stem(f), file_name(product.as_deref().unwrap_or(""))]);
            let names = [e.name.as_str()].into_iter();
            let vendor = product.as_deref().and_then(|p| self.vendor_folder(p));
            OtherApp {
                name: e.name.clone(),
                names: telling(names.chain(program_names.into_iter().flatten())),
                vendors: of_vendors(e.publisher.as_deref().into_iter().chain(vendor)),
                origins: e.origin_paths.clone(),
                paths: [file, self.plain(e.install_location.as_deref())]
                    .into_iter()
                    .flatten()
                    .collect(),
            }
        });
        apps.chain(self.other_records(facts, records.iter().copied()))
            .collect()
    }

    fn other_records<'f>(
        &'f self,
        facts: &'f PcFacts,
        own: impl Iterator<Item = &'f UninstallRecord> + Clone,
    ) -> impl Iterator<Item = OtherApp> + 'f {
        let keys: HashSet<_> = own.clone().map(|r| upper(&r.key)).collect();
        let products = own.filter_map(|r| product_code(r.uninstall_string.as_deref()?));
        let products: HashSet<_> = products.collect();
        // Some installers write a second, hidden record with the product code the visible one uninstalls.
        let is_own = move |r: &UninstallRecord| {
            keys.contains(&upper(&r.key)) || r.is_hidden && products.contains(&upper(r.key_name()))
        };
        let others = facts.records.iter().filter(move |r| !is_own(r));
        others.map(|r| {
            let uninstaller = r.uninstall_string.as_deref().and_then(program_of);
            let paths = [
                self.plain(r.install_location.as_deref()),
                self.plain(r.icon.as_deref()),
                uninstaller.map(|p| self.plain(Some(&p)).unwrap_or(p)),
            ];
            OtherApp {
                name: r.name.clone().unwrap_or_else(|| r.key_name().to_owned()),
                paths: paths
                    .into_iter()
                    .flatten()
                    .filter(|p| length(p) > 3)
                    .collect(),
                names: telling(r.name.as_deref()),
                vendors: of_vendors(r.publisher.as_deref()),
                origins: Vec::new(),
            }
        })
    }

    /// What the plan names and this PC still has, with every rule applied to the state of right now. Asked for the list the user
    /// sees, and asked again before anything is removed.
    pub fn leftovers(&self, plan: &Plan, now: &PcFacts) -> Leftovers {
        let mut left = Leftovers::default();
        if plan.refusal.is_some() || plan.package_family.is_some() {
            return left;
        }
        let Leftovers { items, notes } = &mut left;

        // Apps that went together with this one no longer stand in the way.
        let recorded: Vec<_> = self.other_records(now, plan.records.iter()).collect();
        let others: Vec<_> = plan.others.iter().chain(&recorded).collect();
        let taken = others.iter().flat_map(|o| &o.paths);
        let taken = unique_by(taken, |path| upper(path)).filter(|path| self.pc.exists(path));
        let taken: Vec<_> = taken.collect();
        let is_shared = |place: &str| {
            taken
                .iter()
                .any(|t| same_path(t, place) || is_under(t, place))
        };

        notes.extend(plan.folder_note.clone().map(Note::Folder));
        let mut own_folder = None;
        if let Some(folder) = plan.folder.as_deref() {
            let is_there = self.pc.exists(folder);
            let refusal = if is_there {
                path_guard::refuse_install_folder(folder, self.places, self.pc)
                    .or_else(|| is_shared(folder).then_some(Reason::SharedFolder))
            } else {
                path_guard::refuse_gone_folder(folder, self.places, self.pc)
            };
            if let Some(reason) = refusal {
                notes.push(Note::LeftAlone(folder.to_owned(), reason));
            } else {
                own_folder = Some(folder);
            }
            if refusal.is_none() && is_there {
                let holds_data = plan.is_game || self.may_hold_work(folder);
                let is_usual = self
                    .places
                    .program_roots
                    .iter()
                    .any(|r| is_under(folder, r));
                items.push(Leftover {
                    is_ticked: plan.is_folder_confirmed && is_usual && !holds_data,
                    may_hold_user_data: holds_data || !is_usual,
                    ..Leftover::new(LeftoverKind::InstallFolder, folder)
                });
            }
        }
        let loose = plan.program.as_deref().filter(|_| plan.is_loose);
        if let Some(file) = loose.filter(|file| self.pc.exists(file)) {
            // A script or a document may be the user's own work.
            let is_program = extension(file) == ".exe";
            let mut folders = taken
                .iter()
                .filter(|t| length(t) > 3 && !self.places.has(t));
            let is_part = folders.any(|folder| is_under(file, folder));
            let refusal = path_guard::refuse_program_file(file, self.places, self.pc);
            if let Some(reason) = refusal {
                notes.push(Note::LeftAlone(file.to_owned(), reason));
            } else if is_shared(file) {
                notes.push(Note::StartsOthers(file.to_owned()));
            } else if is_part {
                notes.push(Note::LeftAlone(file.to_owned(), Reason::SharedFolder));
            } else {
                let is_usual = || path_guard::refuse(file, self.places, self.pc).is_none();
                items.push(Leftover {
                    is_ticked: is_program && is_usual(),
                    may_hold_user_data: !is_program,
                    ..Leftover::new(LeftoverKind::ProgramFile, file)
                });
            }
        }

        // As long as the program stays, its shortcuts and entries are in use, and Windows needs the record to uninstall it another
        // day. A program on a drive that is not connected is not gone.
        let home = plan.program.as_deref().or(plan.folder.as_deref());
        let is_gone = |home| !self.pc.exists(home) && self.pc.is_on_fixed_drive(home);
        let is_leaving = items.iter().any(|i| i.is_ticked) || home.is_some_and(is_gone);
        let item = |kind, path: &str| Leftover {
            is_ticked: is_leaving,
            ..Leftover::new(kind, path)
        };

        let is_own_file = |path: &str| {
            let own = self.plain(Some(path)).filter(|_| !plan.is_hosted);
            own.is_some_and(|own| {
                !taken.iter().any(|t| same_path(t, &own))
                    && (plan.program.as_ref().is_some_and(|p| same_path(&own, p))
                        || own_folder.is_some_and(|folder| is_under(&own, folder)))
            })
        };
        // A shortcut that other apps are known by is theirs, even if it starts the same program.
        let origins = plan.others.iter().flat_map(|o| &o.origins);
        let origins: HashSet<_> = origins.map(|o| upper(o)).collect();
        for shortcut in &now.shortcuts {
            if !origins.contains(&upper(&shortcut.path))
                && self.is_own_shortcut(shortcut, plan, &is_own_file)
            {
                items.push(item(LeftoverKind::Shortcut, &shortcut.path));
            }
        }

        let add = |items: &mut Vec<Leftover>, item: Leftover| {
            if registry_guard::allows(&item, self.registry)
                && !items.iter().any(|i| i.is_same_thing(&item))
            {
                items.push(item);
            }
        };
        for record in &plan.records {
            let is_it = |r: &UninstallRecord| {
                same_ignoring_case(&r.key, &record.key) && is_same_command(r, record)
            };
            if now.records.iter().any(is_it) {
                add(items, item(LeftoverKind::UninstallRecord, &record.key));
            }
        }
        for path in now.app_paths.iter().filter(|p| is_own_file(&p.program)) {
            add(items, item(LeftoverKind::AppPath, &path.key));
        }
        for run in now.run_entries.iter().filter(|r| is_own_file(&r.program)) {
            let value_name = run.value_name.clone();
            let entry = item(LeftoverKind::RunEntry, &run.key);
            add(
                items,
                Leftover {
                    value_name,
                    ..entry
                },
            );
        }

        // A name another app could go by as well says nothing about whose data it is.
        let is_free = |name: &&String| {
            !others
                .iter()
                .any(|o| o.names.contains(name) || o.vendors.contains(name))
        };
        let names: Vec<_> = plan.names.iter().filter(is_free).cloned().collect();
        if names.is_empty() {
            return left;
        }
        let guessed = plan.program.as_deref().and_then(product);
        let home = plan.folder.as_deref().or(guessed.as_deref());
        // The program itself lives in there, which was decided above, or the other way round.
        let is_home = |data: &str| {
            home.is_some_and(|home| {
                same_path(home, data)
                    || is_under(data, home)
                    || is_under(home, data) && self.pc.exists(home)
            })
        };
        let data = |kind, path: String| Leftover {
            may_hold_user_data: true,
            ..Leftover::new(kind, path)
        };
        for root in &self.places.data_roots {
            let folders = |path: &str| self.pc.folders(path).unwrap_or_default();
            let found = named(folders(root), &names, plan, folders);
            let is_allowed = |path: &String| {
                let vendors = &plan.vendors;
                !is_home(path)
                    && path_guard::refuse_data_folder(path, &names, vendors, self.places, self.pc)
                        .is_none()
                    && !is_shared(path)
            };
            let found = found.into_iter().filter(is_allowed);
            items.extend(found.map(|path| data(LeftoverKind::DataFolder, path)));
        }
        let keys = self.pc.sub_keys(&self.registry.software);
        for key in named(keys, &names, plan, |k| self.pc.sub_keys(k)) {
            add(items, data(LeftoverKind::SoftwareKey, key));
        }
        left
    }

    fn is_own_shortcut(
        &self,
        shortcut: &ShortcutFact,
        plan: &Plan,
        is_own_file: &dyn Fn(&str) -> bool,
    ) -> bool {
        let mut origins = plan.entry.origin_paths.iter();
        let is_origin = origins.any(|o| same_ignoring_case(o, &shortcut.path));
        let Some(target) = shortcut.target.as_deref() else {
            return is_origin
                && shortcut.product_code.as_ref().is_some_and(|code| {
                    plan.records
                        .iter()
                        .any(|r| same_ignoring_case(r.key_name(), code))
                });
        };
        let arguments = shortcut.arguments.as_deref();
        if plan.is_hosted {
            let is_host = plan
                .program
                .as_ref()
                .is_some_and(|host| same_path(target, host));
            let own = plan.entry.arguments.as_deref();
            return is_origin
                && is_host
                && meaningful_arguments(arguments, None) == meaningful_arguments(own, None);
        }
        if steam_id(&plan.entry).is_some_and(|id| uri_key(target) == format!("steam:{id}")) {
            return true;
        }
        // A web app or a script started by this program is somebody's own thing.
        is_own_file(target) && !is_started_by_host(target, arguments, self.plain(Some(target)))
    }

    /// Whether a folder has a name in it, up to three levels down, under which programs keep the user's work. Too many folders to
    /// look through count as a yes, and so do those that cannot be listed.
    fn may_hold_work(&self, folder: &str) -> bool {
        let mut level = vec![folder.to_owned()];
        let mut seen = 0;
        for _ in 0..3 {
            let mut next = Vec::new();
            for folder in &level {
                let Some(inside) = self.pc.folders(folder) else {
                    return true;
                };
                seen += inside.len();
                let is_work = |f: &String| USER_DATA_FOLDERS.contains(&fold(file_name(f)).as_str());
                if seen > MOST_FOLDERS || inside.iter().any(is_work) {
                    return true;
                }
                next.extend(inside);
            }
            level = next;
        }
        false
    }

    /// The last look at one item, immediately before it goes.
    pub fn refuse_now(&self, item: &Leftover, plan: &Plan) -> Option<Reason> {
        let (path, places, pc) = (&item.path, self.places, self.pc);
        match item.kind {
            LeftoverKind::InstallFolder => path_guard::refuse_install_folder(path, places, pc),
            LeftoverKind::DataFolder => {
                path_guard::refuse_data_folder(path, &plan.names, &plan.vendors, places, pc)
            }
            LeftoverKind::ProgramFile => path_guard::refuse_program_file(path, places, pc),
            // Its folder and target were read a moment ago by whoever lists the shortcuts.
            LeftoverKind::Shortcut => None,
            LeftoverKind::UninstallRecord
            | LeftoverKind::AppPath
            | LeftoverKind::RunEntry
            | LeftoverKind::SoftwareKey => {
                (!registry_guard::allows(item, self.registry)).then_some(Reason::Unclear)
            }
        }
    }

    /// The uninstaller is not done, was cancelled or failed: both the record and the program are still there.
    pub fn is_still_installed(&self, plan: &Plan, now: &[UninstallRecord]) -> bool {
        let is_there =
            |own: &UninstallRecord| now.iter().any(|r| same_ignoring_case(&r.key, &own.key));
        let is_recorded = plan.records.iter().any(is_there);
        if !plan.records.is_empty() && !is_recorded {
            return false;
        }
        // The browser stays when its web app goes, so only the record tells.
        let home = plan.program.as_deref().or(plan.folder.as_deref());
        let home = home.filter(|_| !plan.is_hosted);
        home.map_or(is_recorded, |home| self.pc.exists(home))
    }

    /// The path in plain spelling, with 8.3 names written out.
    fn plain(&self, path: Option<&str>) -> Option<String> {
        let plain = canonical(path?.trim().trim_matches('"'))?;
        if plain.contains('~') {
            canonical(&self.pc.long_path(&plain))
        } else {
            Some(plain)
        }
    }

    fn is_in_a_root(&self, program: Option<&str>) -> bool {
        let mut roots = self
            .places
            .program_roots
            .iter()
            .chain(&self.places.data_roots);
        program.is_some_and(|program| roots.any(|r| is_under(program, r)))
    }

    /// "BraveSoftware" for a program in "Program Files\BraveSoftware\Brave-Browser".
    fn vendor_folder<'p>(&self, product: &'p str) -> Option<&'p str> {
        let mut roots = self
            .places
            .program_roots
            .iter()
            .chain(&self.places.data_roots);
        let root = roots.find(|r| is_under(product, r))?;
        let mut parts = product
            .split('\\')
            .skip(normalize(root).split('\\').count());
        let vendor = parts.next()?;
        parts.next().map(|_| vendor)
    }

    /// Something that another program starts and that goes by a name of its own: a web app, a script, or a game behind
    /// "RiotClientServices.exe --launch-product=valorant". The other program must stay when it goes.
    fn is_guest(&self, app: &Subject, facts: &PcFacts) -> bool {
        if is_hosted(app.entry, app.program) {
            return true;
        }
        let Some(program) = app.program.filter(|_| app.steam.is_none()) else {
            return false;
        };
        let arguments = app.entry.arguments.as_deref();
        if meaningful_arguments(arguments, Some(file_name(program))).is_empty() {
            return false;
        }
        let own = fold(&app.entry.name);
        let is_own_telling = is_telling(&own);
        let is_own = |name: &str| {
            let name = fold(name);
            name == own
                || is_telling(&name) && own.contains(&name)
                || is_own_telling && name.contains(&own)
        };
        let folders = app.product.iter().flat_map(|p| folder_names(p));
        if folders.chain([file_stem(program)]).any(is_own) {
            return false;
        }
        let holds_it = |r: &UninstallRecord| {
            let location = self.plain(r.install_location.as_deref());
            location.is_some_and(|location| is_under(program, &location)) && app.is_namesake(r)
        };
        !facts.records.iter().any(holds_it)
    }

    fn names_of<'e>(
        &self,
        entries: impl Iterator<Item = &'e AppEntry>,
        except: &str,
    ) -> Vec<String> {
        let mut names: Vec<&String> = Vec::new();
        for entry in entries.filter(|e| !e.kind.is_helper() && e.name != except) {
            let is_known = |n: &&String| (self.names)(n, &entry.name) == Ordering::Equal;
            if !names.iter().any(is_known) {
                names.push(&entry.name);
            }
        }
        names.sort_by(|a, b| (self.names)(a, b));
        names.into_iter().cloned().collect()
    }
}

/// What Windows lists that could be this app, the most likely first.
fn namesake<'f>(
    app: &Subject,
    visible: &[&'f UninstallRecord],
    facts: &'f PcFacts,
) -> Option<&'f UninstallRecord> {
    let mentions = |r: &&&UninstallRecord| {
        let name = r.name.as_deref();
        name.is_some_and(|name| contains_ignoring_case(name, &app.entry.name))
    };
    let first = visible.iter().find(|r| app.is_namesake(r));
    let first = first.or_else(|| visible.iter().find(mentions));
    first.or(visible.first()).copied().or_else(|| {
        let mut records = facts.records.iter();
        records.find(|r| !r.is_hidden && app.is_namesake(r))
    })
}

/// Those with one of the names, or inside those of a vendor.
fn named(
    all: Vec<String>,
    names: &[String],
    plan: &Plan,
    inside: impl Fn(&str) -> Vec<String>,
) -> Vec<String> {
    let has_name = |path: &String| names.contains(&fold(file_name(path)));
    let found = all.into_iter().flat_map(|path| {
        if has_name(&path) {
            vec![path]
        } else if plan.vendors.contains(&fold(file_name(&path))) {
            inside(&path).into_iter().filter(has_name).collect()
        } else {
            Vec::new()
        }
    });
    found.collect()
}

/// They run the same uninstaller, or nothing about them differs.
fn is_same_command(a: &UninstallRecord, b: &UninstallRecord) -> bool {
    is_same(a.uninstall_string.as_deref(), b.uninstall_string.as_deref()) || a == b
}

/// The folder of the product a file belongs to, in the spelling of the file's path.
fn product(program: &str) -> Option<String> {
    let depth = product_folder(program)?.split('\\').count();
    let parts: Vec<_> = program.split('\\').take(depth).collect();
    Some(parts.join("\\"))
}

/// Its name, and that of the folder above it if it is one like "Brave-Browser\Application".
fn folder_names(path: &str) -> impl Iterator<Item = &str> {
    let name = file_name(path);
    let parent = folder(path).filter(|p| length(p) > 3 && is_structural_folder(name));
    [Some(name), parent.map(file_name)].into_iter().flatten()
}

fn is_named(folded: &str, names: &[&str]) -> bool {
    names
        .iter()
        .any(|n| fold(n) == folded || NameKey::of(n).base == folded)
}

fn is_named_like<'a>(folder: &str, names: impl Iterator<Item = &'a str>) -> bool {
    let name = fold(file_name(folder));
    // "Foo x64" is Foo's, but "Blackmagic RAW" is not "Blackmagic RAW Player"'s alone.
    let mut own = names.flat_map(|n| [fold(n), NameKey::of(n).base]);
    own.any(|n| length(&n) >= 3 && name.starts_with(&n))
}

/// Someone added it or put it on the desktop; no installer is known to have been here.
fn is_hand_placed(entry: &AppEntry) -> bool {
    entry
        .sources
        .iter()
        .all(|s| matches!(s, Source::Manual | Source::Desktop))
        && !entry.origin_paths.iter().any(|o| o.starts_with("HKEY_"))
}

fn is_hosted(entry: &AppEntry, program: Option<&str>) -> bool {
    let target = entry.target_path.as_deref();
    is_started_by_host_of(target, entry.arguments.as_deref(), program)
}

fn is_started_by_host(target: &str, arguments: Option<&str>, program: Option<String>) -> bool {
    is_started_by_host_of(Some(target), arguments, program.as_deref())
}

fn is_started_by_host_of(
    target: Option<&str>,
    arguments: Option<&str>,
    program: Option<&str>,
) -> bool {
    if is_hosted_app(target, arguments) {
        return true;
    }
    let arguments = arguments.filter(|a| !is_blank(Some(a)));
    let Some((program, arguments)) = program.zip(arguments) else {
        return false;
    };
    let stem = file_stem(program);
    if !SCRIPT_HOSTS
        .iter()
        .any(|host| same_ignoring_case(host, stem))
    {
        return false;
    }
    // Python's own IDLE is started like that too, with a script from Python's folder.
    let product = product(program);
    let own = product.as_deref().or(folder(program)).unwrap_or("");
    let paths = ABSOLUTE_PATH.find_all(arguments);
    paths.into_iter().any(|path| !is_under(path, own))
}

fn steam_id(entry: &AppEntry) -> Option<&str> {
    let id = entry.keys.iter().find_map(|k| k.strip_prefix("steam:"))?;
    let is_number = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    is_number.then_some(id)
}

static ABSOLUTE_PATH: Pattern = Pattern::new(&[r#"[a-z]:[\\/][^"*?<>|]*"#]);
static WINDOWS_PACKAGE: Pattern = Pattern::new(&[
    r"^(?:windows\.|MicrosoftWindows\.|Microsoft\.Windows\.(?!Photos_|DevHome_)|Microsoft\.(?:",
    r"WindowsStore|StorePurchaseApp|DesktopAppInstaller|SecHealthUI|UI\.|VCLibs|NET\.|WindowsAppRuntime|WinAppRuntime|",
    r"LanguageExperiencePack|AAD\.|AccountsControl|LockApp|CredDialogHost|Win32WebViewHost|ECApp|AsyncTextService|BioEnrollment|",
    r"WebpImageExtension|HEIFImageExtension|HEVCVideoExtension|VP9VideoExtensions|WebMediaExtensions|RawImageExtension|",
    r"XboxIdentityProvider|GamingServices)|NcsiUwpApp|E2A4F912)",
]);

#[cfg(test)]
pub const PATTERNS: &[&Pattern] = &[&ABSOLUTE_PATH, &WINDOWS_PACKAGE];
