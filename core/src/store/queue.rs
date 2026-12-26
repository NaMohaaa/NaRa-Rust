use super::{AppStore, StoreError, StoreProgress, StoreResult, StoreTerms};
use crate::chars;
use crate::log;
use crate::sync::{Cancellation, Listeners, lock};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::thread;
use std::time::{Duration, Instant};

/// For a while a finished job knows better than WinGet whether the app is here. After that, somebody may have removed it.
const TRUST: Duration = Duration::from_mins(10);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JobState {
    Waiting,
    Running(StoreProgress),
    Ended(StoreResult, Instant),
}

/// One app on its way to this PC.
pub struct Job {
    pub id: String,
    pub name: String,
    accepted: Vec<StoreTerms>,
    cancellation: Cancellation,
    state: RwLock<JobState>,
}

impl Job {
    pub fn state(&self) -> JobState {
        *self.state.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// What `change` makes of the state, unless it is to stay as it is.
    fn change(&self, change: impl FnOnce(JobState) -> Option<JobState>) -> bool {
        let mut state = self.state.write().unwrap_or_else(PoisonError::into_inner);
        let new = change(*state);
        if let Some(new) = new {
            *state = new;
        }
        new.is_some()
    }

    pub fn is_active(&self) -> bool {
        !matches!(self.state(), JobState::Ended(..))
    }

    /// Still to be installed, and nobody has said otherwise.
    fn is_wanted(&self) -> bool {
        self.is_active() && !self.cancellation.is_cancelled()
    }

    pub fn has_just_installed(&self, now: Instant) -> bool {
        matches!(self.state(), JobState::Ended(StoreResult::Installed { .. }, ended)
            if now.saturating_duration_since(ended) < TRUST)
    }
}

#[derive(Default)]
struct Jobs {
    all: Vec<Arc<Job>>,
    /// Where those begin that were added since the queue was last empty.
    round: usize,
    is_running: bool,
}

impl Jobs {
    fn find(&self, id: &str) -> Option<&Arc<Job>> {
        let mut latest = self.all.iter().rev();
        latest.find(|job| chars::same_ignoring_case(&job.id, id))
    }
}

struct Inner {
    store: Arc<dyn AppStore>,
    jobs: Mutex<Jobs>,
    changed: Listeners<Job>,
    finished: Listeners<Vec<Arc<Job>>>,
}

/// Installs what the user chose, one after the other: two setups at once get in each other's way. Listeners are called on the
/// thread of whoever changed something.
pub struct StoreQueue(Arc<Inner>);

impl StoreQueue {
    pub fn new(store: Arc<dyn AppStore>) -> Self {
        Self(Arc::new(Inner {
            store,
            jobs: Mutex::default(),
            changed: Listeners::new("store job"),
            finished: Listeners::new("store queue"),
        }))
    }

    /// A job was added, moved on or ended.
    pub fn on_change(&self, listener: impl Fn(&Arc<Job>) + Send + Sync + 'static) {
        self.0.changed.add(listener);
    }

    /// Nothing is left to do. With every job since the queue was last empty, also those that were cancelled before their turn.
    pub fn on_finish(&self, listener: impl Fn(&Arc<Vec<Arc<Job>>>) + Send + Sync + 'static) {
        self.0.finished.add(listener);
    }

    pub fn is_busy(&self) -> bool {
        lock(&self.0.jobs).is_running
    }

    /// The latest job for this app, if there was one since NaRa started.
    pub fn find(&self, id: &str) -> Option<Arc<Job>> {
        lock(&self.0.jobs).find(id).cloned()
    }

    /// Asking twice for the same app changes nothing, unless the first time was cancelled: then it is installed after that has ended.
    pub fn add(&self, id: &str, name: &str, accepted: Vec<StoreTerms>) -> Arc<Job> {
        let (job, is_first) = {
            let mut jobs = lock(&self.0.jobs);
            if let Some(same) = jobs.find(id).filter(|job| job.is_wanted()) {
                return Arc::clone(same);
            }
            let job = Arc::new(Job {
                id: id.to_owned(),
                name: name.to_owned(),
                accepted,
                cancellation: Cancellation::default(),
                state: RwLock::new(JobState::Waiting),
            });
            jobs.all.push(Arc::clone(&job));
            (job, !std::mem::replace(&mut jobs.is_running, true))
        };
        self.0.tell(&job);
        if is_first {
            let inner = Arc::clone(&self.0);
            let worker = thread::Builder::new().name("store".into());
            if let Err(error) = worker.spawn(move || inner.run(|job| inner.install(job))) {
                log::error(format_args!("Starting to install: {error}"));
                self.0.run(|_| StoreResult::Failed(StoreError::Unknown));
            }
        }
        job
    }

    pub fn cancel(&self, job: &Arc<Job>) {
        let cancelled = JobState::Ended(StoreResult::Cancelled, Instant::now());
        // Under the lock of the state, so that nobody hears of it any more who has begun to write files.
        let is_news = job.change(|state| match state {
            JobState::Waiting => {
                job.cancellation.cancel();
                Some(cancelled)
            }
            // The store ends it by itself.
            JobState::Running(progress) if progress.can_be_cancelled() => {
                job.cancellation.cancel().then_some(state)
            }
            _ => None,
        });
        if is_news {
            self.0.tell(job);
        }
    }
}

impl Inner {
    fn tell(&self, job: &Arc<Job>) {
        self.changed.tell(|| Arc::clone(job));
    }

    fn run(&self, install: impl Fn(&Arc<Job>) -> StoreResult) {
        while let Some(job) = self.next() {
            self.tell(&job);
            let result = install(&job);
            job.change(|_| Some(JobState::Ended(result, Instant::now())));
            self.tell(&job);
        }
    }

    /// The next one, which counts as running from now on. When there is none, the round is over.
    fn next(&self) -> Option<Arc<Job>> {
        let start = |state| match state {
            JobState::Waiting => Some(JobState::Running(StoreProgress::Waiting)),
            _ => None,
        };
        let done = {
            let mut jobs = lock(&self.jobs);
            let next = jobs.all[jobs.round..].iter().find(|job| job.change(start));
            if let Some(job) = next {
                return Some(Arc::clone(job));
            }
            jobs.is_running = false;
            let done = Arc::new(jobs.all[jobs.round..].to_vec());
            jobs.round = jobs.all.len();
            done
        };
        self.finished.tell(|| Arc::clone(&done));
        None
    }

    fn install(&self, job: &Arc<Job>) -> StoreResult {
        let progress = |new| {
            let is_news = job.change(|state| match state {
                JobState::Running(old) if old != new => Some(JobState::Running(new)),
                _ => None,
            });
            if is_news {
                self.tell(job);
            }
        };
        let install = || {
            self.store
                .install(&job.id, &job.accepted, &progress, &job.cancellation)
        };
        catch_unwind(AssertUnwindSafe(install)).unwrap_or_else(|_| {
            log::error(format_args!("Installing {} failed inside NaRa", job.id));
            StoreResult::Failed(StoreError::Unknown)
        })
    }
}
