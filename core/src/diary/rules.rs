//! Decides what of a scan goes into the diary. Rather nothing than something that is not true: an app is only new if everything says
//! that it was not there before, and only removed once its program is gone.

use super::{DiaryData, DiaryEntry, DiaryKind, KnownApp, KnownStart, versions};
use crate::chars::{self, same_ignoring_case};
use crate::discovery::{
    NameKey, PathProbe, PathState, exe_keys, extension, file_name, folder, install_root_of_folder,
    is_under, is_windows_path, normalize, same_path, same_publisher,
};
use crate::library::query::is_nara;
use crate::library::rules::unique_by;
use crate::model::{AppEntry, Moment, Source, Sources};
use std::borrow::Cow;
use std::cell::OnceCell;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use time::Duration;

/// What changed has to look the same in a second scan after this time: setups come and go in several steps.
pub const SETTLE: Duration = Duration::seconds(50);
/// Back within this time, an app was replaced and not removed.
pub(super) const RETURN: Duration = Duration::hours(1);
/// After such a pause the day that Windows knows says more than the moment NaRa looked.
const LONG_PAUSE: Duration = Duration::hours(12);
/// After such a pause nobody can say at what time something changed. NaRa looks every hour, unless told otherwise.
const PAUSE: Duration = Duration::hours(3);
const YEARS_KEPT: i32 = 2;
pub const ENTRIES_KEPT: usize = 3000;

/// Registered to start with Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupProgram {
    /// Where it is registered; stays the same while the program moves or is switched off.
    pub key: String,
    /// What the registration is called, which only programmers care about.
    pub name: String,
    pub path: Option<String>,
    pub arguments: Option<String>,
    /// Not switched off in Task Manager.
    pub is_allowed: bool,
}

/// What the diary asks about files and disks.
pub trait ThisPc: PathProbe {
    /// When a file or folder was created. Many setups give their files the day they were built, but never the folders.
    fn created_at(&self, _path: &str) -> Option<Moment> {
        None
    }

    /// What a program calls itself. Only asked about programs that belong to no app.
    fn describe(&self, _program: &str) -> Option<String> {
        None
    }

    /// What tells one disk from another. `None` for the one with Windows, and if it is not known.
    fn disk_of(&self, _path: &str) -> Option<String> {
        None
    }
}

/// What one scan has found, and what it could look at.
#[derive(Clone, Copy)]
pub struct DiaryScan<'a> {
    pub now: Moment,
    pub apps: &'a [AppEntry],
    /// Those the user wants searched.
    pub enabled: Sources,
    /// Those of them that answered.
    pub sources: Sources,
    pub folders: &'a [String],
    /// The version of NaRa: a newer one may find more, or read names and versions from other places.
    pub reader: &'a str,
    /// `None` if they could not be read.
    pub startup: Option<&'a [StartupProgram]>,
    pub pc: &'a dyn ThisPc,
    /// NaRa has been told about every change since then. `None` if it is not.
    pub watching_since: Option<Moment>,
}

/// `is_own_work` tells whether NaRa has just added or removed an app of this name.
pub fn compare(
    before: &DiaryData,
    scan: &DiaryScan,
    is_own_work: &dyn Fn(&str, DiaryKind) -> bool,
) -> DiaryData {
    let before = &*with_clock_put_right(before, scan.now);
    let mut comparison = Comparison {
        before,
        scan,
        is_own_work,
        now: scan.now,
        since: before.since.unwrap_or(scan.now),
        // The clock may have been set back.
        last_scan: before
            .since
            .map_or(scan.now, |_| before.last_scan.min(scan.now)),
        is_new_reader: before.reader != scan.reader,
        entries: Cow::Borrowed(before.entries.as_slice()),
        apps: Vec::with_capacity(before.apps.len() + 8),
        proofs: HashSet::new(),
        told: HashSet::new(),
    };
    comparison.compare_apps();
    let startup = match scan.startup {
        Some(programs) => Some(comparison.compare_startup(programs)),
        None => before.startup.clone(),
    };

    let entries = match comparison.entries {
        Cow::Borrowed(_) => Arc::clone(&before.entries),
        Cow::Owned(mut entries) => {
            let oldest = scan.now.add_years(-YEARS_KEPT);
            entries.retain(|e| e.when >= oldest);
            entries.sort_by_key(|e| Reverse(e.when));
            entries.truncate(ENTRIES_KEPT);
            Arc::new(entries)
        }
    };
    DiaryData {
        schema: before.schema,
        since: Some(comparison.since),
        last_scan: scan.now,
        // Switched off counts as never seen: what it finds after it was switched on again may be old. One that only failed does not.
        sources: (before.sources & scan.enabled) | scan.sources,
        folders: scan.folders.to_vec(),
        reader: scan.reader.into(),
        entries,
        apps: comparison.apps,
        startup,
    }
}

