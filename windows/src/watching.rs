//! Hears from Windows when shortcuts, program folders, uninstall records or packages change, and passes that on once things have calmed
//! down. In between it sleeps: no timers, and nothing to compute.

use crate::discovery::{LAUNCHABLE, UNINSTALL_KEYS, is_remote};
use crate::system::{
    Event, Folder, FolderChanges, Key, MOST_AT_ONCE, What, distinct, parent, wait_for_any,
};
use nara_core::catalog::ScanOptions;
use nara_core::chars::ends_ignoring_case;
use nara_core::log;
use nara_core::model::{Source, Sources};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};
use windows::ApplicationModel::{
    PackageCatalog, PackageInstallingEventArgs, PackageUninstallingEventArgs,
    PackageUpdatingEventArgs,
};
use windows::Foundation::TypedEventHandler;
use windows::core::{AgileReference, Ref, Result};

/// Tells which sources should be looked at again. Runs on a thread of the watcher.
type Tell = dyn Fn(Sources) + Send + Sync;

/// How long nothing must have changed, and the longest that a steady stream of changes can hold the news back.
#[derive(Clone, Copy, Debug)]
struct Patience {
    quiet: Duration,
    limit: Duration,
}

pub struct ChangeWatcher {
    tell: Arc<Tell>,
    patience: Patience,
    running: Option<Running>,
}

struct Running {
    stop: Arc<Event>,
    _packages: Option<Packages>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.set();
    }
}

impl ChangeWatcher {
    pub fn new(tell: impl Fn(Sources) + Send + Sync + 'static) -> Self {
        let patience = Patience {
            quiet: Duration::from_millis(2500),
            limit: Duration::from_secs(20),
        };
        Self::with_patience(tell, patience)
    }

    fn with_patience(tell: impl Fn(Sources) + Send + Sync + 'static, patience: Patience) -> Self {
        Self {
            tell: Arc::new(tell),
            patience,
            running: None,
        }
    }

    /// Starts watching, or goes over to the folders of the new options.
    pub fn start(&mut self, options: &ScanOptions) {
        self.stop();
        let stop = match Event::lasting() {
            Ok(event) => Arc::new(event),
            Err(error) => return log::warn(format_args!("Cannot watch for changes: {error}")),
        };
        let (signal, signals) = mpsc::channel();
        let (tell, patience, stopped) = (Arc::clone(&self.tell), self.patience, Arc::clone(&stop));
        thread::spawn(move || {
            calm(&signals, patience, |sources| {
                if !stopped.has_happened() {
                    tell(sources);
                }
            });
        });
        let _packages = Packages::watch(&signal)
            .inspect_err(|e| log::warn(format_args!("Cannot watch Store apps: {e}")))
            .ok();
        watch(folders(options), &stop, &signal);
        self.running = Some(Running { stop, _packages });
    }

    /// Nothing is told any more, not even what had already changed.
    pub fn stop(&mut self) {
        self.running = None;
    }
}

/// Collects signals, and passes them on when none has come for a while or the first has waited long enough. Ends with the last sender.
fn calm(signals: &Receiver<Sources>, patience: Patience, mut tell: impl FnMut(Sources)) {
    while let Ok(mut sources) = signals.recv() {
        let first = Instant::now();
        loop {
            let left = patience.limit.saturating_sub(first.elapsed());
            match signals.recv_timeout(left.min(patience.quiet)) {
                Ok(more) => sources = sources | more,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if left.is_zero() {
                break;
            }
        }
        tell(sources);
    }
}

// ---- What is watched ----------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Interest {
    /// Shortcuts and programs that change, and whatever comes or goes.
    Everything,
    /// Shortcuts and programs only. Saving a document beside them is no reason to look.
    Launchable,
    /// Folders that come or go: what programs write inside their own is not our business.
    Folders,
}

#[derive(Clone, Debug)]
struct Place {
    folder: String,
    is_deep: bool,
    interest: Interest,
    sources: Sources,
}

