use super::web::{self, LOOK, Response, Stop};
use super::{Feed, Source, Update, UpdateError, Version, Web, feed};
use crate::chars;
use crate::log;
use crate::storage::Paths;
use crate::sync::{Cancellation, lock};
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::thread;
use std::time::{Duration, Instant};
use url::Url;

const LARGEST_ANSWER: usize = 2 * 1024 * 1024;
const MOST_REDIRECTS: usize = 5;

/// The only part of NaRa that goes online by itself. It talks to GitHub, and says nothing there but its own name and version. What it
/// does takes seconds, so it is not for the thread that draws the window.
pub struct UpdateService {
    folder: PathBuf,
    current: Version,
    feed: Feed,
    web: Arc<dyn Web>,
    /// How long GitHub may stay silent.
    patience: Duration,
    /// One at a time: the clean-up must not take away what a download is just finishing.
    files: Mutex<()>,
    /// What GitHub said since NaRa started, unlike what an earlier session noted down.
    confirmed: Mutex<Option<Update>>,
}

impl UpdateService {
    pub fn new(paths: &Paths, current: Version, feed: Feed, web: Arc<dyn Web>) -> Self {
        Self {
            folder: paths.updates(),
            current,
            feed,
            web,
            patience: Duration::from_secs(30),
            files: Mutex::default(),
            confirmed: Mutex::default(),
        }
    }

    pub fn with_patience(self, patience: Duration) -> Self {
        Self { patience, ..self }
    }

    fn known_file(&self) -> PathBuf {
        self.folder.join("release.json")
    }

    fn setup_path(&self, update: &Update) -> PathBuf {
        self.folder.join(&update.file_name)
    }

    fn get(
        &self,
        address: &Url,
        accept: Option<&str>,
        cancellation: &Cancellation,
    ) -> Result<Response, UpdateError> {
        let mut headers = vec![("User-Agent", format!("NaRa/{}", self.current))];
        headers.extend(accept.map(|accept| ("Accept", accept.to_owned())));
        web::get(&self.web, address, &headers, self.patience, cancellation)
    }

    /// So that the hint is there again after a restart, without asking GitHub more often. Nothing breaks without it.
    fn remember(&self, json: &[u8]) {
        let saved =
            fs::create_dir_all(&self.folder).and_then(|()| fs::write(self.known_file(), json));
        if let Err(error) = saved {
            log::warn(format_args!("Remembering the update: {error}"));
        }
    }

    /// Fetches and checks the setup, or uses the one that is already there. GitHub has to confirm what comes from `load_known`.
    /// `progress` runs from 0 to 1.
    pub fn download(
        &self,
        update: &Update,
        progress: &dyn Fn(f64),
        cancellation: &Cancellation,
    ) -> Result<(), UpdateError> {
        // What an earlier session noted down is only good for the hint: any program can write to that folder, a setup and its
        // SHA-256 included.
        let is_confirmed = |found: Option<&Update>| found.is_some_and(|f| is_same(f, update));
        // On a line of its own, because `check` takes the lock again.
        let is_known = self.is_confirmed(update);
        if !is_known && !is_confirmed(self.check(cancellation)?.as_ref()) {
            return Err(UpdateError::Replaced);
        }
        let _files = self.wait_for_files(cancellation)?;
        let part = Part(self.folder.join(format!("{}.part", update.file_name)));
        let cannot_save = |error| file_problem(&error, update.size);
        fs::create_dir_all(&self.folder).map_err(cannot_save)?;
        if self.is_complete(update, cancellation)? {
            return Ok(());
        }
        // Setups of other versions and what a crash left behind. A part is not continued: the whole takes a minute, and this is
        // simpler to trust.
        self.delete_files(|_| true).map_err(cannot_save)?;
        let response = self.request(update, cancellation)?;
        self.save(&response, update, &part.0, progress, cancellation)?;
        fs::rename(&part.0, self.setup_path(update)).map_err(cannot_save)?;
        log::info(format_args!("Downloaded {}", update.file_name));
        Ok(())
    }