/// Something was noticed so recently that it still needs a second look.
pub fn is_waiting(data: &DiaryData) -> bool {
    let is_recent = |noticed: Option<Moment>| {
        noticed.is_some_and(|at| at <= data.last_scan && data.last_scan - at < SETTLE)
    };
    let mut apps = data.apps.iter();
    let mut starts = data.startup.iter().flatten();
    apps.any(|a| is_recent(a.new) || !a.is_removed && is_recent(a.missing))
        || starts.any(|s| is_recent(s.changed))
}

/// The clock was ahead and has been put right: what was noticed "later" than now would wait until then.
fn with_clock_put_right(data: &DiaryData, now: Moment) -> Cow<'_, DiaryData> {
    let is_ahead = |time: Option<Moment>| time.is_some_and(|t| t > now);
    let mut apps = data.apps.iter();
    let mut starts = data.startup.iter().flatten();
    if !apps.any(|a| is_ahead(a.new) || is_ahead(a.missing) || is_ahead(a.unlisted))
        && !starts.any(|s| is_ahead(s.changed))
    {
        return Cow::Borrowed(data);
    }
    let put_right = |time: &mut Option<Moment>| *time = time.map(|t| t.min(now));
    let mut data = data.clone();
    for app in &mut data.apps {
        put_right(&mut app.new);
        put_right(&mut app.missing);
        put_right(&mut app.unlisted);
    }
    for start in data.startup.iter_mut().flatten() {
        put_right(&mut start.changed);
    }
    Cow::Owned(data)
}

/// Apps and games that are on this PC, but not NaRa, the tools of Windows, links, or what the user only added to NaRa.
fn is_listed(e: &AppEntry) -> bool {
    let place = || {
        let file = e.target_path.as_deref().or(e.install_location.as_deref());
        file.or_else(|| manifest(e))
    };
    e.kind.is_app_or_game()
        && !e.sources.without(Source::Manual.into()).is_none()
        && (e.is_packaged() || place().is_some_and(|place| !is_windows_path(place)))
        && !is_nara(e)
}

/// The file or folder that disappears together with the app. A Store app has none, and Squirrel leaves its Update.exe behind; for
/// those the lists of Windows have to do.
fn proof_of(e: &AppEntry) -> Option<&str> {
    if e.is_packaged() {
        return None;
    }
    // Steam and Epic often leave files in the folder of a game, but never its manifest.
    if let Some(manifest) = manifest(e) {
        return Some(manifest);
    }
    let Some(target) = e.target_path.as_deref() else {
        return e.install_location.as_deref();
    };
    if same_ignoring_case(file_name(target), "update.exe") {
        return None;
    }
    // "RiotClientServices.exe --launch-product=valorant": that program stays, the folder of the game does not.
    let own_folder = e.install_location.as_deref();
    let own_folder = own_folder.filter(|f| e.arguments.is_some() && !is_under(target, f));
    own_folder.or(Some(target))
}

fn manifest(e: &AppEntry) -> Option<&str> {
    let is_manifest = |path: &str| matches!(&*extension(path), ".acf" | ".item" | ".appref-ms");
    let mut paths = e.origin_paths.iter().map(String::as_str);
    paths.find(|path| is_manifest(path))
}

/// The date in the lists of Windows. For other apps it is that of a file or folder; setups write a day without a time.
fn windows_date(entry: &AppEntry) -> Option<Moment> {
    let is_day = |time: &Moment| time.wall().time() == time::Time::MIDNIGHT;
    entry
        .installed_at
        .filter(|t| entry.is_packaged() || entry.sources.has(Source::Registry) && is_day(t))
}

/// How much is known about the time of a change.
#[derive(Clone, Copy)]
enum When {
    /// Its beginning.
    Day(Moment),
    /// Noticed at that time. If NaRa had not looked for long, it happened somewhere between that look and this one.
    Noticed(Moment, Option<Moment>),
}

