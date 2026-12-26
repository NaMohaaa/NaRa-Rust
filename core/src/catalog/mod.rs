//! Owns the list of apps. One scan runs at a time; whoever asks meanwhile shares a single scan after it.

mod runner;

use crate::categories;
use crate::discovery::{Context, PathProbe, compare, identical, merge, sort_entries};
use crate::log;
use crate::model::{AppCandidate, AppEntry, Catalog, ManualApp, Moment, Source, Sources};
use crate::storage::{Paths, beside, save_file};
use crate::sync::{Cancellation, Listeners, Shared, lock};
use runner::{Outcome, Runner};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::HashSet;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanOptions {
    pub enabled: Sources,
    pub extra_folders: Vec<String>,
    pub manual_apps: Vec<ManualApp>,
    /// Where "Tidy desktop" keeps shortcuts; scanned as if it were the desktop.
    pub shortcut_archive: Option<String>,
    /// Do not believe earlier results: the "Rescan now" button.
    pub force: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            enabled: Sources::ALL,
            extra_folders: Vec::new(),
            manual_apps: Vec::new(),
            shortcut_archive: None,
            force: false,
        }
    }
}

/// What went wrong in a source, for the log and the settings page.
pub type SourceError = String;

/// One place where applications can be registered. Asked on a thread of its own, which may be given up when it takes too long.
pub trait AppSource: Send + Sync {
    fn kind(&self) -> Source;

    /// A cheap digest of its state. The same as last time means that it is not scanned. `None` means "always scan".
    fn fingerprint(
        &self,
        options: &ScanOptions,
        cancellation: &Cancellation,
    ) -> Result<Option<String>, SourceError>;

    fn scan(
        &self,
        options: &ScanOptions,
        cancellation: &Cancellation,
    ) -> Result<Vec<AppCandidate>, SourceError>;
}

/// Asks the disk. One is made for each scan, so it may remember its answers.
pub trait DiskProbe: PathProbe + Send + Sync {
    /// Whether the drive or server of a path answers, within a few seconds.
    fn is_connected(&self, path: &str) -> bool;
}

/// What one source found, kept for the next scan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    source: Source,
    #[serde(default)]
    fingerprint: Option<String>,
    #[serde(default)]
    candidates: Vec<AppCandidate>,
}

#[derive(Serialize, Deserialize)]
struct ScanCache {
    schema: u32,
    snapshots: Vec<Snapshot>,
}

const CACHE_SCHEMA: u32 = 1;

/// How one source did in one scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceReport {
    pub source: Source,
    pub found: usize,
    pub time: Duration,
    /// Nothing changed there, or its earlier result had to do.
    pub is_from_cache: bool,
    pub error: Option<SourceError>,
}

#[derive(Clone, Debug)]
pub struct CatalogChange {
    pub catalog: Arc<Catalog>,
    pub added: Vec<AppEntry>,
    pub removed: Vec<AppEntry>,
    pub updated: Vec<AppEntry>,
    pub reports: Vec<SourceReport>,
    pub time: Duration,
}

impl CatalogChange {
    pub fn has_changes(&self) -> bool {
        !(self.added.is_empty() && self.removed.is_empty() && self.updated.is_empty())
    }
}

/// One scan, and everybody who waits for it.
struct Job {
    options: Mutex<ScanOptions>,
    /// `None` inside when the scan itself failed.
    result: Mutex<Option<Option<Arc<CatalogChange>>>>,
    is_done: Condvar,
}

impl Job {
    fn new(options: ScanOptions) -> Arc<Self> {
        Arc::new(Self {
            options: Mutex::new(options),
            result: Mutex::default(),
            is_done: Condvar::new(),
        })
    }

    fn finish(&self, result: Option<Arc<CatalogChange>>) {
        *lock(&self.result) = Some(result);
        self.is_done.notify_all();
    }

    fn wait(&self) -> Option<Arc<CatalogChange>> {
        let result = lock(&self.result);
        let result = self.is_done.wait_while(result, |r| r.is_none());
        result
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .flatten()
    }
}

#[derive(Default)]
struct Jobs {
    is_running: bool,
    next: Option<Arc<Job>>,
}

type NewProbe = Box<dyn Fn() -> Arc<dyn DiskProbe> + Send + Sync>;

pub struct CatalogService(Arc<Inner>);