    /// GitHub said so since NaRa started, and has not taken it back.
    fn is_confirmed(&self, update: &Update) -> bool {
        let confirmed = lock(&self.confirmed);
        confirmed.as_ref().is_some_and(|c| is_same(c, update))
    }

    /// Another download can take minutes, and the user need not wait for it to stop this one.
    fn wait_for_files(
        &self,
        cancellation: &Cancellation,
    ) -> Result<MutexGuard<'_, ()>, UpdateError> {
        loop {
            if cancellation.is_cancelled() {
                return Err(UpdateError::Cancelled);
            }
            match self.files.try_lock() {
                Ok(files) => return Ok(files),
                Err(TryLockError::Poisoned(files)) => return Ok(files.into_inner()),
                Err(TryLockError::WouldBlock) => thread::sleep(LOOK),
            }
        }
    }

    /// Follows GitHub to its storage, one checked step at a time.
    fn request(
        &self,
        update: &Update,
        cancellation: &Cancellation,
    ) -> Result<Response, UpdateError> {
        let mut address = update.address.clone();
        for _ in 0..=MOST_REDIRECTS {
            let response = self.get(&address, None, cancellation)?;
            match response.status {
                200 => return Ok(response),
                301 | 302 | 303 | 307 | 308 => {}
                status => return Err(problem(status)),
            }
            let next = response.location.as_deref();
            let next = next.and_then(|next| address.join(next).ok());
            address = next.ok_or(UpdateError::NotGitHub)?;
            if !feed::is_allowed_redirect(&address) {
                let host = address.host_str().unwrap_or("nowhere");
                log::warn(format_args!(
                    "The download was sent to {host}, which is not GitHub"
                ));
                return Err(UpdateError::NotGitHub);
            }
        }
        Err(UpdateError::NotGitHub)
    }

    fn save(
        &self,
        response: &Response,
        update: &Update,
        part: &Path,
        progress: &dyn Fn(f64),
        cancellation: &Cancellation,
    ) -> Result<(), UpdateError> {
        let size = update.size;
        let mismatch = |detail: String| {
            log::warn(format_args!(
                "The download is not the announced file: {detail}"
            ));
            UpdateError::WrongFile
        };
        // A sign-in page or a file that was replaced since shows here already, before anything is written.
        if let Some(length) = response.length.filter(|&length| length != size) {
            return Err(mismatch(format!("{length} bytes instead of {size}")));
        }

        let cannot_save = |error| file_problem(&error, size);
        let mut target = create(part).map_err(cannot_save)?;
        // Claims the space now, so a full drive is known at the start rather than at the end.
        target.set_len(size).map_err(cannot_save)?;
        let mut hash = Sha256::new();
        let mut done = 0;
        let mut percent = None;
        loop {
            let next = response.next(Instant::now() + self.patience, cancellation);
            let next = next.map_err(|stop| stopped(stop, UpdateError::Interrupted))?;
            let Some(bytes) = next else { break };
            done += bytes.len() as u64;
            if done > size {
                return Err(mismatch(format!("more than {size} bytes")));
            }
            hash.update(&bytes);
            target.write_all(&bytes).map_err(cannot_save)?;
            let now = done * 100 / size;
            if percent != Some(now) {
                percent = Some(now);
                progress(now as f64 / 100.0);
            }
        }
        if done < size {
            return Err(UpdateError::Interrupted);
        }
        target.sync_all().map_err(cannot_save)?;
        if hex(&hash.finalize()) != update.sha256 {
            return Err(mismatch("another SHA-256".into()));
        }
        Ok(())
    }

    fn is_complete(
        &self,
        update: &Update,
        cancellation: &Cancellation,
    ) -> Result<bool, UpdateError> {
        let file = open_shared(&self.setup_path(update));
        let is_it = file.and_then(|mut file| matches(&mut file, update, cancellation));
        if cancellation.is_cancelled() {
            return Err(UpdateError::Cancelled);
        }
        Ok(is_it.unwrap_or(false))
    }

    /// Checks once more what `download` has fetched. Anything that GitHub did not confirm in this session is refused, even if it
    /// lies there complete. `real_path` tells where an open file is, whatever its path says by now.
    pub fn open_setup(
        &self,
        update: &Update,
        real_path: &dyn Fn(&File) -> io::Result<PathBuf>,
        cancellation: &Cancellation,
    ) -> Result<Setup, UpdateError> {
        if !self.is_confirmed(update) {
            return Err(UpdateError::Replaced);
        }
        let cannot_open = |error| {
            log::warn(format_args!("Opening the update: {error}"));
            UpdateError::CannotOpen
        };
        // The folder could be a link, which leads somewhere else a moment later. So the open file itself is asked where it is, and as
        // long as it is open that stays true.
        let mut file = open_shared(&self.setup_path(update)).map_err(cannot_open)?;
        let path = real_path(&file).map_err(cannot_open)?;
        let is_it = matches(&mut file, update, cancellation);
        if cancellation.is_cancelled() {
            return Err(UpdateError::Cancelled);
        }
        if is_it.map_err(cannot_open)? {
            Ok(Setup { path, file })
        } else {
            Err(UpdateError::ChangedHere)
        }
    }

    /// True when a finished download is newer than this version: after an update that means it did not work.
    pub fn has_newer_setup(&self) -> bool {
        let files = fs::read_dir(&self.folder);
        files.is_ok_and(|files| {
            files
                .flatten()
                .any(|file| is_file(&file) && self.is_newer_setup(&file.file_name()))
        })
    }

    fn is_newer_setup(&self, file_name: &OsStr) -> bool {
        let version = file_name.to_str().and_then(feed::version_of_file);
        version.is_some_and(|version| version > self.current)
    }

    /// Deletes what earlier updates left behind.
    pub fn remove_old_files(&self) {
        let _files = match self.files.try_lock() {
            Ok(files) => files,
            Err(TryLockError::Poisoned(files)) => PoisonError::into_inner(files),
            Err(TryLockError::WouldBlock) => return,
        };
        if let Err(error) = self.delete_files(|name| !self.is_newer_setup(name)) {
            log::warn(format_args!("Removing old updates: {error}"));
        }
    }

    /// Only files that NaRa puts there itself, whatever else the folder holds.
    fn delete_files(&self, is_unwanted: impl Fn(&OsStr) -> bool) -> io::Result<()> {
        let files = match fs::read_dir(&self.folder) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            files => files?,
        };
        for file in files {
            let file = file?;
            let name = file.file_name();
            let is_ours = name.to_str().is_some_and(|name| {
                let is_setup = |start: &str| chars::starts_ignoring_case(name, start);
                (is_setup("NaRa-Setup-") || is_setup("NEXUS-Setup-"))
                    && [".exe", ".part"]
                        .iter()
                        .any(|end| chars::ends_ignoring_case(name, end))
            });
            if is_ours && is_file(&file) && is_unwanted(&name) {
                try_delete(&file.path());
            }
        }
        Ok(())
    }
}