/// A known app that the scan did not find under its id.
struct Gone<'a> {
    app: &'a KnownApp,
    /// In the form that can be compared.
    proof: Option<String>,
    base_name: OnceCell<String>,
}

impl<'a> Gone<'a> {
    fn new(app: &'a KnownApp) -> Self {
        Self {
            app,
            proof: app.proof.as_deref().map(normalize),
            base_name: OnceCell::new(),
        }
    }

    fn has_file_of(&self, entry: &AppEntry, proof: Option<&str>) -> bool {
        let family = &self.app.package_family;
        *family == entry.package_family_name
            && (family.is_some() || proof.is_some() && self.proof.as_deref() == proof)
    }

    fn has_name_of(&self, entry: &AppEntry, base_name: &str) -> bool {
        let (mine, theirs) = (&self.app.publisher, &entry.publisher);
        let my_name = || {
            self.base_name
                .get_or_init(|| NameKey::of(&self.app.name).base)
        };
        self.app.package_family.is_none()
            && !entry.is_packaged()
            && my_name() == base_name
            && (mine.is_none()
                || theirs.is_none()
                || same_publisher(mine.as_deref(), theirs.as_deref()))
    }
}

struct Comparison<'a> {
    before: &'a DiaryData,
    scan: &'a DiaryScan<'a>,
    is_own_work: &'a dyn Fn(&str, DiaryKind) -> bool,
    now: Moment,
    since: Moment,
    last_scan: Moment,
    is_new_reader: bool,
    /// Owned once something is different.
    entries: Cow<'a, [DiaryEntry]>,
    apps: Vec<KnownApp>,
    /// Of `apps`, in the form that can be compared.
    proofs: HashSet<String>,
    told: HashSet<(DiaryKind, String)>,
}

impl<'a> Comparison<'a> {
    fn was_away(&self, time: Duration) -> bool {
        let was_watching = self
            .scan
            .watching_since
            .is_some_and(|t| t <= self.last_scan);
        self.now - self.last_scan > time && !was_watching
    }

    /// The last look, if it was so long ago that a change could have happened at any time since.
    fn last_look(&self) -> Option<Moment> {
        self.was_away(PAUSE).then_some(self.last_scan)
    }

    // ---- Apps ----

    fn compare_apps(&mut self) {
        let mut found: HashMap<_, _> = self.scan.apps.iter().map(|e| (e.id.as_str(), e)).collect();
        let mut gone = Vec::new();
        for known in &self.before.apps {
            // What comes back after so long was installed again, even if NaRa was not running in between. So was what NaRa itself had
            // removed.
            let is_over = known.is_removed
                && (known.missing.is_some_and(|at| self.now - at > RETURN)
                    || self
                        .removal_of(known)
                        .is_some_and(|at| self.entries[at].by_nara));
            if is_over {
                continue;
            }
            match found.remove(known.id.as_str()) {
                Some(entry) => self.add_seen(known, entry),
                None => gone.push(Gone::new(known)),
            }
        }

        // Of several entries for one program, the plain one speaks for it: "DaVinci Resolve", not the tool that is the same file with "-pg".
        let new = self.scan.apps.iter();
        let mut new: Vec<_> = new
            .filter(|e| found.contains_key(e.id.as_str()) && is_listed(e))
            .collect();
        new.sort_by_key(|e| (e.arguments.is_some(), !e.sources.has(Source::Registry)));
        for entry in new {
            let proof = proof_of(entry).map(normalize);
            let proof = proof.as_deref();
            // Moved, renamed or replaced by a version with another name: "Blender 5.1" and "Blender 5.2".
            let by_file = gone.iter().position(|g| g.has_file_of(entry, proof));
            let old = by_file.or_else(|| {
                let base_name = NameKey::of(&entry.name).base;
                gone.iter().position(|g| g.has_name_of(entry, &base_name))
            });
            if let Some(at) = old {
                let known = gone.remove(at).app;
                self.add_seen(known, entry);
            } else if proof.is_some_and(|p| self.proofs.contains(p)) {
                // Another way to start a program that is known.
                self.add(self.describe(entry));
            } else if self.was_here(entry) {
                self.add(self.describe(entry));
                self.add_history(entry);
            } else {
                let came = self.came_earlier(self.arrived(entry));
                self.add(KnownApp {
                    new: Some(self.now),
                    came,
                    after: self.last_look().filter(|_| came.is_none()),
                    ..self.describe(entry)
                });
            }
        }

        for known in gone {
            if let Some(kept) = self.not_seen(known.app) {
                self.add(kept);
            }
        }
    }