fn folders(options: &ScanOptions) -> Vec<Place> {
    let place = |folder, is_deep, interest, sources| Place {
        folder,
        is_deep,
        interest,
        sources,
    };
    // The shell makes its own list of apps from these files.
    let start_menu = Sources::from(Source::StartMenu) | Source::AppsFolder;
    let menus = Folder::start_menus().into_iter();
    let menus = menus.map(|f| place(f, true, Interest::Everything, start_menu));
    let desktops = distinct([
        Folder::Desktop.path(),
        Folder::PublicDesktop.path(),
        options.shortcut_archive.clone(),
    ]);
    let desktops = desktops.into_iter();
    let desktops = desktops.map(|f| place(f, false, Interest::Launchable, Source::Desktop.into()));
    let extra = distinct(options.extra_folders.iter().cloned().map(Some)).into_iter();
    let programs = Sources::from(Source::ProgramFolders);
    let extra = extra.map(|f| place(f, false, Interest::Everything, programs));
    let installed = distinct([
        Folder::ProgramFiles.path(),
        Folder::ProgramFilesX86.path(),
        Folder::LocalAppData
            .path()
            .map(|f| format!(r"{f}\Programs")),
    ]);
    let installed = installed.into_iter();
    let installed = installed.map(|f| place(f, false, Interest::Folders, programs));
    menus
        .chain(desktops)
        .chain(extra)
        .chain(installed)
        .collect()
}

/// Starts the threads. When this returns, every folder on this PC is being watched.
fn watch(places: Vec<Place>, stop: &Arc<Event>, signal: &Sender<Sources>) {
    // Servers can take most of a minute to say that they are off, so nobody waits for those.
    let (far, near): (Vec<_>, Vec<_>) = places.into_iter().partition(|p| is_remote(&p.folder));
    for place in far {
        watch_together(vec![place], false, stop, signal);
    }
    let room = MOST_AT_ONCE - 1 - UNINSTALL_KEYS.len();
    let ready: Vec<_> = near
        .chunks(room)
        .enumerate()
        .map(|(number, places)| watch_together(places.to_vec(), number == 0, stop, signal))
        .collect();
    for ready in ready {
        let _ = ready.recv();
    }
}

/// One thread for a few folders, and for the uninstall records too if so wished. The answer comes when it is watching.
fn watch_together(
    places: Vec<Place>,
    and_records: bool,
    stop: &Arc<Event>,
    signal: &Sender<Sources>,
) -> Receiver<()> {
    let (stop, signal) = (Arc::clone(stop), signal.clone());
    let (ready, answer) = mpsc::channel();
    thread::spawn(move || {
        let mut watches: Vec<Box<dyn Watch>> = Vec::new();
        for place in places {
            watches.push(Box::new(FolderWatch::new(place)));
        }
        if and_records {
            let keys = UNINSTALL_KEYS.into_iter();
            let keys = keys.filter_map(|(hive, path)| Key::open(hive, path));
            for watch in keys.filter_map(KeyWatch::new) {
                watches.push(Box::new(watch));
            }
        }
        let _ = ready.send(());
        listen(&mut watches, &stop, &signal);
    });
    answer
}

trait Watch {
    /// Happens when there is something to look at. `None` when nothing can come from there any more.
    fn event(&self) -> Option<&Event>;

    /// Looks at what has happened, and says where that is of interest.
    fn look(&mut self) -> Option<Sources>;
}

fn listen(watches: &mut [Box<dyn Watch>], stop: &Event, signal: &Sender<Sources>) {
    loop {
        let events = watches.iter().enumerate();
        let events = events.filter_map(|(index, watch)| Some((index, watch.event()?)));
        let (indices, events): (Vec<_>, Vec<_>) = events.unzip();
        let events = [vec![stop], events].concat();
        let first = match wait_for_any(&events) {
            Some(0) => return,
            Some(number) => indices[number - 1],
            None => return log::warn(format_args!("Watching for changes has ended")),
        };
        // The others too, or one busy folder would hide those behind it.
        for (index, watch) in watches.iter_mut().enumerate() {
            let has_news = index == first || watch.event().is_some_and(Event::has_happened);
            if let Some(sources) = has_news.then(|| watch.look()).flatten()
                && signal.send(sources).is_err()
            {
                return;
            }
        }
    }
}

// ---- Folders ------------------------------------------------------------------------------------

/// While the folder does not exist, its nearest parent is watched until it appears.
struct FolderWatch {
    place: Place,
    changes: Option<FolderChanges>,
    is_waiting: bool,
}

fn nearest_parent(folder: &str) -> Option<String> {
    let mut above = parent(folder)?;
    while !Path::new(&above).is_dir() {
        above = parent(&above)?;
    }
    Some(above)
}

impl FolderWatch {
    fn new(place: Place) -> Self {
        let mut watch = Self {
            place,
            changes: None,
            is_waiting: false,
        };
        watch.open();
        watch
    }

