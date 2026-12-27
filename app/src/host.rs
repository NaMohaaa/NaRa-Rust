//! Holds the parts of NaRa together, and says what follows from what. The pages only draw: whatever has to outlive the window is here.

use crate::notices::{Kind, Notices};
use crate::options::Options;
use crate::schedule::Schedule;
use crate::shop::Shop;
use crate::view::Names;
use crate::windows::Windows;
use crate::{desktop_fire, hotkey, scanning, tray, uninstalling, view, windows};
use nara_core::catalog::{CatalogService, SourceReport};
use nara_core::chars;
use nara_core::diary::PcDiary;
use nara_core::discovery::short_id;
use nara_core::language::Language;
use nara_core::library::LibraryService;
use nara_core::library::query::{self, ResolvedApp};
use nara_core::model::{AppEntry, Catalog, Moment, Settings, UiLanguage};
use nara_core::packs::{PackCollector, PackLibrary};
use nara_core::search::Index;
use nara_core::storage::{Backups, Paths, SettingsService};
use nara_core::store::StoreQueue;
use nara_core::updates::{Feed, Monitor, Update, UpdateService, Version};
use nara_core::{Cancellation, lock, log};
use nara_windows::discovery::{self, DiskProbe};
use nara_windows::icons::IconService;
use nara_windows::integration::{DesktopFlame, DesktopTidy, LoadMeter, Startup};
use nara_windows::launching::Launcher;
use nara_windows::store::WingetStore;
use nara_windows::system::{Folder, clock_time, compare_names, own_language, system_folder};
use nara_windows::uninstalling::Uninstaller;
use nara_windows::updating::{WinHttp, is_installed};
use nara_windows::watching::ChangeWatcher;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};
use std::{env, thread};
use tauri::{AppHandle, Emitter};

pub const NAME: &str = "NaRa Rust";
/// From Cargo.toml, like the version of the program and of the setup.
pub const VERSION: Version = Version(
    number(env!("CARGO_PKG_VERSION_MAJOR")),
    number(env!("CARGO_PKG_VERSION_MINOR")),
    number(env!("CARGO_PKG_VERSION_PATCH")),
);
pub const FEED: Feed = Feed {
    repository: "NaMohaaa/NaRa-Rust",
    // What installer/nara-rust.iss calls it. A test compares the two.
    setups: &["NaRa-Rust-Setup-"],
};
/// Where the data is, instead of the usual place. For tests, and for whoever wants two.
const DATA: &str = "NARA_RUST_DATA";
/// NaRa's own purple, for whoever starts it for the first time.
pub const FIRST_ACCENT: &str = "#A855F7";

const fn number(text: &str) -> u32 {
    match u32::from_str_radix(text, 10) {
        Ok(number) => number,
        Err(_) => panic!("a version consists of numbers"),
    }
}

const LAUNCH_AGAIN_AFTER: Duration = Duration::from_millis(900);

/// Where NaRa keeps its things, and what tells this copy from others.
pub struct Place {
    pub paths: Paths,
    pub archive: String,
    pub id: String,
}

impl Place {
    pub fn of_this_copy() -> Self {
        let id = "io.github.namohaaa.nara-rust";
        let given = env::var(DATA).ok().filter(|path| !path.trim().is_empty());
        let folder = |folder: Folder| folder.path().unwrap_or_else(|| ".".into());
        let (root, archive, id) = match given {
            Some(root) => {
                let id = format!("{id}-{}", short_id(&chars::lower(&root)));
                let archive = format!(r"{root}\Desktop shortcuts");
                (root, archive, id)
            }
            None => (
                format!(r"{}\{NAME}", folder(Folder::LocalAppData)),
                format!(r"{}\{NAME}\Desktop shortcuts", folder(Folder::Documents)),
                id.to_owned(),
            ),
        };
        Self {
            paths: Paths::new(root, &archive),
            archive,
            id,
        }
    }
}