    fn add(&mut self, app: KnownApp) {
        self.proofs.extend(app.proof.as_deref().map(normalize));
        self.apps.push(app);
    }

    fn describe(&self, entry: &AppEntry) -> KnownApp {
        let proof = proof_of(entry);
        KnownApp {
            id: entry.id.clone(),
            name: entry.name.clone(),
            publisher: entry.publisher.clone(),
            version: entry.version.clone(),
            package_family: entry.package_family_name.clone(),
            sources: entry.sources,
            proof: proof.map(String::from),
            disk: proof.and_then(|proof| self.scan.pc.disk_of(proof)),
            ..KnownApp::default()
        }
    }

    fn add_seen(&mut self, known: &KnownApp, entry: &AppEntry) {
        if is_listed(entry) {
            let app = self.seen(known, entry);
            self.add(app);
        } else if known.new.is_none() {
            // Still there, but as something that is not listed.
            self.add(still_there(known));
        }
    }

    fn seen(&mut self, known: &KnownApp, entry: &AppEntry) -> KnownApp {
        if known.is_removed {
            self.withdraw(known);
        }
        let mut app = KnownApp {
            new: known.new,
            came: known.came,
            after: known.new.and(known.after),
            ..self.describe(entry)
        };
        // In the middle of an update a program may have no version for a moment.
        if versions::show(app.version.as_deref()).is_none() {
            app.version.clone_from(&known.version);
        }

        // A setup may remove the entry in the list of Windows first and write the new one last. Until then the program is judged by the
        // old one.
        let unlisted = known.unlisted.unwrap_or(self.now);
        if known.sources.has(Source::Registry)
            && !app.sources.has(Source::Registry)
            && self.now - unlisted <= RETURN
        {
            app.version.clone_from(&known.version);
            app.sources |= Source::Registry;
            app.unlisted = Some(unlisted);
        }

        if let Some(since) = known.new {
            if self.now - since >= SETTLE {
                let when = known
                    .came
                    .map_or(When::Noticed(since, known.after), When::Day);
                self.note(DiaryKind::Added, &app, when, None);
                (app.new, app.came, app.after) = (None, None, None);
            }
        } else if self.has_new_version(known, &app) {
            // A date from the day of the last scan may be the one of the version before.
            let listed = windows_date(entry).filter(|t| t.day() > self.last_scan.day());
            let when = self
                .came_earlier(listed)
                .map_or(When::Noticed(self.now, self.last_look()), When::Day);
            let from = versions::show(known.version.as_deref());
            self.note(DiaryKind::Updated, &app, when, from);
        }
        app
    }

    /// Only numbers from the same place can be compared: the list of Windows and the program itself often disagree.
    fn has_new_version(&self, known: &KnownApp, app: &KnownApp) -> bool {
        let file = |app: &KnownApp| {
            app.proof
                .as_deref()
                .map(|proof| chars::upper(file_name(proof)))
        };
        !self.is_new_reader
            && versions::differ(known.version.as_deref(), app.version.as_deref())
            && known.package_family == app.package_family
            && known.sources.has(Source::Registry) == app.sources.has(Source::Registry)
            && file(known) == file(app)
    }

    /// What to remember of an app that this scan did not find. `None` to forget it.
    fn not_seen(&mut self, known: &KnownApp) -> Option<KnownApp> {
        if known.is_removed {
            let is_over = known.missing.is_some_and(|at| self.now - at > RETURN);
            return (!is_over).then(|| known.clone());
        }
        if let Some(proof) = &known.proof {
            // Its shortcut is gone, its folder no longer searched or its drive away, but the program is still there. So is a drive when
            // another one has its letter now.
            let pc = self.scan.pc;
            if pc.check(proof) != PathState::Missing
                || known.disk.is_some() && pc.disk_of(proof) != known.disk
            {
                return known.new.is_none().then(|| still_there(known));
            }
        } else if !known.sources.without(self.scan.sources).is_none() {
            return Some(known.clone());
        }
        // Came and went again during a setup.
        if known.new.is_some() {
            return None;
        }
        let Some(since) = known.missing else {
            return Some(KnownApp {
                missing: Some(self.now),
                after: self.last_look(),
                ..known.clone()
            });
        };
        let is_settled = self.now - since >= SETTLE;
        if is_settled {
            let when = When::Noticed(since, known.after);
            self.note(DiaryKind::Removed, known, when, None);
        }
        Some(KnownApp {
            is_removed: is_settled,
            ..known.clone()
        })
    }

