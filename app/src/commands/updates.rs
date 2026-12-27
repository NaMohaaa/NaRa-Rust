use super::commands;
use crate::actions;
use crate::host::{FEED, Host, VERSION, own_folder};
use crate::notices::Kind;
use nara_core::language::Value;
use nara_core::updates::{Update, UpdateError};
use nara_core::{Cancellation, lock, log};
use nara_windows::system::real_path;
use nara_windows::updating::run_setup;
use serde::Serialize;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    status: String,
    is_checking: bool,
    can_install: bool,
    /// NaRa cannot be used until it is installed.
    is_required: bool,
    found: Option<Found>,
    /// While one is on its way.
    progress: Option<Progress>,
}

#[derive(Serialize)]
pub struct Found {
    version: String,
    notes: String,
    size: String,
}

/// How far the update is, for the dialog.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    text: String,
    /// From 0 to 1. `None`: it takes as long as it takes.
    share: Option<f64>,
    is_error: bool,
    /// Trying again would bring the same.
    is_outdated: bool,
    /// Closing the dialog no longer stops it.
    is_installing: bool,
}

pub fn shown(host: &Host) -> Shown {
    Shown {
        status: host.monitor.status(host.language),
        is_checking: host.monitor.is_checking(),
        can_install: host.can_update(),
        is_required: host.is_update_required(),
        found: host.monitor.found().map(|update| Found {
            version: update.version.to_string(),
            notes: update.notes.clone(),
            size: megabytes(host, update.size),
        }),
        progress: lock(&host.updating).clone(),
    }
}

const BUSY: &str = "NaRa is still installing apps. Update it when they are done.";

fn megabytes(host: &Host, size: u64) -> String {
    let megabytes = ((size + (1 << 19)) >> 20).max(1);
    let megabytes = i64::try_from(megabytes).unwrap_or(i64::MAX);
    host.language.fill("{0} MB", &[Value::Number(megabytes)])
}

fn say(host: &Host, text: String, share: Option<f64>, is_installing: bool) {
    let progress = Progress {
        text,
        share,
        is_error: false,
        is_outdated: false,
        is_installing,
    };
    *lock(&host.updating) = Some(progress.clone());
    host.tell("updating", progress);
}

/// Why there is no new version now.
enum Stop {
    /// Apps are on their way in or out, and the setup would end them in the middle.
    Busy,
    Error(UpdateError),
}

impl From<UpdateError> for Stop {
    fn from(error: UpdateError) -> Self {
        Self::Error(error)
    }
}

fn install(host: &Arc<Host>, update: &Update, cancellation: &Cancellation) -> Result<(), Stop> {
    let language = host.language;
    let text = host.say("Downloading {0}…", &megabytes(host, update.size));
    say(host, text.clone(), Some(0.0), false);
    let told = std::cell::Cell::new(0.0_f64);
    let progress = |share: f64| {
        // The page need not hear about every packet.
        if share - told.get() >= 0.01 {
            told.set(share);
            say(host, text.clone(), Some(share), false);
        }
    };
    host.updates.download(update, &progress, cancellation)?;
    let setup = host.updates.open_setup(update, &real_path, cancellation)?;
    if cancellation.is_cancelled() {
        return Err(UpdateError::Cancelled.into());
    }
    {
        // Much can have begun while it was downloading. From here on nothing does, see `unless_updating`.
        let _guard = lock(&host.update_work);
        if host.queue.is_busy() || host.burning.is_open() {
            return Err(Stop::Busy);
        }
        host.is_installing_update.store(true, Ordering::Release);
    }
    let text = "Installing. NaRa closes in a moment and opens again by itself.";
    say(host, language.text(text).to_owned(), None, true);
    let ended = run_setup(&setup, &own_folder())?;
    // Normally this is never reached. A setup that says it succeeded gets a moment for its request to quit to arrive.
    if ended.success() {
        thread::sleep(Duration::from_secs(10));
    }
    if host.is_quitting() {
        return Ok(());
    }
    log::warn(format_args!(
        "The setup ended with {ended} and NaRa is still running"
    ));
    Err(UpdateError::NotStarted.into())
}

fn show_error(host: &Arc<Host>, error: UpdateError, was_installing: bool, is_closed: bool) {
    if error.is_outdated() {
        // Should GitHub offer the same again in half an hour, it would not work then either.
        host.monitor.excuse();
        host.monitor.forget();
    }
    let text = if was_installing {
        let text =
            "The update didn't finish. This is still version {0}, with everything as it was.";
        host.say(text, &VERSION.to_string())
    } else {
        error.text(host.language)
    };
    if !is_closed {
        let is_outdated = error.is_outdated();
        let progress = Progress {
            text,
            share: None,
            is_error: true,
            is_outdated,
            is_installing: false,
        };
        host.tell("updating", progress);
    } else if was_installing {
        let again = host.language.text("Try again");
        host.offer(Kind::Error, &text, again, |host| {
            host.tell("open-update", ())
        });
    }
}

commands! {
    fn updates(host) -> Shown { shown(host) }

    fn check_updates(host) { host.monitor.check_now(&Cancellation::default()); }

    /// Downloads the setup and runs it, which closes NaRa and opens the new version. Only after "Update now".
    fn update_now(host) {
        let Some(update) = host.monitor.found().filter(|_| host.can_update()) else { return };
        // The setup would end them in the middle.
        if host.queue.is_busy() || host.burning.is_busy() {
            return host.inform(host.language.text(BUSY).to_owned());
        }
        let cancellation = Arc::new(Cancellation::default());
        {
            let mut work = lock(&host.update_work);
            if work.is_some() {
                return;
            }
            *work = Some(Arc::clone(&cancellation));
        }
        let result = install(host, &update, &cancellation);
        *lock(&host.update_work) = None;
        *lock(&host.updating) = None;
        let was_installing = host.is_installing_update.swap(false, Ordering::AcqRel);
        match result {
            Ok(()) | Err(Stop::Error(UpdateError::Cancelled)) => {}
            Err(Stop::Busy) => {
                log::info("The update waits until no app is on its way");
                host.tell("updating", ());
                host.inform(host.language.text(BUSY).to_owned());
            }
            Err(Stop::Error(error)) => {
                log::warn(format_args!("Updating: {error:?}"));
                show_error(host, error, was_installing, cancellation.is_cancelled());
            }
        }
    }

    /// The dialog was closed. What is being installed goes on.
    fn update_stop(host) {
        if let Some(work) = &*lock(&host.update_work) {
            work.cancel();
        }
    }

    /// It did not work, and the user wants to go on with this version for now.
    fn update_excuse(host) { host.monitor.excuse(); }

    fn open_download_page(host) { actions::open_link(host, &FEED.download_page()); }

    fn open_source_page(host) {
        actions::open_link(host, &format!("https://github.com/{}", FEED.repository));
    }
}
