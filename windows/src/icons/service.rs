use super::extractor::{Outcome, extract};
use super::request::IconRequest;
use crate::system::Apartment;
use nara_core::chars::is_blank;
use nara_core::log;
use nara_core::model::AppEntry;
use nara_core::storage::Paths;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use std::{fs, thread};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

/// Pixels on each side of a finished icon.
pub const ICON_SIDE: usize = 128;

const WORKERS: usize = 2;
/// Afterwards a thread without work ends.
const IDLE: Duration = Duration::from_secs(15);
const RETRY_AFTER: Duration = Duration::from_secs(5 * 60);
const NONE_IS_VALID: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// What is younger may belong to an app that whoever cleans up has not heard of yet.
const GRACE: Duration = Duration::from_secs(10 * 60);

const ICON: &str = "png";
/// An empty file with this ending means "looked, and found nothing", so that nobody looks at every start.
const NONE: &str = "none";
const UNFINISHED: &str = "tmp";

type Done = Box<dyn FnOnce(Option<PathBuf>) + Send>;

/// Makes the icons of the apps, as PNG files. Each is named after everything that decides how it looks, so that an app that was updated
/// simply gets a new file, and nobody has to keep a list.
#[derive(Clone)]
pub struct IconService(Arc<Shared>);

struct Shared {
    folder: PathBuf,
    grace: Duration,
    generations: Mutex<HashMap<String, u32>>,
    failed: Mutex<HashMap<String, Instant>>,
    queue: Mutex<Queue>,
    wake: Condvar,
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<IconRequest>,
    /// Everybody who wants the same icon, from the request until it is done.
    wanted: HashMap<String, Vec<Done>>,
    workers: usize,
    idle: usize,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl IconService {
    pub fn new(paths: &Paths) -> Self {
        Self::with_grace(paths, GRACE)
    }

    pub(super) fn with_grace(paths: &Paths, grace: Duration) -> Self {
        Self(Arc::new(Shared {
            folder: paths.icons(),
            grace,
            generations: Mutex::default(),
            failed: Mutex::default(),
            queue: Mutex::default(),
            wake: Condvar::new(),
        }))
    }

    /// Something that changes when the icon will look different. Looks at a few files, so it is not for the thread of the window.
    pub fn version(&self, entry: &AppEntry, custom: Option<&str>) -> String {
        let requests = self.0.requests(entry, custom);
        requests
            .front()
            .map(|request| request.key.clone())
            .unwrap_or_default()
    }

    /// Finds the icon or makes it: the picture that the user has picked, or else the app's own. The answer can come at once, or later on
    /// another thread. `None` means that the app has none.
    pub fn get(
        &self,
        entry: &AppEntry,
        custom: Option<&str>,
        done: impl FnOnce(Option<PathBuf>) + Send + 'static,
    ) {
        let requests = self.0.requests(entry, custom);
        self.0.find(requests, Box::new(done));
    }

    /// The icon is made anew when it is wanted the next time.
    pub fn invalidate(&self, entry: &AppEntry) {
        let old = self.0.request(entry).key;
        *lock(&self.0.generations)
            .entry(entry.id.clone())
            .or_default() += 1;
        lock(&self.0.failed).remove(&old);
        for ending in [ICON, NONE] {
            delete(&self.0.file(&old, ending));
        }
    }

    /// Deletes the files that none of these apps and pictures needs.
    pub fn prune(&self, entries: &[AppEntry], customs: &[String]) {
        let Ok(files) = fs::read_dir(&self.0.folder) else {
            return;
        };
        let customs = customs
            .iter()
            .filter_map(|custom| IconRequest::custom(custom));
        let wanted = entries
            .iter()
            .map(|entry| self.0.request(entry))
            .chain(customs);
        let wanted: HashSet<_> = wanted.map(|request| request.key).collect();
        let now = SystemTime::now();
        let is_old = |file: &Path| {
            let written = fs::metadata(file).and_then(|details| details.modified());
            let age = written.ok().and_then(|time| now.duration_since(time).ok());
            age.is_some_and(|age| age >= self.0.grace)
        };
        let is_unused = |file: &PathBuf| match file.extension().and_then(OsStr::to_str) {
            Some(UNFINISHED) => true,
            Some(ICON | NONE) => {
                let key = file.file_stem().and_then(OsStr::to_str);
                key.is_some_and(|key| !wanted.contains(key))
            }
            _ => false,
        };
        let files = files.flatten().map(|file| file.path());
        let unused = files.filter(|file| is_unused(file) && is_old(file));
        let count = unused.filter(|file| delete(file)).count();
        if count > 0 {
            log::info(format_args!("Removed {count} unused icons"));
        }
    }
}

fn delete(file: &Path) -> bool {
    match fs::remove_file(file) {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => {
            log::warn(format_args!("Cannot delete {}: {error}", file.display()));
            false
        }
    }
}

impl Shared {
    fn request(&self, entry: &AppEntry) -> IconRequest {
        let generation = lock(&self.generations).get(&entry.id).copied();
        IconRequest::of(entry, generation.unwrap_or(0))
    }