    /// NaRa sees the app for the first time, but nothing says that it only just came.
    fn was_here(&self, entry: &AppEntry) -> bool {
        // Found because NaRa looks in more places than before, or with other eyes. That includes the very first scan.
        let mut other = self.scan.sources.without(self.before.sources);
        if self.before.folders != self.scan.folders {
            other |= Source::ProgramFolders;
        }
        if self.is_new_reader || !(entry.sources & other).is_none() {
            return true;
        }
        // It was removed since, so whatever its files say, it is back.
        let mut lines = self.entries.iter();
        let last = lines.find(|e| {
            e.app_id.as_ref() == Some(&entry.id)
                && matches!(e.kind, DiaryKind::Added | DiaryKind::Removed)
        });
        if last.is_some_and(|e| e.kind == DiaryKind::Removed) {
            return false;
        }
        // Known to the catalog already, as something that is not listed. In the middle of a setup that means nothing yet.
        if self.last_scan - entry.first_seen > RETURN {
            return true;
        }
        // A store lists a game once it is complete, and the file about it is as old as the beginning of the download.
        if entry.sources.has(Source::Games) {
            return false;
        }
        // An old program for which somebody has just made a shortcut.
        let day_before = self.last_scan.day().saturating_sub(Duration::DAY);
        self.arrived(entry).is_some_and(|t| t.day() < day_before)
    }

    fn arrived(&self, entry: &AppEntry) -> Option<Moment> {
        let listed = windows_date(entry);
        let pc = self.scan.pc;
        let proof = proof_of(entry).filter(|proof| pc.check(proof) == PathState::Exists);
        // Nothing came to a place before the place was there.
        let file = proof.and_then(|proof| pc.created_at(proof));
        let place = proof.and_then(folder).and_then(|f| pc.created_at(f));
        [listed, file, place].into_iter().flatten().max()
    }

    /// The day, if NaRa was not looking at the time and Windows knows better. That can be today, but not at what time.
    fn came_earlier(&self, came: Option<Moment>) -> Option<Moment> {
        let days = self.last_scan.day()..=self.now.day();
        came.filter(|time| self.was_away(LONG_PAUSE) && days.contains(&time.day()))
            .map(Moment::start_of_day)
    }

    /// From the time before the diary, by the date Windows has. Many programs move it forward with every update, so all it says is
    /// "installed or updated". The date of something on the desktop only counts if it is the program itself.
    fn add_history(&mut self, entry: &AppEntry) {
        let oldest = self.now.add_years(-YEARS_KEPT);
        let Some(time) = entry
            .installed_at
            .filter(|&t| t < self.since && t >= oldest)
        else {
            return;
        };
        let is_program = |path: &String| {
            let target = entry.target_path.as_deref();
            target.is_some_and(|target| same_ignoring_case(path, target))
        };
        let by_hand = Sources::from(Source::Desktop) | Source::Manual;
        if entry.sources.without(by_hand).is_none() && !entry.origin_paths.iter().any(is_program) {
            return;
        }
        let mut lines = self.entries.iter();
        if !lines.any(|e| e.app_id.as_ref() == Some(&entry.id) && e.day() == time.day()) {
            let app = self.describe(entry);
            let when = When::Day(time.start_of_day());
            self.note(DiaryKind::Added, &app, when, None);
        }
    }

    fn note(&mut self, kind: DiaryKind, app: &KnownApp, when: When, from: Option<String>) {
        // Two entries for one program come, change and go together.
        if let Some(proof) = &app.proof
            && !self.told.insert((kind, chars::lower(proof)))
        {
            return;
        }
        let (when, day_only, after) = match when {
            When::Day(day) => (day, true, None),
            When::Noticed(time, after) => (time, false, after),
        };
        let shown = || versions::show(app.version.as_deref());
        let entry = DiaryEntry {
            when,
            day_only,
            after,
            kind,
            app_id: Some(app.id.clone()),
            name: app.name.clone(),
            publisher: app.publisher.clone(),
            from_version: from,
            to_version: (kind != DiaryKind::Removed).then(shown).flatten(),
            by_nara: kind != DiaryKind::Updated
                && when >= self.since
                && (self.is_own_work)(&app.name, kind),
        };
        self.entries.to_mut().push(entry);
    }