struct Inner {
    paths: Paths,
    runners: Vec<Runner>,
    new_probe: NewProbe,
    time_limit: Duration,
    current: Shared<Catalog>,
    jobs: Mutex<Jobs>,
    scanned: Listeners<CatalogChange>,
    states: Listeners<bool>,
}

impl CatalogService {
    /// Of several sources of one kind only the first is used.
    pub fn new(paths: &Paths, sources: Vec<Arc<dyn AppSource>>, new_probe: NewProbe) -> Self {
        Self::with_time_limit(paths, sources, new_probe, Duration::from_secs(30))
    }

    /// A source that takes longer counts as failed for this scan and keeps what it found before.
    pub fn with_time_limit(
        paths: &Paths,
        mut sources: Vec<Arc<dyn AppSource>>,
        new_probe: NewProbe,
        time_limit: Duration,
    ) -> Self {
        let mut kinds = Vec::new();
        sources.retain(|source| {
            let is_new = !kinds.contains(&source.kind());
            kinds.push(source.kind());
            is_new
        });
        Self(Arc::new(Inner {
            paths: paths.clone(),
            runners: sources.into_iter().map(Runner::new).collect(),
            new_probe,
            time_limit,
            current: Shared::new(Catalog::default()),
            jobs: Mutex::default(),
            scanned: Listeners::new("scan"),
            states: Listeners::new("scan state"),
        }))
    }

    pub fn current(&self) -> Arc<Catalog> {
        self.0.current.get()
    }

    pub fn is_scanning(&self) -> bool {
        lock(&self.0.jobs).is_running
    }

    /// Called on the thread of the scan after each of them, even when nothing changed, and before those who wait get the result.
    pub fn on_scan(&self, listener: impl Fn(&Arc<CatalogChange>) + Send + Sync + 'static) {
        self.0.scanned.add(listener);
    }

    /// Called with whether a scan is running.
    pub fn on_state(&self, listener: impl Fn(bool) + Send + Sync + 'static) {
        self.0
            .states
            .add(move |is_scanning| listener(**is_scanning));
    }

    /// The result of the last session. `false` when there is none that can be used.
    pub fn load_cache(&self) -> bool {
        let Some(cached) = load::<Catalog>(&self.0.paths.catalog()) else {
            return false;
        };
        let mut ids = HashSet::new();
        let is_usable = cached.schema == Catalog::CURRENT_SCHEMA
            && !cached.entries.is_empty()
            && cached.entries.iter().all(|e| ids.insert(&e.id));
        drop(ids);
        if is_usable {
            self.0.current.set(Arc::new(cached));
        }
        is_usable
    }

    /// Scans and waits for the result; `None` when the scan failed as a whole. Not for the thread of the window.
    pub fn rescan(&self, options: ScanOptions) -> Option<Arc<CatalogChange>> {
        self.join(options).wait()
    }

    /// The same without waiting.
    pub fn request_scan(&self, options: ScanOptions) {
        self.join(options);
    }

    fn join(&self, options: ScanOptions) -> Arc<Job> {
        let mut jobs = lock(&self.0.jobs);
        if !jobs.is_running {
            jobs.is_running = true;
            let job = Job::new(options);
            let (inner, first) = (Arc::clone(&self.0), Arc::clone(&job));
            thread::spawn(move || inner.run(first));
            return job;
        }
        if let Some(next) = &jobs.next {
            // The latest settings win, but nobody who asked for a full scan gets less.
            let mut waiting = lock(&next.options);
            let force = options.force || waiting.force;
            *waiting = ScanOptions { force, ..options };
            return Arc::clone(next);
        }
        let job = Job::new(options);
        jobs.next = Some(Arc::clone(&job));
        job
    }
}

impl Inner {
    fn run(&self, first: Arc<Job>) {
        self.states.tell(|| Arc::new(true));
        let mut current = Some(first);
        while let Some(job) = current {
            let options = lock(&job.options).clone();
            let change = catch_unwind(AssertUnwindSafe(|| Arc::new(self.scan(&options))))
                .inspect_err(|_| log::error("A scan failed"))
                .ok();
            current = {
                let mut jobs = lock(&self.jobs);
                let next = jobs.next.take();
                jobs.is_running = next.is_some();
                next
            };
            // Listeners first: whoever waited for the scan may rely on their work being done.
            if let Some(change) = &change {
                self.scanned.tell(|| Arc::clone(change));
            }
            if current.is_none() {
                self.states.tell(|| Arc::new(false));
            }
            job.finish(change);
        }
    }

