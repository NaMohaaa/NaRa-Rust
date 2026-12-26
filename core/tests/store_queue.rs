//! Installing one app after the other. The store in here waits until the test ends an installation.

#![allow(clippy::unwrap_used)]

use nara_core::Cancellation;
use nara_core::store::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(20);
const INSTALLED: StoreResult = StoreResult::Installed {
    needs_restart: false,
};

enum Order {
    Progress(StoreProgress),
    End(StoreResult),
    Panic,
}

/// One installation, as the test sees it.
struct Install {
    id: String,
    accepted: Vec<StoreTerms>,
    to: Sender<Order>,
    /// Says that a progress has been passed on.
    passed: Receiver<()>,
    is_cancelled: Arc<AtomicBool>,
}

impl Install {
    fn progress(&self, progress: StoreProgress) {
        self.to.send(Order::Progress(progress)).unwrap();
        self.passed.recv_timeout(PATIENCE).unwrap();
    }

    fn end(self) {
        self.to.send(Order::End(INSTALLED)).unwrap();
    }
}

struct FakeStore {
    installs: Mutex<Sender<Install>>,
    now: AtomicUsize,
    most_at_once: AtomicUsize,
}

impl AppStore for FakeStore {
    fn install(
        &self,
        id: &str,
        accepted: &[StoreTerms],
        progress: &dyn Fn(StoreProgress),
        cancellation: &Cancellation,
    ) -> StoreResult {
        let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.most_at_once.fetch_max(now, Ordering::SeqCst);
        let (to, orders) = mpsc::channel();
        let (passed_to, passed) = mpsc::channel();
        let is_cancelled = Arc::new(AtomicBool::new(false));
        let install = Install {
            id: id.into(),
            accepted: accepted.to_vec(),
            to,
            passed,
            is_cancelled: Arc::clone(&is_cancelled),
        };
        self.installs.lock().unwrap().send(install).unwrap();
        let result = loop {
            match orders.recv_timeout(Duration::from_millis(2)) {
                Ok(Order::Progress(share)) => {
                    progress(share);
                    let _ = passed_to.send(());
                }
                Ok(Order::End(result)) => break Some(result),
                Ok(Order::Panic) => break None,
                Err(RecvTimeoutError::Disconnected) => break Some(INSTALLED),
                Err(RecvTimeoutError::Timeout) if cancellation.is_cancelled() => {
                    is_cancelled.store(true, Ordering::SeqCst);
                    break Some(StoreResult::Cancelled);
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        };
        self.now.fetch_sub(1, Ordering::SeqCst);
        result.unwrap_or_else(|| panic!("broken"))
    }

    fn open(&self) -> StoreState {
        unimplemented!()
    }
    fn find(&self, _: &[String]) -> Result<Vec<StoreApp>, StoreError> {
        unimplemented!()
    }
    fn search(&self, _: &str) -> Result<Vec<StoreApp>, StoreError> {
        unimplemented!()
    }
    fn installed(&self) -> Result<Vec<StoreApp>, StoreError> {
        unimplemented!()
    }
    fn details(&self, _: &str) -> Result<Option<StoreDetails>, StoreError> {
        unimplemented!()
    }
    fn set_up(&self) -> bool {
        unimplemented!()
    }
}

struct World {
    store: Arc<FakeStore>,
    queue: StoreQueue,
    installs: Receiver<Install>,
    finished: Receiver<Vec<Arc<Job>>>,
}

impl World {
    fn new() -> Self {
        let (to, installs) = mpsc::channel();
        let store = Arc::new(FakeStore {
            installs: Mutex::new(to),
            now: AtomicUsize::new(0),
            most_at_once: AtomicUsize::new(0),
        });
        let queue = StoreQueue::new(Arc::clone(&store) as Arc<dyn AppStore>);
        let (to, finished) = mpsc::channel();
        let to = Mutex::new(to);
        queue.on_finish(move |jobs| to.lock().unwrap().send(Vec::clone(jobs)).unwrap());
        Self {
            store,
            queue,
            installs,
            finished,
        }
    }

    fn add(&self, id: &str) -> Arc<Job> {
        self.queue.add(id, &id.to_uppercase(), Vec::new())
    }

    fn next(&self) -> Install {
        self.installs.recv_timeout(PATIENCE).unwrap()
    }

    #[track_caller]
    fn assert_finished(&self, expected: &[&Arc<Job>]) {
        let jobs = self.finished.recv_timeout(PATIENCE).unwrap();
        let is_same = jobs.len() == expected.len()
            && jobs.iter().zip(expected).all(|(a, b)| Arc::ptr_eq(a, b));
        let ids: Vec<_> = jobs.iter().map(|j| &j.id).collect();
        assert!(is_same, "{ids:?}");
    }

    #[track_caller]
    fn assert_nothing_more(&self) {
        assert!(self.finished.try_recv().is_err());
        assert!(self.installs.try_recv().is_err());
    }
}

#[track_caller]
fn assert_ended(job: &Job, expected: StoreResult) {
    match job.state() {
        JobState::Ended(result, _) => assert_eq!(result, expected),
        state => panic!("{state:?}"),
    }
}

#[test]
fn apps_are_installed_one_at_a_time_in_the_order_they_were_added() {
    let world = World::new();
    let jobs = ["a", "b", "c"].map(|id| world.add(id));
    for id in ["a", "b", "c"] {
        let install = world.next();
        assert_eq!(install.id, id);
        assert!(world.queue.is_busy());
        let running = jobs
            .iter()
            .filter(|j| matches!(j.state(), JobState::Running(_)));
        assert_eq!(running.map(|j| &j.id).collect::<Vec<_>>(), [id]);
        install.end();
    }
    world.assert_finished(&jobs.each_ref());
    jobs.iter().for_each(|job| assert_ended(job, INSTALLED));
    assert_eq!(world.store.most_at_once.load(Ordering::SeqCst), 1);
    assert!(!world.queue.is_busy());
    world.assert_nothing_more();
}

#[test]
fn the_same_app_twice_is_one_job() {
    let world = World::new();
    let first = world.add("Discord.Discord");
    let install = world.next();
    assert!(Arc::ptr_eq(&first, &world.add("discord.DISCORD")));
    let waiting = world.add("b");
    assert!(Arc::ptr_eq(&waiting, &world.add("B")));
    install.end();
    world.next().end();
    world.assert_finished(&[&first, &waiting]);
    world.assert_nothing_more();
}

#[test]
fn the_terms_that_were_shown_reach_the_store() {
    let world = World::new();
    let shown = vec![StoreTerms {
        title: Some("Terms".into()),
        text: Some("Be nice.".into()),
        url: None,
    }];
    let a = world.queue.add("a", "A", shown.clone());
    let b = world.add("b");
    for accepted in [shown, Vec::new()] {
        let install = world.next();
        assert_eq!(install.accepted, accepted);
        install.end();
    }
    world.assert_finished(&[&a, &b]);
}

#[test]
fn an_app_that_waits_can_be_cancelled_and_is_never_started() {
    let world = World::new();
    let [a, b, c] = ["a", "b", "c"].map(|id| world.add(id));
    let install = world.next();
    world.queue.cancel(&b);
    assert_ended(&b, StoreResult::Cancelled);
    install.end();
    let install = world.next();
    assert_eq!(install.id, "c");
    install.end();
    world.assert_finished(&[&a, &b, &c]);
    world.assert_nothing_more();
}

#[test]
fn cancelling_a_download_goes_on_with_the_next() {
    let world = World::new();
    let [a, b] = ["a", "b"].map(|id| world.add(id));
    let install = world.next();
    let half = StoreProgress::Downloading(Some(0.5));
    install.progress(half);
    assert_eq!(a.state(), JobState::Running(half));
    world.queue.cancel(&a);
    // The store ends it by itself, as WinGet does.
    let next = world.next();
    assert!(install.is_cancelled.load(Ordering::SeqCst));
    assert_ended(&a, StoreResult::Cancelled);
    assert_eq!(next.id, "b");
    next.end();
    world.assert_finished(&[&a, &b]);
    assert_ended(&b, INSTALLED);
}

#[test]
fn a_setup_that_writes_files_is_left_to_finish() {
    for phase in [StoreProgress::Installing, StoreProgress::Finishing] {
        let world = World::new();
        let a = world.add("a");
        let install = world.next();
        install.progress(phase);
        world.queue.cancel(&a);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(a.state(), JobState::Running(phase));
        assert!(!install.is_cancelled.load(Ordering::SeqCst));
        install.end();
        world.assert_finished(&[&a]);
        assert_ended(&a, INSTALLED);
        // Too late now.
        world.queue.cancel(&a);
        assert_ended(&a, INSTALLED);
    }
}

#[test]
fn a_failure_or_a_panic_does_not_stop_the_rest() {
    let world = World::new();
    let [a, b, c] = ["a", "b", "c"].map(|id| world.add(id));
    let failed = StoreResult::Failed(StoreError::DownloadFailed);
    world.next().to.send(Order::End(failed)).unwrap();
    world.next().to.send(Order::Panic).unwrap();
    world.next().end();
    world.assert_finished(&[&a, &b, &c]);
    assert_ended(&a, failed);
    assert_ended(&b, StoreResult::Failed(StoreError::Unknown));
    assert_ended(&c, INSTALLED);
    world.assert_nothing_more();
}

#[test]
fn what_is_added_meanwhile_belongs_to_the_same_round() {
    let world = World::new();
    let a = world.add("a");
    let install = world.next();
    let b = world.add("b");
    assert_eq!(b.state(), JobState::Waiting);
    install.end();
    world.next().end();
    world.assert_finished(&[&a, &b]);
    world.assert_nothing_more();

    // A new round starts from nothing.
    let c = world.add("c");
    world.next().end();
    world.assert_finished(&[&c]);
    world.assert_nothing_more();
}

#[test]
fn after_a_failure_the_app_can_be_added_again() {
    let world = World::new();
    let failed = world.add("a");
    assert!(Arc::ptr_eq(&failed, &world.queue.find("A").unwrap()));
    let result = StoreResult::Failed(StoreError::Unfinished);
    world.next().to.send(Order::End(result)).unwrap();
    world.assert_finished(&[&failed]);
    let again = world.add("a");
    assert!(!Arc::ptr_eq(&failed, &again));
    assert!(Arc::ptr_eq(&again, &world.queue.find("a").unwrap()));
    world.next().end();
    world.assert_finished(&[&again]);
    assert_ended(&failed, result);
    assert_ended(&again, INSTALLED);
    assert!(world.queue.find("b").is_none());
}

#[test]
fn every_step_is_announced_and_nothing_after_the_end() {
    let world = World::new();
    let steps = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&steps);
    world.queue.on_change(move |job| {
        let step = match job.state() {
            JobState::Ended(..) => "ended".into(),
            state => format!("{state:?}"),
        };
        seen.lock().unwrap().push(step);
    });
    let first = world.add("first");
    let install = world.next();
    let a = world.add("a");
    steps.lock().unwrap().clear();
    install.end();
    let install = world.next();
    install.progress(StoreProgress::Downloading(Some(0.1)));
    install.progress(StoreProgress::Downloading(Some(0.1)));
    install.progress(StoreProgress::Installing);
    install.end();
    world.assert_finished(&[&first, &a]);
    let expected = [
        "ended",
        "Running(Waiting)",
        "Running(Downloading(Some(0.1)))",
        "Running(Installing)",
        "ended",
    ];
    assert_eq!(*steps.lock().unwrap(), expected);
}

#[test]
fn a_finished_job_is_believed_for_a_few_minutes_only() {
    let world = World::new();
    let job = world.add("a");
    assert!(!job.has_just_installed(Instant::now()));
    world.next().end();
    world.assert_finished(&[&job]);
    assert!(job.has_just_installed(Instant::now()));
    assert!(!job.has_just_installed(Instant::now() + Duration::from_mins(11)));
}

#[test]
fn a_listener_may_cancel_what_it_hears_of() {
    let world = World::new();
    let queue = Arc::new(StoreQueue::new(Arc::clone(&world.store) as _));
    let weak = Arc::downgrade(&queue);
    queue.on_change(move |job| {
        if matches!(
            job.state(),
            JobState::Running(StoreProgress::Downloading(_))
        ) {
            weak.upgrade().unwrap().cancel(job);
        }
    });
    let job = queue.add("a", "a", Vec::new());
    let install = world.next();
    install.progress(StoreProgress::Downloading(Some(0.5)));
    let start = Instant::now();
    while job.is_active() && start.elapsed() < PATIENCE {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_ended(&job, StoreResult::Cancelled);
}

#[test]
fn an_app_can_be_added_again_right_after_it_was_cancelled() {
    let world = World::new();
    let first = world.add("a");
    let install = world.next();
    world.queue.cancel(&first);
    let second = world.add("a");
    assert!(!Arc::ptr_eq(&first, &second));
    drop(install);
    world.next().end();
    world.assert_finished(&[&first, &second]);
    assert_ended(&second, INSTALLED);
}