    fn withdraw(&mut self, known: &KnownApp) {
        if let Some(at) = self.removal_of(known) {
            self.entries.to_mut().remove(at);
        }
    }

    /// The newest one is the one that is meant: they are in order, and this is about the last hour.
    fn removal_of(&self, known: &KnownApp) -> Option<usize> {
        self.entries
            .iter()
            .position(|e| e.kind == DiaryKind::Removed && e.app_id.as_ref() == Some(&known.id))
    }

    // ---- Startup ----

    fn compare_startup(&mut self, programs: &'a [StartupProgram]) -> Vec<KnownStart> {
        let known = self.before.startup.as_deref();
        let programs: Vec<_> = unique_by(programs.iter(), |p| chars::upper(&p.key)).collect();
        let mut found: HashMap<_, _> = programs
            .iter()
            .map(|&p| (chars::upper(&p.key), p))
            .collect();
        let mut starts = Vec::with_capacity(programs.len());
        for start in known.unwrap_or_default() {
            match found.remove(&chars::upper(&start.key)) {
                Some(program) => {
                    let start = self.describe_start(program, Some(start));
                    starts.push(self.step(start, Some(program)));
                }
                // One that is gone stays until that is written down.
                None if start.is_on => starts.push(self.step(start.clone(), None)),
                None => {}
            }
        }
        for program in programs {
            if !found.contains_key(&chars::upper(&program.key)) {
                continue;
            }
            let start = self.describe_start(program, None);
            starts.push(if known.is_none() || self.is_new_reader {
                KnownStart {
                    is_on: self.runs(program),
                    ..start
                }
            } else {
                self.step(start, Some(program))
            });
        }
        if let Some(known) = known {
            self.note_startup(known, &starts);
        }
        starts
    }

    fn runs(&self, program: &StartupProgram) -> bool {
        let is_there = |path: &String| self.scan.pc.check(path) != PathState::Missing;
        program.is_allowed && program.path.as_ref().is_none_or(is_there)
    }

    fn step(&self, start: KnownStart, program: Option<&StartupProgram>) -> KnownStart {
        let is_on = program.is_some_and(|p| self.runs(p));
        if is_on == start.is_on {
            return KnownStart {
                changed: None,
                after: None,
                ..start
            };
        }
        // An update takes the app away for a moment, and this with it.
        let is_away = |app: &KnownApp| app.missing.is_some() && !app.is_removed;
        if !is_on && self.app_of(&start).is_some_and(is_away) {
            return start;
        }
        match start.changed {
            None => KnownStart {
                changed: Some(self.now),
                after: self.last_look(),
                ..start
            },
            Some(since) if self.now - since < SETTLE => start,
            Some(_) => KnownStart {
                is_on,
                changed: None,
                after: None,
                ..start
            },
        }
    }

    /// By program: one that has a second entry, or changes the name of its entry, starts as before.
    fn note_startup(&mut self, old: &[KnownStart], starts: &[KnownStart]) {
        let mut told: Vec<&KnownStart> = Vec::new();
        for start in starts {
            let was = old.iter().find(|o| has_same_key(o, start));
            let Some(was) = was.filter(|was| was.is_on != start.is_on) else {
                continue;
            };
            if told.iter().any(|t| is_same(t, start)) {
                continue;
            }
            told.push(start);
            let starts_in = |list: &[KnownStart]| list.iter().any(|s| s.is_on && is_same(s, start));
            if starts_in(old) == starts_in(starts) {
                continue;
            }
            let app = self.app_of(start);
            // That a removed app no longer starts goes without saying.
            if !start.is_on && start.app_id.is_some() && app.is_none_or(|a| a.is_removed) {
                continue;
            }
            let entry = DiaryEntry {
                when: was.changed.unwrap_or(self.now),
                day_only: false,
                after: was.after,
                kind: if start.is_on {
                    DiaryKind::StartsWithWindows
                } else {
                    DiaryKind::NoLongerStarts
                },
                app_id: app.map(|a| a.id.clone()),
                name: app.map_or(&start.name, |a| &a.name).clone(),
                publisher: app.and_then(|a| a.publisher.clone()),
                from_version: None,
                to_version: None,
                by_nara: false,
            };
            self.entries.to_mut().push(entry);
        }
    }

