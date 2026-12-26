//! Scans that share work, survive sources that fail or hang, and write only what changed.

#![allow(clippy::unwrap_used)]

mod data;

use data::TestData;
use nara_core::Cancellation;
use nara_core::catalog::*;
use nara_core::discovery::{PathProbe, PathState, identical};
use nara_core::model::*;
use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

const PATIENCE: Duration = Duration::from_secs(20);

type Found = Result<Vec<AppCandidate>, String>;
type OnScan = Arc<dyn Fn(&ScanOptions, &Cancellation) -> Found + Send + Sync>;

struct FakeSource {
    kind: Source,
    fingerprint: Mutex<Option<String>>,
    on_scan: Mutex<OnScan>,
    scans: AtomicUsize,
}

impl FakeSource {
    fn new(kind: Source) -> Arc<Self> {
        Arc::new(Self {
            kind,
            fingerprint: Mutex::new(Some("same".into())),
            on_scan: Mutex::new(Arc::new(|_, _| Ok(Vec::new()))),
            scans: AtomicUsize::new(0),
        })
    }

    fn finds(&self, found: impl Fn(&ScanOptions, &Cancellation) -> Found + Send + Sync + 'static) {
        *self.on_scan.lock().unwrap() = Arc::new(found);
    }

    fn state(&self, fingerprint: Option<&str>) {
        *self.fingerprint.lock().unwrap() = fingerprint.map(String::from);
    }

    fn scans(&self) -> usize {
        self.scans.load(Ordering::SeqCst)
    }
}

impl AppSource for FakeSource {
    fn kind(&self) -> Source {
        self.kind
    }

    fn fingerprint(&self, _: &ScanOptions, _: &Cancellation) -> Result<Option<String>, String> {
        Ok(self.fingerprint.lock().unwrap().clone())
    }

    fn scan(&self, options: &ScanOptions, cancellation: &Cancellation) -> Found {
        self.scans.fetch_add(1, Ordering::SeqCst);
        let on_scan = Arc::clone(&self.on_scan.lock().unwrap());
        on_scan(options, cancellation)
    }
}

/// Everything below "Z:" is away.
struct Disk;

impl PathProbe for Disk {
    fn check(&self, path: &str) -> PathState {
        if path.starts_with("Z:") {
            PathState::Away
        } else if Path::new(path).exists() {
            PathState::Exists
        } else {
            PathState::Missing
        }
    }
}

impl DiskProbe for Disk {
    fn is_connected(&self, path: &str) -> bool {
        !path.starts_with("Z:")
    }
}

struct World {
    data: TestData,
    start: Arc<FakeSource>,
    store: Arc<FakeSource>,
}

impl World {
    fn new() -> Self {
        let world = Self {
            data: TestData::new(),
            start: FakeSource::new(Source::StartMenu),
            store: FakeSource::new(Source::AppsFolder),
        };
        let a = world.app("A");
        world.start.finds(move |_, _| Ok(vec![a.clone()]));
        world.store.finds(|_, _| {
            let launch = LaunchSpec::new(LaunchKind::AppsFolder, "Store_123!App");
            Ok(vec![AppCandidate {
                launch: Some(launch),
                aumid: Some("Store_123!App".into()),
                package_family_name: Some("Store_123".into()),
                ..AppCandidate::new(Source::AppsFolder, "Store app")
            }])
        });
        world
    }

    /// With real files, because the merger asks for them.
    fn app(&self, name: &str) -> AppCandidate {
        let exe = self.data.folder.join(name).join("app.exe");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        File::create(&exe).unwrap();
        let link = self.data.folder.join(format!("{name}.lnk"));
        File::create(&link).unwrap();
        let link = link.to_str().unwrap();
        AppCandidate {
            launch: Some(LaunchSpec::new(LaunchKind::ShellItem, link)),
            target_path: Some(exe.to_str().unwrap().into()),
            origin_path: Some(link.into()),
            ..AppCandidate::new(Source::StartMenu, name)
        }
    }

    fn service_with(
        &self,
        time_limit: Duration,
        sources: Vec<Arc<dyn AppSource>>,
    ) -> CatalogService {
        let probe = Box::new(|| Arc::new(Disk) as Arc<dyn DiskProbe>);
        CatalogService::with_time_limit(&self.data.paths, sources, probe, time_limit)
    }

    fn service(&self) -> CatalogService {
        let sources: Vec<Arc<dyn AppSource>> =
            vec![Arc::clone(&self.start) as _, Arc::clone(&self.store) as _];
        self.service_with(PATIENCE, sources)
    }

    fn scans(&self) -> (usize, usize) {
        (self.start.scans(), self.store.scans())
    }
}

fn scan(service: &CatalogService) -> Arc<CatalogChange> {
    service.rescan(ScanOptions::default()).unwrap()
}

fn forced() -> ScanOptions {
    ScanOptions {
        force: true,
        ..ScanOptions::default()
    }
}

fn names(entries: &[AppEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.name.as_str()).collect()
}

fn report(change: &CatalogChange, source: Source) -> &SourceReport {
    change.reports.iter().find(|r| r.source == source).unwrap()
}