/// What can change while NaRa runs and is nobody's own.
#[derive(Default)]
pub struct State {
    index: Option<Arc<Index>>,
    names: Option<Arc<Names>>,
    /// Grows with every change of the library. What was made from an older one is not kept.
    changes: u64,
    /// How often the icon of an app was made anew.
    pub generations: HashMap<String, u32>,
    launches: HashMap<String, Instant>,
    /// The apps of the last scan.
    pub known: Arc<Catalog>,
    pub reports: Vec<SourceReport>,
    pub follow_ups: u32,
    pub downloads_ended: Option<Instant>,
    pub watching_since: Option<Moment>,
    pub hotkey_error: Option<String>,
    /// What the page wants to find again when the window is opened the next time.
    pub page: Value,
    /// What the page has to be told as soon as it listens.
    pending: Vec<(&'static str, Value)>,
    is_page_ready: bool,
    settings: Arc<Settings>,
    /// Packs whose apps are still being found.
    pub collectors: Vec<(Instant, PackCollector)>,
    /// A picture for an app, chosen but not saved yet, and where its preview is.
    pub picked_icon: Option<(String, PathBuf)>,
    pub reviewed: crate::commands::data::Reviewed,
}

pub struct Host {
    me: Weak<Self>,
    /// Tells this copy from one with its data somewhere else.
    pub id: String,
    app: OnceLock<AppHandle>,
    pub paths: Paths,
    pub archive: String,
    pub is_first_run: bool,
    pub language: Language,
    pub settings: Arc<SettingsService>,
    pub library: Arc<LibraryService>,
    pub catalog: CatalogService,
    pub packs: Arc<PackLibrary>,
    pub backups: Backups,
    pub icons: IconService,
    pub diary: PcDiary,
    pub store: Arc<WingetStore>,
    pub queue: StoreQueue,
    pub updates: Arc<UpdateService>,
    pub monitor: Monitor,
    pub launcher: Launcher,
    pub uninstaller: Uninstaller,
    pub startup: Startup,
    pub tidy: DesktopTidy,
    pub schedule: Schedule,
    pub notices: Notices,
    pub windows: Windows,
    pub shop: Shop,
    pub burning: uninstalling::Sessions,
    pub state: Mutex<State>,
    pub meter: Mutex<Option<LoadMeter>>,
    pub fire: Mutex<Option<DesktopFlame>>,
    pub update_work: Mutex<Option<Arc<Cancellation>>>,
    pub is_installing_update: AtomicBool,
    /// What the dialog of the update says, for a page that is made meanwhile.
    pub updating: Mutex<Option<crate::commands::updates::Progress>>,
    watcher: Mutex<ChangeWatcher>,
    is_quitting: AtomicBool,
    starts_again: AtomicBool,
}

fn language_of(settings: &Settings) -> Language {
    let is_arabic = match settings.language {
        UiLanguage::Arabic => true,
        UiLanguage::English => false,
        UiLanguage::System => chars::starts_ignoring_case(&own_language(), "ar"),
    };
    if is_arabic {
        Language::Arabic
    } else {
        Language::English
    }
}

/// The folder of the running program.
pub fn own_folder() -> PathBuf {
    let program = env::current_exe().unwrap_or_default();
    program.parent().map(Into::into).unwrap_or_default()
}

impl Host {
    pub fn open(place: Place) -> Arc<Self> {
        let Place { paths, archive, id } = place;
        let settings = Arc::new(SettingsService::open(paths.settings()));
        let is_first_run = !settings.current().first_run_done;
        if is_first_run && settings.current().accent == Settings::default().accent {
            settings.update(|s| s.accent = FIRST_ACCENT.into());
        }
        let language = language_of(&settings.current());
        let library = Arc::new(LibraryService::open(paths.library(), language));
        let packs = Arc::new(PackLibrary::new(paths.packs(), language));
        let new_probe = || Arc::new(DiskProbe::default()) as Arc<_>;
        let store = Arc::new(WingetStore::new());
        let web = Arc::new(WinHttp::default());
        let updates = Arc::new(UpdateService::new(&paths, VERSION, FEED, web));
        let own = |suffix: &str| match env::var_os(DATA) {
            Some(_) => format!("{NAME} test{suffix}"),
            None => format!("{NAME}{suffix}"),
        };
        Arc::new_cyclic(|me: &Weak<Self>| {
            let to_tell = me.clone();
            let watcher = ChangeWatcher::new(move |_| {
                if let Some(host) = to_tell.upgrade() {
                    scanning::on_apps_changed(&host);
                }
            });
            Self {
                me: me.clone(),
                id,
                app: OnceLock::new(),
                is_first_run,
                language,
                catalog: CatalogService::new(&paths, discovery::sources(), Box::new(new_probe)),
                backups: Backups::new(
                    &paths,
                    Arc::clone(&settings),
                    Arc::clone(&library),
                    Arc::clone(&packs),
                ),
                icons: IconService::new(&paths),
                diary: PcDiary::new(paths.diary()),
                queue: StoreQueue::new(Arc::clone(&store) as Arc<_>),
                store,
                monitor: Monitor::new(
                    Arc::clone(&updates) as Arc<_>,
                    Arc::clone(&settings),
                    Box::new(Moment::now),
                ),
                updates,
                launcher: Launcher::default(),
                uninstaller: Uninstaller::new(&paths),
                startup: Startup::new(own("")),
                tidy: DesktopTidy::of_this_pc(),
                schedule: Schedule::start(),
                notices: Notices::default(),
                windows: Windows::default(),
                shop: Shop::default(),
                burning: uninstalling::Sessions::default(),
                state: Mutex::new(State {
                    settings: settings.current(),
                    ..State::default()
                }),
                meter: Mutex::default(),
                fire: Mutex::default(),
                update_work: Mutex::default(),
                is_installing_update: AtomicBool::new(false),
                updating: Mutex::default(),
                watcher: Mutex::new(watcher),
                is_quitting: AtomicBool::new(false),
                starts_again: AtomicBool::new(false),
                settings,
                library,
                packs,
                paths,
                archive,
            }
        })
    }