    fn app(&self, id: &str) -> Option<&KnownApp> {
        self.apps.iter().find(|a| a.id == id)
    }

    fn app_of(&self, start: &KnownStart) -> Option<&KnownApp> {
        self.app(start.app_id.as_deref()?)
    }

    fn describe_start(&self, program: &StartupProgram, known: Option<&KnownStart>) -> KnownStart {
        // Looked up again until it is found: the entry may be there before NaRa has seen the app.
        if let Some(known) = known
            && known.path == program.path
            && self.app_of(known).is_some()
        {
            return known.clone();
        }
        let entry = self.find_app(program);
        let app_id = entry
            .and_then(|e| self.app(&e.id))
            .map(|a| a.id.clone())
            .or_else(|| known?.app_id.clone());
        let name = entry
            .map(|e| e.name.clone())
            .or_else(|| Some(known?.name.clone()))
            .or_else(|| self.scan.pc.describe(program.path.as_deref()?))
            .unwrap_or_else(|| program.name.clone());
        KnownStart {
            key: program.key.clone(),
            name,
            app_id,
            path: program.path.clone(),
            is_on: known.is_some_and(|k| k.is_on),
            changed: known.and_then(|k| k.changed),
            after: known.and_then(|k| k.after),
        }
    }

    fn find_app(&self, program: &StartupProgram) -> Option<&'a AppEntry> {
        let mut apps = self.scan.apps.iter().filter(|e| !e.kind.is_helper());
        // A shortcut in the Startup folder carries the name of its app.
        let Some(path) = &program.path else {
            let name = NameKey::of(&program.name).base;
            return apps.find(|e| NameKey::of(&e.name).base == name);
        };
        if is_windows_path(path) {
            return None;
        }
        let mut keys = exe_keys(path, program.arguments.as_deref());
        keys.extend(exe_keys(path, None).into_iter().next());
        let has_key = |e: &&AppEntry| e.keys.iter().any(|key| keys.contains(key));
        let is_around = |e: &&AppEntry| {
            let own_folder = e.install_location.as_deref();
            own_folder.is_some_and(|f| is_under(path, f) && install_root_of_folder(f).is_some())
        };
        apps.clone().find(has_key).or_else(|| {
            apps.filter(is_around).min_by_key(|e| {
                let own_folder = e.install_location.as_deref().unwrap_or_default();
                (Reverse(chars::length(own_folder)), chars::length(&e.name))
            })
        })
    }
}

fn still_there(known: &KnownApp) -> KnownApp {
    KnownApp {
        missing: None,
        after: None,
        ..known.clone()
    }
}

fn has_same_key(a: &KnownStart, b: &KnownStart) -> bool {
    same_ignoring_case(&a.key, &b.key)
}

fn is_same(a: &KnownStart, b: &KnownStart) -> bool {
    let has_same_path = || match (&a.path, &b.path) {
        (Some(a), Some(b)) => same_path(a, b),
        _ => false,
    };
    has_same_key(a, b) || a.app_id.is_some() && a.app_id == b.app_id || has_same_path()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::model::{LaunchKind, LaunchSpec};

    #[test]
    fn squirrel_and_shared_launchers_do_not_vouch_for_an_app() {
        let app = |name: &str, target: &str| AppEntry {
            target_path: Some(target.into()),
            sources: Source::Registry.into(),
            ..AppEntry::new(name, name, LaunchSpec::new(LaunchKind::ShellItem, target))
        };
        let discord = app("Discord", r"C:\Local\Discord\Update.exe");
        assert!(is_listed(&discord));
        assert_eq!(proof_of(&discord), None);
        let client = r"C:\Riot Games\Riot Client\RiotClientServices.exe";
        let game = r"C:\Riot Games\VALORANT\live";
        let riot = AppEntry {
            arguments: Some("--launch-product=valorant".into()),
            install_location: Some(game.into()),
            ..app("VALORANT", client)
        };
        assert_eq!(proof_of(&riot), Some(game));
        let launcher = AppEntry {
            install_location: Some(r"C:\Riot Games\Riot Client".into()),
            ..riot
        };
        assert_eq!(proof_of(&launcher), Some(client));
    }
}