impl Source for UpdateService {
    fn current(&self) -> Version {
        self.current
    }

    fn load_known(&self) -> Option<Update> {
        let file = self.known_file();
        let is_usable = |file: &fs::Metadata| file.is_file() && file.len() <= LARGEST_ANSWER as u64;
        fs::metadata(&file).ok().filter(is_usable)?;
        let known = fs::read(&file)
            .map_err(|error| error.to_string())
            .and_then(|json| {
                let parsed = self.feed.parse(&json, self.current);
                parsed.map_err(|_| "it is damaged".into())
            });
        known.unwrap_or_else(|error| {
            log::warn(format_args!(
                "Reading what the last update check found: {error}"
            ));
            None
        })
    }

    fn forget_known(&self) {
        try_delete(&self.known_file());
    }

    fn check(&self, cancellation: &Cancellation) -> Result<Option<Update>, UpdateError> {
        let address = self.feed.latest_release()?;
        let deadline = Instant::now() + self.patience;
        let response = self.get(&address, Some("application/vnd.github+json"), cancellation);
        let response = response.map_err(|error| match error {
            UpdateError::Interrupted => UpdateError::NoConnection,
            error => error,
        })?;
        match response.status {
            200 => {}
            // No release, or a repository that is not public.
            404 => {
                *lock(&self.confirmed) = None;
                self.forget_known();
                return Ok(None);
            }
            status => return Err(problem(status)),
        }

        let mut json = Vec::new();
        while let Some(part) = response
            .next(deadline, cancellation)
            .map_err(|stop| stopped(stop, UpdateError::NoConnection))?
        {
            json.extend(part);
            if json.len() > LARGEST_ANSWER {
                return Err(UpdateError::NotGitHub);
            }
        }
        let update = self.feed.parse(&json, self.current)?;
        lock(&self.confirmed).clone_from(&update);
        if update.is_some() {
            self.remember(&json);
        } else {
            self.forget_known();
        }
        Ok(update)
    }
}

