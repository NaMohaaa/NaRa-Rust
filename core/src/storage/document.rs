//! One JSON file whose value lives in memory and is written shortly after it changes.

use super::file::{self, new_id};
use super::reading;
use crate::log;
use crate::sync::lock;
use reading::{MOST_DROPPED, Reader};
use serde::Serialize;
use serde_json::{Map, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

const QUIET: Duration = Duration::from_millis(400);
/// A slider changes its value all the time; without a limit it would never be saved.
const LONGEST_WAIT: Duration = Duration::from_secs(2);

/// Writes when it is dropped or closed what is not on the disk yet.
pub struct Document<T: Serialize + Send + Sync + 'static>(Arc<Saver<T>>);

struct Saver<T> {
    path: PathBuf,
    /// Never held during disk access.
    waiting: Mutex<Waiting<T>>,
    changed: Condvar,
    /// One writer at a time, in the order in which the values were taken. Knows what must not be lost.
    writing: Mutex<Unread>,
}

/// What was there at the start and could not be read or moved, because something had it locked. Two saves later it would be gone.
#[derive(Default)]
struct Unread {
    /// Where to put the file itself when it is replaced.
    file: Option<PathBuf>,
    /// The ".bak" is needed, because the file itself was of no use.
    backup: bool,
}

struct Waiting<T> {
    value: Option<Arc<T>>,
    since: Instant,
    /// `None` when nobody should write it by itself.
    due: Option<Instant>,
    has_thread: bool,
    is_closed: bool,
}

impl<T: Serialize + Send + Sync + 'static> Document<T> {
    /// With what is in the file, or else in the version before it. The value is `None` when there is neither.
    pub fn open(
        path: PathBuf,
        schema: i32,
        read: impl for<'v> Fn(&mut Reader<'v>, &'v Map<String, Value>) -> T,
    ) -> (Self, Option<T>) {
        let (value, unread) = load(&path, schema, &read);
        let document = Self(Arc::new(Saver {
            path,
            waiting: Mutex::new(Waiting {
                value: None,
                since: Instant::now(),
                due: None,
                has_thread: false,
                is_closed: false,
            }),
            changed: Condvar::new(),
            writing: Mutex::new(unread),
        }));
        (document, value)
    }

    /// Soon, or at once after `close`: whatever still changes while NaRa is closing has nobody to write it later.
    pub fn save(&self, value: Arc<T>) {
        let mut waiting = lock(&self.0.waiting);
        let now = Instant::now();
        if waiting.value.replace(value).is_none() {
            waiting.since = now;
        }
        let mut is_now = waiting.is_closed;
        if !is_now {
            waiting.due = Some((now + QUIET).min(waiting.since + LONGEST_WAIT).max(now));
            if !waiting.has_thread {
                // It ends when nothing is left to write, so that NaRa has none while nothing happens.
                let saver = Arc::clone(&self.0);
                let thread = thread::Builder::new()
                    .name("save".into())
                    .spawn(move || saver.wait_and_write());
                waiting.has_thread = thread.is_ok();
                is_now = thread.is_err();
            }
        }
        drop(waiting);
        if is_now {
            self.0.write();
        }
    }

    /// Returns when everything that was saved so far is on the disk, or could not be written.
    pub fn flush(&self) {
        self.0.write();
    }

    pub fn close(&self) {
        lock(&self.0.waiting).is_closed = true;
        self.0.changed.notify_all();
        self.0.write();
    }
}

impl<T: Serialize + Send + Sync + 'static> Drop for Document<T> {
    fn drop(&mut self) {
        self.close();
    }
}

impl<T: Serialize> Saver<T> {
    fn wait_and_write(&self) {
        let mut waiting = lock(&self.waiting);
        while let Some(due) = waiting.due.filter(|_| !waiting.is_closed) {
            let left = due.saturating_duration_since(Instant::now());
            if left.is_zero() {
                drop(waiting);
                self.write();
                waiting = lock(&self.waiting);
            } else {
                let woken = self.changed.wait_timeout(waiting, left);
                waiting = woken.unwrap_or_else(PoisonError::into_inner).0;
            }
        }
        waiting.has_thread = false;
    }

    fn write(&self) {
        let mut unread = lock(&self.writing);
        let value = {
            let mut waiting = lock(&self.waiting);
            waiting.due = None;
            waiting.value.take()
        };
        let Some(value) = value else {
            return;
        };
        // What was not read goes to its place at once. If it had another name first and could not be moved, the next save would delete it.
        let old = match &unread.file {
            Some(place) => place.clone(),
            None => file::beside(&self.path, ".old"),
        };
        match self.write_through_short_locks(&value, &old) {
            Ok(old) => {
                let old = old.filter(|_| unread.file.take().is_none());
                if let Err(error) = self.keep(old.as_deref(), &mut unread) {
                    log::warn(format_args!(
                        "{} was saved, but not the version before it: {error}",
                        self.path.display()
                    ));
                }
            }
            Err(error) => {
                log::warn(format_args!(
                    "Could not save {}; trying again with the next change: {error}",
                    self.path.display()
                ));
                let mut waiting = lock(&self.waiting);
                waiting.value.get_or_insert(value);
            }
        }
    }

