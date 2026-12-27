//! When NaRa looks for apps, and what happens with what it finds.

use crate::host::{Host, VERSION};
use crate::notices::Kind;
use crate::{scans, windows};
use nara_core::catalog::{CatalogChange, ScanOptions};
use nara_core::diary::DiaryScan;
use nara_core::language::Value;
use nara_core::model::{Moment, Source, Sources};
use nara_core::packs::{PackApp, PackCollector};
use nara_core::store::{Job, JobState, StoreResult};
use nara_core::{lock, log};
use nara_windows::integration::{DiaryPc, startup_programs};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// "Get apps" tells about its apps itself, when all of them are done.
const QUIET_AFTER_DOWNLOADS: Duration = Duration::from_mins(2);
/// NaRa notices a new app within about a minute. What is not there by then will not come.
const COLLECT_FOR: Duration = Duration::from_mins(5);

pub fn options(host: &Host, force: bool) -> ScanOptions {
    let settings = host.settings.current();
    ScanOptions {
        enabled: settings.sources | Source::Manual,
        extra_folders: settings.extra_folders.clone(),
        manual_apps: host.library.data().manual_apps.clone(),
        shortcut_archive: Some(host.archive.clone()),
        force,
    }
}

/// Waits for the end. Only a scan that the user asked for says how it went.
pub fn rescan(host: &Arc<Host>, force: bool) {
    let change = host.catalog.rescan(options(host, force));
    if !force || host.is_quitting() {
        return;
    }
    match change {
        Some(change) => host.succeed(scans::describe(&change, host.language)),
        None => {
            let text = "The scan didn't finish. Your apps are unchanged.";
            host.fail(host.language.text(text).to_owned());
        }
    }
}

/// Windows updates its own list of apps some seconds after an installation, so NaRa looks again twice before it trusts it.
pub fn on_apps_changed(host: &Arc<Host>) {
    host.catalog.request_scan(options(host, false));
    lock(&host.state).follow_ups = 2;
    host.later("follow-up", Duration::from_secs(15), follow_up);
}

fn follow_up(host: &Arc<Host>) {
    host.catalog.request_scan(options(host, false));
    let mut state = lock(&host.state);
    state.follow_ups = state.follow_ups.saturating_sub(1);
    let is_another = state.follow_ups > 0;
    drop(state);
    if is_another {
        host.later("follow-up", Duration::from_mins(1), follow_up);
    }
}

/// On the thread of the scan.
pub fn on_scanned(host: &Arc<Host>, change: &Arc<CatalogChange>) {
    let known = {
        let mut state = lock(&host.state);
        state.reports = change.reports.clone();
        std::mem::replace(&mut state.known, Arc::clone(&change.catalog))
    };
    // Without a list to compare with, everything looks new.
    let is_first = !host.settings.current().first_run_done || known.entries.is_empty();
    // First with the old list: an app that the user touched since then may be the very one that has just changed its id.
    host.library.reconcile(&known.entries);
    if change.has_changes() {
        take_over(host, change);
    }
    if note_in_diary(host, change) && !host.is_quitting() {
        let mut state = lock(&host.state);
        let is_waiting = state.follow_ups > 0;
        if !is_waiting {
            state.follow_ups = 1;
        }
        drop(state);
        if !is_waiting {
            host.later("follow-up", Duration::from_secs(75), follow_up);
        }
    }
    fill_collections(host);
    host.on_library();
    if is_first {
        host.settings.update(|s| s.first_run_done = true);
    } else {
        announce(host, change);
    }
}

fn take_over(host: &Arc<Host>, change: &CatalogChange) {
    for entry in &change.updated {
        host.icons.invalidate(entry);
        *lock(&host.state)
            .generations
            .entry(entry.id.clone())
            .or_default() += 1;
    }
    host.library.reconcile(&change.catalog.entries);
    // What WinGet said about them before is no longer true.
    host.shop.is_outdated();
    // An updated app gets a new icon file as well, which leaves its old one behind.
    if !change.removed.is_empty() || !change.updated.is_empty() {
        let library = host.library.data();
        let customs: Vec<_> = library
            .apps
            .values()
            .filter_map(|a| a.icon_path.clone())
            .collect();
        host.icons.prune(&change.catalog.entries, &customs);
    }
    log::info(format_args!(
        "Scan {} ms: +{} -{} ~{}, total {}",
        change.time.as_millis(),
        change.added.len(),
        change.removed.len(),
        change.updated.len(),
        change.catalog.entries.len()
    ));
}