    fn open(&mut self) {
        let folder = self.place.folder.clone();
        loop {
            self.changes = None;
            self.is_waiting = !Path::new(&folder).is_dir();
            let above = self.is_waiting.then(|| nearest_parent(&folder));
            // Its drive is not there. The scans will find out when it is back.
            let Some(watched) = above.clone().unwrap_or_else(|| Some(folder.clone())) else {
                return;
            };
            let only_folders = self.is_waiting || self.place.interest == Interest::Folders;
            let what = if only_folders {
                What::Folders
            } else {
                What::FilesAndFolders
            };
            let is_deep = self.place.is_deep && !self.is_waiting;
            match FolderChanges::new(&watched, is_deep, what) {
                Ok(changes) => self.changes = Some(changes),
                Err(error) => {
                    return log::warn(format_args!("Cannot watch {watched}: {error}"));
                }
            }
            // It may have been made between the two, and nobody would tell.
            let is_settled = !Path::new(&folder).is_dir() && Some(nearest_parent(&folder)) == above;
            if !self.is_waiting || is_settled {
                return;
            }
        }
    }
}

impl Watch for FolderWatch {
    fn event(&self) -> Option<&Event> {
        self.changes.as_ref().map(FolderChanges::event)
    }

    fn look(&mut self) -> Option<Sources> {
        let sources = Some(self.place.sources);
        let changes = match self.changes.as_mut()?.changes() {
            Ok(changes) => changes,
            Err(error) => {
                // Something has changed for certain, but not what.
                let folder = &self.place.folder;
                log::warn(format_args!("Watching {folder} was interrupted: {error}"));
                self.open();
                return sources;
            }
        };
        if self.is_waiting {
            // The folder itself, or one that is a step closer to it.
            self.open();
            return sources.filter(|_| !self.is_waiting);
        }
        let launchable = self.place.interest == Interest::Launchable;
        let counts = changes.iter().any(|change| {
            !(launchable || change.is_content)
                || LAUNCHABLE
                    .iter()
                    .any(|e| ends_ignoring_case(&change.name, e))
        });
        sources.filter(|_| counts)
    }
}

// ---- The registry -------------------------------------------------------------------------------

struct KeyWatch {
    key: Key,
    event: Event,
}

impl KeyWatch {
    fn new(key: Key) -> Option<Self> {
        let event = Event::new().ok()?;
        let watch = Self { key, event };
        watch.ask();
        Some(watch)
    }

    fn ask(&self) {
        if !self.key.tell_of_change(&self.event) {
            log::warn(format_args!("Cannot watch {}", self.key.path()));
        }
    }
}

impl Watch for KeyWatch {
    fn event(&self) -> Option<&Event> {
        Some(&self.event)
    }

    fn look(&mut self) -> Option<Sources> {
        // Before anybody hears of it, so that what changes during the scan is not missed.
        self.ask();
        Some(Sources::from(Source::Registry) | Source::ProgramFolders | Source::Games)
    }
}

// ---- Store apps ---------------------------------------------------------------------------------

/// Store apps that were installed, updated or removed.
struct Packages {
    /// It may be let go on another thread than the one that made it.
    catalog: AgileReference<PackageCatalog>,
    installing: i64,
    uninstalling: i64,
    updating: i64,
    changing: i64,
}

impl Packages {
    fn watch(signal: &Sender<Sources>) -> Result<Self> {
        let catalog = PackageCatalog::OpenForCurrentUser()?;
        // They also tell of every percent on the way.
        macro_rules! when_complete {
            ($news:ty) => {{
                let signal = signal.clone();
                TypedEventHandler::new(move |_, news: Ref<'_, $news>| {
                    if news.ok()?.IsComplete()? {
                        let _ = signal.send(Source::AppsFolder.into());
                    }
                    Ok(())
                })
            }};
        }
        let changed = signal.clone();
        let changed = TypedEventHandler::new(move |_, _| {
            let _ = changed.send(Source::AppsFolder.into());
            Ok(())
        });
        Ok(Self {
            installing: catalog.PackageInstalling(&when_complete!(PackageInstallingEventArgs))?,
            uninstalling: catalog
                .PackageUninstalling(&when_complete!(PackageUninstallingEventArgs))?,
            updating: catalog.PackageUpdating(&when_complete!(PackageUpdatingEventArgs))?,
            changing: catalog.PackageStatusChanged(&changed)?,
            catalog: AgileReference::new(&catalog)?,
        })
    }
}

impl Drop for Packages {
    fn drop(&mut self) {
        let Ok(catalog) = self.catalog.resolve() else {
            return;
        };
        let _ = catalog.RemovePackageInstalling(self.installing);
        let _ = catalog.RemovePackageUninstalling(self.uninstalling);
        let _ = catalog.RemovePackageUpdating(self.updating);
        let _ = catalog.RemovePackageStatusChanged(self.changing);
    }
}

#[cfg(test)]
mod tests;