    /// The version before the one that was just saved becomes the ".bak". A ".bak" that was not read is moved away even when there is
    /// none: after a restart nobody would know about it.
    fn keep(&self, old: Option<&Path>, unread: &mut Unread) -> io::Result<()> {
        let backup = file::beside(&self.path, ".bak");
        if unread.backup && backup.exists() {
            file::set_aside(&backup, &file::beside(&backup, ".unread"))?;
        }
        unread.backup = false;
        old.map_or(Ok(()), |old| fs::rename(old, backup))
    }

    /// Virus scanners and programs that keep folders in the cloud open a fresh file for a moment, and then it cannot be replaced.
    fn write_through_short_locks(&self, value: &T, old: &Path) -> io::Result<Option<PathBuf>> {
        for pause in [25, 50, 75] {
            if let Ok(old) = file::save(&self.path, value, old) {
                return Ok(old);
            }
            thread::sleep(Duration::from_millis(pause));
        }
        file::save(&self.path, value, old)
    }
}

/// From the file, or else from the version before it.
fn load<T>(
    path: &Path,
    schema: i32,
    read: &impl for<'v> Fn(&mut Reader<'v>, &'v Map<String, Value>) -> T,
) -> (Option<T>, Unread) {
    let mut unread = Unread::default();
    let damaged = file::beside(path, ".damaged");
    let mut is_stuck = false;
    match read_bytes(path) {
        Ok(None) => {}
        Ok(Some(bytes)) => {
            let value = understand(&bytes, path, path, schema, read);
            if value.is_some() {
                return (value, unread);
            }
            // Moved and not copied: the next save would make the damaged file the ".bak", and the good one would be gone.
            if let Err(error) = file::set_aside(path, &damaged) {
                log::warn(format_args!(
                    "Could not set the damaged {} aside: {error}",
                    path.display()
                ));
                is_stuck = true;
            }
        }
        Err(_) => unread.file = Some(file::beside(path, ".unread")),
    }

    let backup = file::beside(path, ".bak");
    // Left behind when the ".bak" could not be replaced, and newer than that.
    let old = file::beside(path, ".old");
    let mut value = None;
    for older in [&old, &backup] {
        match read_bytes(older) {
            Ok(Some(bytes)) => value = understand(&bytes, older, path, schema, read),
            Ok(None) => {}
            Err(_) => unread.backup |= older == &backup,
        }
        if value.is_some() {
            log::warn(format_args!(
                "{} was missing or unusable; restored from {}",
                path.display(),
                older.display()
            ));
            if older == &old
                && let Err(error) = fs::rename(&old, &backup)
            {
                log::warn(format_args!("Could not rename {}: {error}", old.display()));
            }
            break;
        }
    }
    if is_stuck {
        // There may be a copy of the ".bak" by now, with what could not be read in it.
        let ending = if damaged.exists() {
            format!(".{}", new_id())
        } else {
            String::new()
        };
        unread.file = Some(file::beside(&damaged, &ending));
    }
    (value, unread)
}

/// `None` when there is no such file. An error when something keeps it locked.
fn read_bytes(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut attempt = 1;
    loop {
        // A folder of that name is no file.
        if !path.is_file() {
            return Ok(None);
        }
        match fs::read(path) {
            Ok(bytes) => return Ok(Some(bytes)),
            Err(_) if attempt < 5 => thread::sleep(Duration::from_millis(40)),
            Err(error) => {
                log::warn(format_args!("Could not read {}: {error}", path.display()));
                return Err(error);
            }
        }
        attempt += 1;
    }
}

/// `from` is the file itself or the version before it; copies are named after the file.
fn understand<T>(
    bytes: &[u8],
    from: &Path,
    path: &Path,
    schema: i32,
    read: &impl for<'v> Fn(&mut Reader<'v>, &'v Map<String, Value>) -> T,
) -> Option<T> {
    let (json, mut reader) = reading::parse(bytes)?;
    let root = json.as_object()?;

    // Whatever this version does not understand would be gone after the next save.
    let found = root.get("schema").and_then(Value::as_i64);
    if found != Some(schema.into()) {
        let found = found.map_or("unknown".into(), |number| number.to_string());
        keep_copy(from, path, &format!(".v{found}"));
        log::warn(format_args!(
            "{} has schema {found}, expected {schema}",
            from.display()
        ));
    }

    let value = read(&mut reader, root);
    let dropped = reader.dropped();
    if dropped.len() >= MOST_DROPPED {
        log::warn(format_args!("{} could not be repaired", from.display()));
        return None;
    }
    if !dropped.is_empty() {
        keep_copy(from, path, ".damaged");
        log::warn(format_args!(
            "{}: ignored unusable values at {}",
            from.display(),
            dropped.join(", ")
        ));
    }
    Some(value)
}

fn keep_copy(from: &Path, path: &Path, ending: &str) {
    if let Err(error) = fs::copy(from, file::beside(path, ending)) {
        log::warn(format_args!(
            "Could not keep a copy of {}: {error}",
            from.display()
        ));
    }
}