/// True when something changed that another scan has to confirm.
fn note_in_diary(host: &Arc<Host>, change: &CatalogChange) -> bool {
    let settings = host.settings.current();
    // There are always Store apps, so an empty list of them is a failure too.
    let answered = change.reports.iter().filter(|report| {
        report.error.is_none() && (report.found > 0 || report.source != Source::AppsFolder)
    });
    let watching_since = lock(&host.state).watching_since;
    host.diary.record(&DiaryScan {
        now: Moment::now(),
        apps: &change.catalog.entries,
        enabled: settings.sources | Source::Manual,
        sources: answered.map(|report| report.source).collect::<Sources>(),
        folders: &settings.extra_folders,
        reader: &VERSION.to_string(),
        startup: startup_programs().as_deref(),
        pc: &DiaryPc::default(),
        watching_since,
    })
}

/// Puts the apps of a pack into a collection, as soon as NaRa finds them.
pub fn collect(host: &Arc<Host>, collector: PackCollector) {
    lock(&host.state)
        .collectors
        .push((Instant::now() + COLLECT_FOR, collector));
    fill_collections(host);
}

/// Packs that were installed with "Also make a collection of it".
fn fill_collections(host: &Arc<Host>) {
    let id_of = |app: &PackApp| host.pack_app_in_library(app);
    // The library is asked while the list is not locked, because it tells everybody about its changes.
    let mut collectors = std::mem::take(&mut lock(&host.state).collectors);
    collectors.retain_mut(|(until, collector)| {
        !collector.collect(&host.library, id_of) && Instant::now() < *until
    });
    lock(&host.state).collectors.append(&mut collectors);
}

fn announce(host: &Arc<Host>, change: &CatalogChange) {
    let ended = lock(&host.state).downloads_ended;
    let is_quiet = ended.is_some_and(|when| when.elapsed() < QUIET_AFTER_DOWNLOADS);
    if host.queue.is_busy() || is_quiet || !host.settings.current().notify_new_apps {
        return;
    }
    let library = host.library.data();
    let new = scans::news(&change.added, &library);
    let Some(text) = scans::announce(&new, host.language) else {
        return;
    };
    if windows::is_main_visible(host) {
        let show = host.language.text("Show");
        host.offer(Kind::Info, &text, show, |host| windows::go(host, "new"));
    } else {
        let title = if new.len() == 1 {
            "New app found"
        } else {
            "New apps found"
        };
        host.notify(host.language.text(title), &text, |host| {
            windows::go(host, "new")
        });
    }
}

pub fn on_downloads_finished(host: &Arc<Host>, jobs: &[Arc<Job>]) {
    lock(&host.state).downloads_ended = Some(Instant::now());
    let (mut done, mut failed, mut needs_restart) = (Vec::new(), Vec::new(), false);
    for job in jobs {
        match job.state() {
            JobState::Ended(
                StoreResult::Installed {
                    needs_restart: restart,
                },
                _,
            ) => {
                done.push(job.name.clone());
                needs_restart |= restart;
            }
            JobState::Ended(StoreResult::Failed(_), _) => failed.push(job.name.clone()),
            _ => {}
        }
    }
    if !done.is_empty() {
        rescan(host, false);
    }
    crate::commands::packs::on_downloads_finished(host);
    host.tell("packs", ());
    if done.is_empty() && failed.is_empty() || host.is_quitting() {
        return;
    }
    let mut parts = Vec::with_capacity(3);
    if !done.is_empty() {
        parts.push(host.say_of(&done, "{0} is installed.", "{0} apps are installed."));
    }
    if !failed.is_empty() {
        parts.push(host.say_of(
            &failed,
            "{0} could not be installed.",
            "{0} apps could not be installed.",
        ));
    }
    if needs_restart {
        parts.push(host.language.text("Restart Windows to finish.").to_owned());
    }
    let text = parts.join(" ");
    if windows::is_main_visible(host) {
        let kind = if failed.is_empty() {
            Kind::Success
        } else {
            Kind::Error
        };
        let show = host.language.text("Show");
        host.offer(kind, &text, show, |host| windows::go(host, "store"));
    } else {
        host.notify(host.language.text("Get apps"), &text, |host| {
            windows::go(host, "store")
        });
    }
}

/// What a source is called in the settings.
pub fn title_of(source: Source) -> &'static str {
    match source {
        Source::AppsFolder => "Windows app list",
        Source::StartMenu => "Start menu",
        Source::Desktop => "Desktop",
        Source::Registry => "Installed programs",
        Source::AppPaths => "App Paths",
        Source::ProgramFolders => "Program folders",
        Source::Games => "Game libraries",
        Source::Manual => "Added by you",
    }
}

/// "{0}: {1}." and the like, when both are names.
pub fn pair(host: &Host, english: &str, a: &str, b: &str) -> String {
    host.language
        .fill(english, &[Value::Text(a), Value::Text(b)])
}