    fn requests(&self, entry: &AppEntry, custom: Option<&str>) -> VecDeque<IconRequest> {
        let custom = custom.filter(|custom| !is_blank(Some(custom)));
        let custom = custom.and_then(IconRequest::custom);
        custom.into_iter().chain([self.request(entry)]).collect()
    }

    fn file(&self, key: &str, ending: &str) -> PathBuf {
        self.folder.join(format!("{key}.{ending}"))
    }

    fn is_known_to_have_none(&self, key: &str) -> bool {
        let note = fs::metadata(self.file(key, NONE)).and_then(|details| details.modified());
        let age = note.ok().map(|time| time.elapsed().unwrap_or_default());
        let has_failed = lock(&self.failed)
            .get(key)
            .is_some_and(|t| t.elapsed() < RETRY_AFTER);
        has_failed || age.is_some_and(|age| age < NONE_IS_VALID)
    }

    /// Goes on with the next request when one leads to nothing.
    fn find(self: &Arc<Self>, mut requests: VecDeque<IconRequest>, done: Done) {
        while let Some(request) = requests.pop_front() {
            let icon = self.file(&request.key, ICON);
            if icon.is_file() {
                return done(Some(icon));
            }
            if !self.is_known_to_have_none(&request.key) {
                let shared = Arc::clone(self);
                return self.order(
                    request,
                    Box::new(move |icon| match icon {
                        Some(icon) => done(Some(icon)),
                        None => shared.find(requests, done),
                    }),
                );
            }
        }
        done(None);
    }

    fn order(self: &Arc<Self>, request: IconRequest, done: Done) {
        let mut queue = lock(&self.queue);
        let wanted = queue.wanted.entry(request.key.clone()).or_default();
        wanted.push(done);
        if wanted.len() > 1 {
            return;
        }
        queue.waiting.push_back(request);
        if queue.waiting.len() <= queue.idle {
            self.wake.notify_one();
        } else if queue.workers < WORKERS {
            queue.workers += 1;
            let shared = Arc::clone(self);
            thread::spawn(move || shared.work());
        }
    }

    fn next(&self) -> Option<IconRequest> {
        let mut queue = lock(&self.queue);
        loop {
            // The newest first: that is what the user looks at right now.
            if let Some(request) = queue.waiting.pop_back() {
                return Some(request);
            }
            queue.idle += 1;
            let woken = self.wake.wait_timeout(queue, IDLE);
            let (guard, time) = woken.unwrap_or_else(PoisonError::into_inner);
            queue = guard;
            queue.idle -= 1;
            if time.timed_out() && queue.waiting.is_empty() {
                queue.workers -= 1;
                return None;
            }
        }
    }

    fn work(self: Arc<Self>) {
        // SAFETY: the handle always means the thread that asks.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
        // Extensions that draw icons are written for threads of this kind. Without it they only find less.
        let _apartment = Apartment::enter();
        while let Some(request) = self.next() {
            let icon = self.make(&request).unwrap_or_else(|error| {
                log::warn(format_args!("Cannot make an icon: {error}"));
                lock(&self.failed).insert(request.key.clone(), Instant::now());
                None
            });
            let wanted = lock(&self.queue).wanted.remove(&request.key);
            for done in wanted.into_iter().flatten() {
                done(icon.clone());
            }
        }
    }

    fn make(&self, request: &IconRequest) -> io::Result<Option<PathBuf>> {
        let icon = self.file(&request.key, ICON);
        // Another one may have finished it in the meantime.
        if icon.is_file() {
            return Ok(Some(icon));
        }
        match extract(request, ICON_SIDE) {
            Outcome::Icon(picture) => {
                self.write(&icon, &picture.to_png()?)?;
                return Ok(Some(icon));
            }
            Outcome::Nothing => self.write(&self.file(&request.key, NONE), &[])?,
            Outcome::Unclear => {
                lock(&self.failed).insert(request.key.clone(), Instant::now());
            }
        }
        Ok(None)
    }

    /// Nobody ever sees half a file.
    fn write(&self, file: &Path, content: &[u8]) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let unfinished = file.with_extension(format!("{}.{UNFINISHED}", std::process::id()));
        fs::write(&unfinished, content)?;
        fs::rename(&unfinished, file)
    }
}