    fn scan(&self, options: &ScanOptions) -> CatalogChange {
        let start = Instant::now();
        let cache = load::<ScanCache>(&self.paths.scan_cache());
        let cache = cache.filter(|c| c.schema == CACHE_SCHEMA);
        let mut snapshots = cache.map_or_else(Vec::new, |c| c.snapshots);

        let probe = (self.new_probe)();
        let enabled = self
            .runners
            .iter()
            .filter(|r| options.enabled.has(r.kind()));
        let outcomes: Vec<Outcome> = thread::scope(|scope| {
            let running: Vec<_> = enabled
                .map(|runner| {
                    let cached = snapshots.iter().find(|s| s.source == runner.kind());
                    let probe = &probe;
                    let run = move || runner.run(options, cached, probe, self.time_limit);
                    scope.spawn(run)
                })
                .collect();
            running.into_iter().filter_map(|r| r.join().ok()).collect()
        });

        let before = self.current.get();
        let candidates = outcomes.iter().flat_map(|o| o.snapshot.candidates.clone());
        let context = Context {
            now: Moment::now(),
            extra_folders: &options.extra_folders,
            paths: Some(&*probe),
            categorize: Some(&categories::categorize),
        };
        let mut entries = merge(candidates.collect(), &before, &context);
        keep_unknown(&mut entries, &before, &outcomes);

        if outcomes.iter().any(|o| o.is_new) {
            let mut reports = Vec::new();
            for outcome in outcomes {
                snapshots.retain(|s| s.source != outcome.snapshot.source);
                snapshots.push(outcome.snapshot);
                reports.push(outcome.report);
            }
            let schema = CACHE_SCHEMA;
            save(&self.paths.scan_cache(), &ScanCache { schema, snapshots });
            return self.finish(&before, entries, reports, start);
        }
        let reports = outcomes.into_iter().map(|o| o.report).collect();
        self.finish(&before, entries, reports, start)
    }

    fn finish(
        &self,
        before: &Catalog,
        entries: Vec<AppEntry>,
        reports: Vec<SourceReport>,
        start: Instant,
    ) -> CatalogChange {
        let difference = compare(&before.entries, &entries);
        let copy = |entries: Vec<&AppEntry>| entries.into_iter().cloned().collect();
        let (added, removed, updated) = (
            copy(difference.added),
            copy(difference.removed),
            copy(difference.updated),
        );
        let is_identical = identical(&before.entries, &entries);
        let catalog = Arc::new(Catalog {
            last_scan: Moment::now(),
            entries,
            ..Catalog::default()
        });
        self.current.set(Arc::clone(&catalog));
        if !is_identical {
            save(&self.paths.catalog(), &*catalog);
        }
        CatalogChange {
            catalog,
            added,
            removed,
            updated,
            reports,
            time: start.elapsed(),
        }
    }
}

/// A source failed and there was no earlier result: apps only it knew must not look uninstalled.
fn keep_unknown(entries: &mut Vec<AppEntry>, before: &Catalog, outcomes: &[Outcome]) {
    let blind: Vec<Source> = outcomes
        .iter()
        .filter(|o| o.is_blind)
        .map(|o| o.snapshot.source)
        .collect();
    if blind.is_empty() {
        return;
    }
    let known: HashSet<&str> = entries.iter().map(|e| e.id.as_str()).collect();
    let is_unknown =
        |e: &&AppEntry| blind.iter().any(|s| e.sources.has(*s)) && !known.contains(e.id.as_str());
    let unknown: Vec<_> = before.entries.iter().filter(is_unknown).cloned().collect();
    entries.extend(unknown);
    sort_entries(entries);
}

fn load<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?)
        .inspect_err(|e| log::warn(format_args!("{} cannot be read: {e}", path.display())))
        .ok()
}

/// A full disk must not lose the result of the scan; what is in memory is still right.
fn save(path: &Path, value: &impl Serialize) {
    let saved = save_file(path, value, &beside(path, ".old"));
    let saved = saved.and_then(|old| old.map_or(Ok(()), fs::remove_file));
    if let Err(error) = saved {
        log::warn(format_args!(
            "Could not save the result of the scan: {error}"
        ));
    }
}
