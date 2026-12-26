use super::{AppSource, DiskProbe, ScanOptions, Snapshot, SourceError, SourceReport};
use crate::chars::same_ignoring_case;
use crate::discovery::is_under;
use crate::log;
use crate::model::{AppCandidate, Source};
use crate::sync::{Cancellation, lock};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// A source that ignores that its time is up is given up after this.
const GRACE: Duration = Duration::from_secs(1);

/// What one source contributed to one scan.
pub struct Outcome {
    pub snapshot: Snapshot,
    pub report: SourceReport,
    /// The snapshot is another one than before.
    pub is_new: bool,
    /// The source failed, and there was no earlier result to fall back to: its apps are unknown, not gone.
    pub is_blind: bool,
}

/// Runs a source on a thread of its own and shields the scan from its failures and hangs.
pub struct Runner {
    source: Arc<dyn AppSource>,
    /// Closes when the thread of the last run has ended.
    previous: Mutex<Option<Receiver<()>>>,
}

impl Runner {
    pub fn new(source: Arc<dyn AppSource>) -> Self {
        Self {
            source,
            previous: Mutex::default(),
        }
    }

    pub fn kind(&self) -> Source {
        self.source.kind()
    }

    pub fn run(
        &self,
        options: &ScanOptions,
        cached: Option<&Snapshot>,
        probe: &Arc<dyn DiskProbe>,
        time_limit: Duration,
    ) -> Outcome {
        let start = Instant::now();
        let result = self.find(options, cached, probe, time_limit);
        let (snapshot, is_new, is_from_cache, error) = match result {
            Ok(Some(new)) => (new, true, false, None),
            Ok(None) => (self.or_empty(cached), false, true, None),
            Err(error) => {
                log::warn(format_args!("Source {:?} failed: {error}", self.kind()));
                // Without a fingerprint the next scan tries again instead of believing the old result.
                let old = Snapshot {
                    fingerprint: None,
                    ..self.or_empty(cached)
                };
                let is_new = cached.is_some_and(|c| c.fingerprint.is_some());
                (old, is_new, cached.is_some(), Some(error))
            }
        };
        Outcome {
            report: SourceReport {
                source: self.kind(),
                found: snapshot.candidates.len(),
                time: start.elapsed(),
                is_from_cache,
                error,
            },
            is_blind: cached.is_none() && !is_new,
            snapshot,
            is_new,
        }
    }

    fn or_empty(&self, cached: Option<&Snapshot>) -> Snapshot {
        cached.cloned().unwrap_or_else(|| Snapshot {
            source: self.kind(),
            fingerprint: None,
            candidates: Vec::new(),
        })
    }

    /// `None` when nothing changed since `cached`.
    fn find(
        &self,
        options: &ScanOptions,
        cached: Option<&Snapshot>,
        probe: &Arc<dyn DiskProbe>,
        time_limit: Duration,
    ) -> Result<Option<Snapshot>, SourceError> {
        // A run that was given up may still be winding down; two at once would only make a hang worse.
        let mut previous = lock(&self.previous);
        if let Some(ended) = previous.take()
            && ended.recv_timeout(time_limit) == Err(RecvTimeoutError::Timeout)
        {
            *previous = Some(ended);
            return Err("still busy with an earlier scan".into());
        }

        let (to_done, done) = mpsc::sync_channel(1);
        let (to_ended, ended) = mpsc::channel();
        *previous = Some(ended);
        let cancellation = Arc::new(Cancellation::default());
        let run = Run {
            source: Arc::clone(&self.source),
            options: options.clone(),
            cached: cached.cloned(),
            probe: Arc::clone(probe),
            cancellation: Arc::clone(&cancellation),
        };
        let work = move || {
            let found = catch_unwind(AssertUnwindSafe(|| run.run()));
            let _ = to_done.send(found.unwrap_or_else(|_| Err("it crashed".into())));
            drop(to_ended);
        };
        let name = format!("NaRa scan {:?}", self.kind());
        let thread = thread::Builder::new().name(name).spawn(work);
        thread.map_err(|error| error.to_string())?;

        let found = done.recv_timeout(time_limit).or_else(|_| {
            cancellation.cancel();
            done.recv_timeout(GRACE)
        });
        match found {
            Ok(found) if !cancellation.is_cancelled() => found,
            _ => Err(format!("timed out after {} s", time_limit.as_secs())),
        }
    }
}