    /// For work that goes on after the call. The program ends with `Quit`, so it is always there.
    pub fn me(&self) -> Option<Arc<Self>> {
        self.me.upgrade()
    }

    pub fn app(&self) -> Option<&AppHandle> {
        self.app.get()
    }

    /// Runs beside everything else.
    pub fn beside(&self, work: impl FnOnce(&Arc<Self>) + Send + 'static) {
        if let Some(host) = self.me() {
            thread::spawn(move || work(&host));
        }
    }

    pub fn later(
        &self,
        name: &'static str,
        delay: Duration,
        work: impl FnOnce(&Arc<Self>) + Send + 'static,
    ) {
        if let Some(host) = self.me() {
            self.schedule.after(name, delay, move || work(&host));
        }
    }

    // ---- Beginning and end -------------------------------------------------------------------

    /// On the thread of the windows, once.
    pub fn start(self: &Arc<Self>, app: &AppHandle, options: Options) {
        let _ = self.app.set(app.clone());
        self.catalog.load_cache();
        lock(&self.state).known = self.catalog.current();
        self.listen();
        if self.can_update() {
            // Before there is a window: what it shows depends on this.
            self.monitor.restore();
        }
        tray::create(self, app);
        hotkey::apply(self);
        let settings = self.settings.current();
        if !options.starts_hidden(settings.start_minimized, windows::is_desktop(&settings)) {
            windows::show_main(self);
        }
        self.watch();
        self.plan_rescan();
        desktop_fire::apply(self);
        self.later("backup", Duration::from_secs(30), back_up);
        if self.can_update() {
            self.later("updates", nara_core::updates::FIRST_LOOK, look_for_updates);
        }
        self.beside(move |host| scanning::rescan(host, false));
        if options.search {
            windows::show_quick(self);
        } else if options.settings {
            windows::go(self, "settings");
        } else if options.updated {
            self.report_update();
        } else if let Some(pack) = options.pack {
            windows::open_pack(self, &pack);
        }
        log::info(format_args!("{NAME} {VERSION} started"));
    }

    fn listen(self: &Arc<Self>) {
        let on = |host: &Arc<Self>| Arc::downgrade(host);
        let me = on(self);
        self.settings.on_change(move |now| {
            if let Some(host) = me.upgrade() {
                host.on_settings(now);
            }
        });
        let me = on(self);
        self.library.on_change(move |_| {
            if let Some(host) = me.upgrade() {
                host.on_library();
            }
        });
        let me = on(self);
        self.catalog.on_scan(move |change| {
            if let Some(host) = me.upgrade() {
                scanning::on_scanned(&host, change);
            }
        });
        let me = on(self);
        self.catalog.on_state(move |_| {
            if let Some(host) = me.upgrade() {
                host.on_library();
            }
        });
        let me = on(self);
        self.packs.on_change(move |_| {
            if let Some(host) = me.upgrade() {
                host.tell("packs", ());
            }
        });
        let me = on(self);
        self.diary.on_change(move |_| {
            if let Some(host) = me.upgrade() {
                host.tell("diary", ());
            }
        });
        let me = on(self);
        self.queue.on_change(move |job| {
            if let Some(host) = me.upgrade() {
                host.tell("job", crate::commands::store::ShownJob::of(&host, job));
            }
        });
        let me = on(self);
        self.queue.on_finish(move |jobs| {
            if let Some(host) = me.upgrade() {
                host.tell_update();
                let jobs = Arc::clone(jobs);
                host.beside(move |host| scanning::on_downloads_finished(host, &jobs));
            }
        });
        let me = on(self);
        self.monitor.on_change(move || {
            if let Some(host) = me.upgrade() {
                host.tell_update();
            }
        });
    }