/// A source that says when it is asked, and waits until it may answer.
fn hold(source: &FakeSource, found: Vec<AppCandidate>) -> (Receiver<()>, Sender<()>) {
    let (to_entered, entered) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let (to_entered, released) = (Mutex::new(to_entered), Mutex::new(released));
    source.finds(move |_, _| {
        let _ = to_entered.lock().unwrap().send(());
        let _ = released.lock().unwrap().recv_timeout(PATIENCE);
        Ok(found.clone())
    });
    (entered, release)
}

#[test]
fn scan_reports_what_it_found_and_remembers_it() {
    let world = World::new();
    let service = world.service();
    assert!(!service.load_cache());
    let change = scan(&service);
    assert_eq!(names(&change.catalog.entries), ["A", "Store app"]);
    assert_eq!(change.added.len(), 2);
    assert!(change.reports.iter().all(|r| r.found == 1));
    assert!(Arc::ptr_eq(&change.catalog, &service.current()));

    let next = world.service();
    assert!(next.load_cache());
    assert!(identical(
        &service.current().entries,
        &next.current().entries
    ));
}

#[test]
fn unchanged_sources_are_not_scanned_again_even_after_a_restart() {
    let world = World::new();
    scan(&world.service());
    let service = world.service();
    service.load_cache();
    let change = scan(&service);
    assert!(!change.has_changes());
    assert!(change.reports.iter().all(|r| r.is_from_cache));
    assert_eq!(world.scans(), (1, 1));

    let change = service.rescan(forced()).unwrap();
    assert!(change.reports.iter().all(|r| !r.is_from_cache));
    assert_eq!(world.scans(), (2, 2));
}

#[test]
fn only_the_changed_source_is_scanned() {
    let world = World::new();
    let service = world.service();
    scan(&service);
    world.start.state(Some("other"));
    let both = vec![world.app("A"), world.app("B")];
    world.start.finds(move |_, _| Ok(both.clone()));
    assert_eq!(names(&scan(&service).added), ["B"]);
    assert_eq!(world.scans(), (2, 1));
}

#[test]
fn source_without_fingerprint_is_always_scanned() {
    let world = World::new();
    world.start.state(None);
    let service = world.service();
    scan(&service);
    scan(&service);
    assert_eq!(world.scans(), (2, 1));
}

#[test]
fn nothing_is_written_when_nothing_changed() {
    let world = World::new();
    let service = world.service();
    scan(&service);
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_577_836_800);
    let files = [world.data.paths.catalog(), world.data.paths.scan_cache()];
    for file in &files {
        let file = File::options().write(true).open(file).unwrap();
        file.set_times(FileTimes::new().set_modified(old)).unwrap();
    }
    scan(&service);
    for file in &files {
        assert_eq!(fs::metadata(file).unwrap().modified().unwrap(), old);
    }
}

#[test]
fn failing_source_keeps_its_apps_and_says_why() {
    let world = World::new();
    let service = world.service();
    scan(&service);
    world.start.state(Some("changed"));
    world.start.finds(|_, _| Err("shell says no".into()));
    let change = scan(&service);
    assert!(!change.has_changes());
    let error = report(&change, Source::StartMenu).error.as_deref();
    assert_eq!(error, Some("shell says no"));

    // It is asked again although its state looks the same as when it failed. A crash counts like an error.
    world.start.finds(|_, _| panic!("broken"));
    assert!(!scan(&service).has_changes());
    assert_eq!(world.start.scans(), 3);
}

#[test]
fn failing_source_without_history_does_not_make_known_apps_vanish() {
    let world = World::new();
    scan(&world.service());
    fs::remove_file(world.data.paths.scan_cache()).unwrap();
    world.start.finds(|_, _| Err("no".into()));
    let service = world.service();
    service.load_cache();
    let change = scan(&service);
    assert!(change.removed.is_empty());
    assert_eq!(names(&change.catalog.entries), ["A", "Store app"]);
}

#[test]
fn hanging_source_does_not_hold_up_the_scan() {
    let world = World::new();
    let (_, release) = hold(&world.start, Vec::new());
    let sources: Vec<Arc<dyn AppSource>> =
        vec![Arc::clone(&world.start) as _, Arc::clone(&world.store) as _];
    let service = world.service_with(Duration::from_millis(100), sources);
    let change = scan(&service);
    let error = report(&change, Source::StartMenu).error.clone().unwrap();
    assert!(error.contains("timed out"));
    assert_eq!(names(&change.catalog.entries), ["Store app"]);
    // As long as it hangs, no second one is started.
    let change = scan(&service);
    let error = report(&change, Source::StartMenu).error.clone().unwrap();
    assert!(error.contains("busy"));
    assert_eq!(world.start.scans(), 1);
    drop(release);
}