/// A setup that was checked and stays as it is: until this is dropped the file can be started, but nobody can change, rename or
/// delete it or a folder above it.
#[derive(Debug)]
pub struct Setup {
    path: PathBuf,
    #[expect(dead_code, reason = "held open, never read again")]
    file: File,
}

impl Setup {
    /// The only path to start it by. Any other one could lead to another file by now.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn is_file(entry: &fs::DirEntry) -> bool {
    entry.file_type().is_ok_and(|kind| !kind.is_dir())
}

/// The unfinished download, which nobody needs in the end.
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        try_delete(&self.0);
    }
}

/// A corrected description does not make it another update.
fn is_same(confirmed: &Update, update: &Update) -> bool {
    let Update {
        version,
        notes: _,
        file_name,
        address,
        size,
        sha256,
    } = confirmed;
    *version == update.version
        && *file_name == update.file_name
        && *address == update.address
        && *size == update.size
        && *sha256 == update.sha256
}

fn stopped(stop: Stop, broken: UpdateError) -> UpdateError {
    match stop {
        Stop::Cancelled => UpdateError::Cancelled,
        Stop::Broken => broken,
    }
}

fn problem(status: u16) -> UpdateError {
    log::warn(format_args!("GitHub answers with HTTP {status}"));
    match status {
        403 | 429 => UpdateError::Refused,
        404 | 410 => UpdateError::Gone,
        500.. => UpdateError::OutOfOrder,
        _ => UpdateError::NotGitHub,
    }
}

fn file_problem(error: &io::Error, size: u64) -> UpdateError {
    log::warn(format_args!("Saving the update: {error}"));
    match error.kind() {
        // The setup unpacks itself next to that, so ask for more than the file alone needs.
        ErrorKind::StorageFull => UpdateError::NoSpace(((size * 6) >> 20) + 1),
        _ => UpdateError::CannotSave,
    }
}

/// Stops when it is cancelled, and then the answer means nothing.
fn matches(file: &mut File, update: &Update, cancellation: &Cancellation) -> io::Result<bool> {
    if file.metadata()?.len() != update.size {
        return Ok(false);
    }
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    while !cancellation.is_cancelled() {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => hash.update(&buffer[..count]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(hex(&hash.finalize()) == update.sha256)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn try_delete(file: &Path) {
    match fs::remove_file(file) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            log::warn(format_args!("Could not delete {}: {error}", file.display()));
        }
        _ => {}
    }
}

/// Others may read it meanwhile, and nothing else.
fn open_shared(file: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    share(&mut options, 1);
    options.open(file)
}

/// Nobody else may open it meanwhile.
fn create(file: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    share(&mut options, 0);
    options.open(file)
}

#[cfg(windows)]
fn share(options: &mut OpenOptions, mode: u32) {
    std::os::windows::fs::OpenOptionsExt::share_mode(options, mode);
}

#[cfg(not(windows))]
fn share(_: &mut OpenOptions, _: u32) {}