    pub fn is_quitting(&self) -> bool {
        self.is_quitting.load(Ordering::Acquire)
    }

    /// When the user wants it: while apps are being installed, only after a question. Windows and the setup do not wait for one.
    pub fn ask_to_quit(self: &Arc<Self>, starts_again: bool) {
        if self.queue.is_busy() || self.burning.is_busy() {
            windows::show_main(self);
            let busy = (self.queue.is_busy(), self.burning.is_busy());
            self.tell("ask-to-quit", (busy.0, busy.1, starts_again));
        } else {
            self.quit(starts_again);
        }
    }

    /// Begins something that the setup of an update would break off, unless one is about to close NaRa.
    pub fn unless_updating<T>(&self, begin: impl FnOnce() -> T) -> Option<T> {
        let _guard = lock(&self.update_work);
        (!self.is_installing_update.load(Ordering::Acquire)).then(begin)
    }

    pub fn quit(&self, starts_again: bool) {
        // Before the question whether it is on its way already: the setup of an update must not find NaRa opened again.
        self.starts_again.store(starts_again, Ordering::Release);
        if self.is_quitting.swap(true, Ordering::AcqRel) {
            return;
        }
        self.schedule.close();
        windows::remember_place(self);
        lock(&self.watcher).stop();
        *lock(&self.fire) = None;
        self.save();
        log::info("Quit");
        if let Some(app) = self.app() {
            app.exit(0);
        }
    }

    /// Everything that is not on the disk yet. Also when Windows signs out and ends the program right after.
    pub fn save(&self) {
        self.settings.flush();
        self.library.flush();
        self.packs.flush();
        self.diary.flush();
    }

    /// Only after everything is saved and the windows are gone.
    pub fn start_again_if_asked(&self) {
        if !self.starts_again.load(Ordering::Acquire) {
            return;
        }
        let program = env::current_exe().unwrap_or_default();
        let own = nara_windows::launching::own_variables();
        if let Err(error) = Command::new(program).arg("--settings").envs(own).spawn() {
            log::error(format_args!("NaRa couldn't start itself again: {error}"));
        }
    }

    // ---- What follows from a change ----------------------------------------------------------

    fn on_settings(self: &Arc<Self>, now: &Arc<Settings>) {
        let before = std::mem::replace(&mut lock(&self.state).settings, Arc::clone(now));
        let changed = |part: fn(&Settings) -> Value| part(&before) != part(now);
        if changed(|s| json!([s.theme, s.backdrop, s.desktop_mode])) {
            windows::dress(self, &before);
        }
        if changed(|s| json!([s.hotkey, s.hotkey_enabled])) {
            hotkey::apply(self);
        }
        if before.rescan_minutes != now.rescan_minutes {
            self.plan_rescan();
        }
        if changed(|s| json!([s.watch_for_changes, s.extra_folders])) {
            self.watch();
        }
        if before.sources != now.sources || before.extra_folders != now.extra_folders {
            self.beside(|host| scanning::rescan(host, false));
        }
        if changed(|s| {
            json!([
                s.flame_on_desktop,
                s.flame_follows_pc,
                s.desktop_mode,
                s.animations
            ])
        }) {
            desktop_fire::apply(self);
            crate::flames::follow(self);
        }
        if before.update_check && !now.update_check {
            self.monitor.forget();
        } else if now.update_check && !before.update_check {
            // One that is known already is required from now on.
            self.tell_update();
        }
        if before.without_notes() != now.without_notes() {
            self.tell("settings", crate::commands::settings::shown(self));
            self.on_library();
        }
    }

    /// The apps, or something the user has decided about them, are different now.
    pub fn on_library(&self) {
        {
            let mut state = lock(&self.state);
            state.index = None;
            state.names = None;
            state.changes += 1;
        }
        self.tell("library", ());
        self.later("tray", Duration::from_millis(250), tray::refresh);
    }