#[test]
fn disabled_source_contributes_nothing() {
    let world = World::new();
    let service = world.service();
    scan(&service);
    let options = ScanOptions {
        enabled: Source::AppsFolder.into(),
        ..ScanOptions::default()
    };
    let change = service.rescan(options).unwrap();
    assert_eq!(names(&change.removed), ["A"]);
    assert_eq!(change.reports.len(), 1);

    // Back on: the old result is still valid and the app gets its id back.
    let id = change.removed[0].id.clone();
    let change = scan(&service);
    assert_eq!(change.added[0].id, id);
    assert_eq!(world.start.scans(), 1);
}

#[test]
fn requests_during_a_scan_share_one_more_scan() {
    let world = World::new();
    world.start.state(None);
    let (entered, release) = hold(&world.start, vec![world.app("A")]);
    let service = world.service();
    let results = thread::scope(|scope| {
        let first = scope.spawn(|| scan(&service));
        entered.recv_timeout(PATIENCE).unwrap();
        assert!(service.is_scanning());
        let more: Vec<_> = (0..10)
            .map(|i| {
                let options = if i == 3 {
                    forced()
                } else {
                    ScanOptions::default()
                };
                let service = &service;
                scope.spawn(move || service.rescan(options).unwrap())
            })
            .collect();
        thread::sleep(Duration::from_millis(300));
        drop(release);
        first.join().unwrap();
        more.into_iter()
            .map(|m| m.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert!(results.iter().all(|r| Arc::ptr_eq(r, &results[0])));
    // One of them asked for a full scan, so the shared one is.
    assert_eq!(world.scans(), (2, 2));
    assert!(!service.is_scanning());
}

#[test]
fn listeners_come_first_and_bad_ones_are_contained() {
    let world = World::new();
    let service = Arc::new(world.service());
    let states = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::new(Mutex::new(None));
    let (to_states, to_seen) = (Arc::clone(&states), Arc::clone(&seen));
    service.on_state(move |is_scanning| to_states.lock().unwrap().push(is_scanning));
    service.on_scan(|_| panic!("bad listener"));
    service.on_scan(move |change| *to_seen.lock().unwrap() = Some(Arc::clone(change)));
    let change = scan(&service);
    assert!(Arc::ptr_eq(seen.lock().unwrap().as_ref().unwrap(), &change));
    assert_eq!(*states.lock().unwrap(), [true, false]);
}

#[test]
fn damaged_caches_are_ignored() {
    let world = World::new();
    scan(&world.service());
    fs::write(world.data.paths.catalog(), "{ \"entries\": [ {").unwrap();
    fs::write(world.data.paths.scan_cache(), "not json").unwrap();
    let service = world.service();
    assert!(!service.load_cache());
    assert_eq!(scan(&service).added.len(), 2);
}

#[test]
fn of_two_sources_of_one_kind_the_first_counts() {
    let world = World::new();
    let second = FakeSource::new(Source::StartMenu);
    let sources: Vec<Arc<dyn AppSource>> = vec![Arc::clone(&world.start) as _, second.clone()];
    scan(&world.service_with(PATIENCE, sources));
    assert_eq!((world.start.scans(), second.scans()), (1, 0));
}

#[test]
fn a_file_that_could_not_be_read_keeps_what_was_known_about_it() {
    let world = World::new();
    let service = world.service();
    scan(&service);
    let unread = AppCandidate {
        target_path: None,
        is_unread: true,
        ..world.app("A")
    };
    world.start.finds(move |_, _| Ok(vec![unread.clone()]));
    assert!(!service.rescan(forced()).unwrap().has_changes());
    // It is tried again, although it looks the same.
    scan(&service);
    assert_eq!(world.start.scans(), 3);
}

#[test]
fn folder_that_cannot_be_reached_keeps_its_apps() {
    let world = World::new();
    let source = FakeSource::new(Source::ProgramFolders);
    let away = AppCandidate {
        launch: Some(LaunchSpec::new(LaunchKind::ShellItem, r"Z:\Tool\tool.exe")),
        target_path: Some(r"Z:\Tool\tool.exe".into()),
        origin_path: Some(r"Z:\Tool\tool.exe".into()),
        install_location: Some(r"Z:\Tool".into()),
        ..AppCandidate::new(Source::ProgramFolders, "Tool")
    };
    source.finds(move |_, _| Ok(vec![away.clone()]));
    let service = world.service_with(PATIENCE, vec![Arc::clone(&source) as _]);
    let here = PathBuf::from(&world.data.folder)
        .to_str()
        .unwrap()
        .to_owned();
    let with = |folders: &[&str]| ScanOptions {
        extra_folders: data::texts(folders),
        ..forced()
    };
    let count = |options| service.rescan(options).unwrap().catalog.entries.len();
    assert_eq!(count(with(&["Z:\\", &here])), 1);

    let asked = Arc::new(Mutex::new(Vec::new()));
    let to = Arc::clone(&asked);
    source.finds(move |options, _| {
        to.lock().unwrap().clone_from(&options.extra_folders);
        Ok(Vec::new())
    });
    assert_eq!(count(with(&["Z:\\", &here])), 1);
    // Looking into the other one could take longer than a source may.
    assert_eq!(*asked.lock().unwrap(), std::slice::from_ref(&here));
    // The user has given up on it.
    assert_eq!(count(with(&[&here])), 0);
}