struct Run {
    source: Arc<dyn AppSource>,
    options: ScanOptions,
    cached: Option<Snapshot>,
    probe: Arc<dyn DiskProbe>,
    cancellation: Arc<Cancellation>,
}

impl Run {
    fn run(self) -> Result<Option<Snapshot>, SourceError> {
        let kind = self.source.kind();
        // Listing a folder on a server that is off would use up all the time, and nothing else would be found.
        let is_here =
            |folder: &String| kind != Source::ProgramFolders || self.probe.is_connected(folder);
        let (here, away): (Vec<_>, Vec<_>) = self
            .options
            .extra_folders
            .iter()
            .cloned()
            .partition(is_here);
        let options = ScanOptions {
            extra_folders: here,
            ..self.options.clone()
        };
        let state = self.source.fingerprint(&options, &self.cancellation)?;
        let mut fingerprint =
            state.map(|state| format!("{}:{state}|{}", *THIS_BUILD, away.join("|")));
        if !options.force
            && fingerprint.is_some()
            && self.cached.as_ref().map(|c| &c.fingerprint) == Some(&fingerprint)
        {
            return Ok(None);
        }

        let mut found = self.source.scan(&options, &self.cancellation)?;
        let before = self.cached.as_ref().map_or(&[][..], |c| &c.candidates);
        if found.iter().any(|c| c.is_unread) {
            for unread in found.iter_mut().filter(|c| c.is_unread) {
                let old = before.iter().find(|o| o.origin_path == unread.origin_path);
                if let Some(old) = old {
                    unread.clone_from(old);
                }
            }
            // The file will look the same when it can be read, so only trying again helps.
            fingerprint = None;
        }
        self.keep_disconnected(&mut found, before);
        Ok(Some(Snapshot {
            source: kind,
            fingerprint,
            candidates: found,
        }))
    }

    /// A game library or folder on an unplugged drive or a server that is off cannot be listed, which is not the same as being
    /// empty. Whatever was found there last time stays until it is back.
    fn keep_disconnected(&self, found: &mut Vec<AppCandidate>, before: &[AppCandidate]) {
        // The other sources take their list from the system drive; only what a shortcut points at may be away.
        let is_wanted = |origin: &str| match self.source.kind() {
            Source::Games => true,
            Source::ProgramFolders => {
                let mut folders = self.options.extra_folders.iter();
                folders.any(|folder| is_under(origin, folder))
            }
            Source::Desktop => {
                let archive = self.options.shortcut_archive.as_ref();
                archive.is_some_and(|archive| is_under(origin, archive))
            }
            _ => false,
        };
        for old in before {
            let Some(origin) = old.origin_path.as_deref() else {
                continue;
            };
            let is_same = |new: &AppCandidate| {
                let new = new.origin_path.as_deref();
                new.is_some_and(|new| same_ignoring_case(new, origin))
            };
            if is_wanted(origin) && !self.probe.is_connected(origin) && !found.iter().any(is_same) {
                found.push(old.clone());
            }
        }
    }
}

/// Another build may read the same files differently, so its first scan does not use what an older one found.
static THIS_BUILD: LazyLock<String> = LazyLock::new(|| {
    let file = std::env::current_exe().and_then(std::fs::metadata);
    let written = file.and_then(|f| Ok((f.len(), f.modified()?)));
    written.map_or_else(
        |_| env!("CARGO_PKG_VERSION").to_owned(),
        |(length, time)| {
            let time = time
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            format!("{length:x}-{:x}", time.as_millis())
        },
    )
});