    fn watch(self: &Arc<Self>) {
        let is_on = self.settings.current().watch_for_changes;
        lock(&self.state).watching_since = is_on.then(Moment::now);
        // Servers can take their time to answer.
        self.beside(move |host| {
            let mut watcher = lock(&host.watcher);
            watcher.stop();
            if is_on && !host.is_quitting() {
                watcher.start(&scanning::options(host, false));
            }
        });
    }

    fn plan_rescan(self: &Arc<Self>) {
        let Ok(minutes @ 1..) = u64::try_from(self.settings.current().rescan_minutes) else {
            return self.schedule.cancel("rescan");
        };
        self.later("rescan", Duration::from_mins(minutes), |host| {
            host.plan_rescan();
            scanning::rescan(host, false);
        });
    }

    // ---- Updates -----------------------------------------------------------------------------

    /// Only a copy that the setup put there can be replaced by one. Others do not look for updates by themselves either.
    pub fn can_update(&self) -> bool {
        is_installed(&own_folder())
    }

    /// Until the update is installed there is nothing but the question for it. What is being installed or uninstalled comes first, and
    /// a copy that cannot replace itself only hears of new versions.
    pub fn is_update_required(&self) -> bool {
        self.monitor.required().is_some()
            && !self.queue.is_busy()
            && !self.burning.is_busy()
            && self.can_update()
    }

    /// For the page: what it says about updates may be different now.
    pub fn tell_update(&self) {
        self.tell("update", crate::commands::updates::shown(self));
    }

    /// The setup has started NaRa again. One that is still newer than this version was not installed.
    pub fn report_update(self: &Arc<Self>) {
        let has_failed = self.updates.has_newer_setup();
        if has_failed {
            // Asking for the same at once would lead round in a circle.
            self.monitor.excuse();
        }
        windows::show_main(self);
        let version = VERSION.to_string();
        let values = [nara_core::language::Value::Text(&version)];
        if has_failed {
            let text =
                "The update didn't finish. This is still version {0}, with everything as it was.";
            self.announce(Kind::Error, &self.language.fill(text, &values));
        } else {
            let text = "NaRa was updated to version {0}.";
            self.announce(Kind::Success, &self.language.fill(text, &values));
        }
    }

    // ---- The page ----------------------------------------------------------------------------

    /// Nothing is lost while the window is only being built.
    pub fn tell(&self, event: &'static str, what: impl Serialize) {
        let what = serde_json::to_value(what).unwrap_or_default();
        {
            let mut state = lock(&self.state);
            if !state.is_page_ready {
                // Pages ask for these anyway when they come.
                let is_news = [
                    "library",
                    "settings",
                    "packs",
                    "diary",
                    "job",
                    "update",
                    "load",
                    "uninstall",
                    "updating",
                ];
                if !is_news.contains(&event) {
                    state.pending.push((event, what));
                    return;
                }
            }
        }
        if let Some(app) = self.app()
            && let Err(error) = app.emit_to(windows::MAIN, event, what)
        {
            log::warn(format_args!("Telling the page: {error}"));
        }
        // What the quick search shows depends on these too.
        if matches!(event, "library" | "settings") {
            self.tell_quick(event, ());
        }
    }

    pub fn tell_quick(&self, event: &'static str, what: impl Serialize + Clone) {
        if let Some(app) = self.app()
            && let Err(error) = app.emit_to(windows::QUICK, event, what)
        {
            log::warn(format_args!("Telling the quick search: {error}"));
        }
    }

    /// The page listens from now on. Returns what it has missed.
    pub fn page_is_ready(&self) -> Vec<(&'static str, Value)> {
        let mut state = lock(&self.state);
        state.is_page_ready = true;
        std::mem::take(&mut state.pending)
    }

    pub fn page_is_gone(&self) {
        lock(&self.state).is_page_ready = false;
        drop(lock(&self.meter).take());
    }

    // ---- Apps --------------------------------------------------------------------------------

    fn with_ingredients<T>(&self, make: impl FnOnce(&view::Ingredients) -> T) -> T {
        let (catalog, library) = (self.catalog.current(), self.library.data());
        let (settings, categories) = (self.settings.current(), self.library.categories());
        make(&view::Ingredients {
            catalog: &catalog,
            library: &library,
            categories: &categories,
            settings: &settings,
            language: self.language,
            now: Moment::now(),
            names: &compare_names,
            clock: &clock_time,
            is_scanning: self.catalog.is_scanning(),
        })
    }

    pub fn shown(&self) -> view::Shown {
        let generations = lock(&self.state).generations.clone();
        self.with_ingredients(|from| view::show(from, &generations))
    }

    pub fn index(&self) -> Arc<Index> {
        let before = {
            let state = lock(&self.state);
            if let Some(index) = &state.index {
                return Arc::clone(index);
            }
            state.changes
        };
        let index = Arc::new(Index::new(self.with_ingredients(view::documents)));
        let mut state = lock(&self.state);
        if state.changes == before {
            state.index = Some(Arc::clone(&index));
        }
        index
    }

    pub fn names(&self) -> Arc<Names> {
        let before = {
            let state = lock(&self.state);
            if let Some(names) = &state.names {
                return Arc::clone(names);
            }
            state.changes
        };
        let names = Arc::new(Names::of(&self.catalog.current()));
        let mut state = lock(&self.state);
        if state.changes == before {
            state.names = Some(Arc::clone(&names));
        }
        names
    }

    /// Asks about one app, with what the user has changed about it. `None` when it is gone.
    pub fn with_app<T>(&self, id: &str, ask: impl FnOnce(&ResolvedApp) -> T) -> Option<T> {
        let (catalog, library) = (self.catalog.current(), self.library.data());
        let entry = catalog.entries.iter().find(|entry| entry.id == id)?;
        Some(ask(&ResolvedApp {
            entry,
            user: library.get(id),
        }))
    }

    pub fn entry(&self, id: &str) -> Option<AppEntry> {
        self.with_app(id, |app| app.entry.clone())
    }

    pub fn name_of(&self, id: &str) -> String {
        self.with_app(id, |app| app.name().to_owned())
            .unwrap_or_default()
    }

    /// False when the same app was started a moment ago. Each try counts, so that hammering on it never starts it twice.
    pub fn may_launch(&self, id: &str) -> bool {
        let now = Instant::now();
        let mut state = lock(&self.state);
        state
            .launches
            .retain(|_, when| now - *when < LAUNCH_AGAIN_AFTER);
        state.launches.insert(id.to_owned(), now).is_none()
    }
}

fn back_up(host: &Arc<Host>) {
    host.backups.backup_if_due();
    host.later("backup", Duration::from_hours(6), back_up);
}

fn look_for_updates(host: &Arc<Host>) {
    host.later("updates", nara_core::updates::LOOK_EVERY, look_for_updates);
    // Not at the start: the setup that brought this version may still be running then.
    host.updates.remove_old_files();
    // As the desktop it lies behind everything else, so being open does not mean being seen.
    let is_seen = windows::is_main_visible(host) && !windows::is_desktop(&host.settings.current());
    if !host.monitor.check_if_due(&Cancellation::default()) || is_seen {
        return;
    }
    if let Some(update) = host.monitor.take_announcement() {
        announce_update(host, &update);
    }
}

/// Instead of what the user wanted from NaRa while it has to be updated first.
pub fn ask_for_update(host: &Arc<Host>) {
    // The page may not know it yet, and would not say why nothing happens.
    host.tell_update();
    let is_behind = windows::is_main_visible(host) && windows::is_desktop(&host.settings.current());
    match host.monitor.required() {
        Some(update) if is_behind => announce_update(host, &update),
        _ => windows::show_main(host),
    }
}

/// With a message next to the clock.
fn announce_update(host: &Arc<Host>, update: &Update) {
    let version = update.version.to_string();
    log::info(format_args!("Announcing {version} next to the clock"));
    let title = host.language.fill(
        "NaRa {0} is ready",
        &[nara_core::language::Value::Text(&version)],
    );
    let text = host
        .language
        .text("Click here to see what's new and update.");
    host.notify(&title, text, |host| {
        windows::show_main(host);
        host.tell("open-update", ());
    });
}

/// Whether the app is NaRa itself, in any version.
pub fn is_own(entry: &AppEntry) -> bool {
    query::is_nara(entry)
}

/// Explorer itself, for folders.
pub fn open_folder(folder: &str) {
    let explorer = format!(r"{}\..\explorer.exe", system_folder());
    if let Err(error) = Command::new(explorer).arg(folder).spawn() {
        log::warn(format_args!("Opening {folder}: {error}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_are_looked_for_under_the_name_the_setup_has() {
        let script = include_str!("../../installer/nara-rust.iss");
        let name = format!("OutputBaseFilename={}{{#AppVersion}}", FEED.setups[0]);
        assert!(script.lines().any(|line| line == name), "{name}");
        assert_eq!(VERSION.to_string(), env!("CARGO_PKG_VERSION"));
    }
}
