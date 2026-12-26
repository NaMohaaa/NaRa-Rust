use super::rules::{self, DiaryScan, ENTRIES_KEPT, RETURN};
use super::{DiaryData, DiaryEntry, DiaryKind, KnownApp, KnownStart};
use crate::chars::{self, is_blank};
use crate::discovery::NameKey;
use crate::library::rules::unique_by;
use crate::log;
use crate::model::Moment;
use crate::storage::Document;
use crate::sync::{Listeners, Shared, lock};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use time::Duration;

const LONGEST_NAME: usize = 200;
const LONGEST_VERSION: usize = 100;
const MOST_KNOWN: usize = 5000;
/// Of a quiet PC only the time of the last scan changes, which is not worth a file every hour.
const SAVE_AFTER: Duration = Duration::hours(6);

/// diary.json in memory: a few hundred short lines, a few thousand at most. Read when it is first needed.
pub struct PcDiary {
    path: PathBuf,
    opened: OnceLock<Opened>,
    /// What NaRa itself did, by the name of the app without its version.
    own_work: Mutex<HashMap<(String, DiaryKind), Moment>>,
    listeners: Listeners<DiaryData>,
}

struct Opened {
    file: Document<DiaryData>,
    data: Shared<DiaryData>,
    /// The last scan that the file knows. Held while the diary changes.
    saved: Mutex<Moment>,
}

impl PcDiary {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            opened: OnceLock::new(),
            own_work: Mutex::default(),
            listeners: Listeners::new("diary"),
        }
    }

    pub fn data(&self) -> Arc<DiaryData> {
        self.opened().data.get()
    }

    /// Called when the entries are different, on the thread of whoever changed them.
    pub fn on_change(&self, listener: impl Fn(&Arc<DiaryData>) + Send + Sync + 'static) {
        self.listeners.add(listener);
    }

    /// Compares what a scan found with what was there before. True if there is something that a second scan has to confirm after
    /// `SETTLE`.
    pub fn record(&self, scan: &DiaryScan) -> bool {
        let opened = self.opened();
        let is_own_work = |name: &str, kind| {
            let own_work = lock(&self.own_work);
            let when = own_work.get(&(key_of(name), kind));
            when.is_some_and(|&when| scan.now - when < RETURN)
        };
        let (before, after) = {
            let mut saved = lock(&opened.saved);
            let before = opened.data.get();
            let mut after = rules::compare(&before, scan, &is_own_work);
            after.last_scan = before.last_scan;
            let is_different = after != *before;
            after.last_scan = scan.now;
            let after = Arc::new(after);
            opened.data.set(Arc::clone(&after));
            if is_different || scan.now - *saved > SAVE_AFTER || scan.now < *saved {
                opened.file.save(Arc::clone(&after));
                *saved = scan.now;
            }
            (before, after)
        };
        if !Arc::ptr_eq(&before.entries, &after.entries) {
            let (old, new) = (before.entries.len(), after.entries.len());
            log::info(format_args!("Diary: {old} -> {new} entries"));
            self.listeners.tell(|| opened.data.get());
        }
        rules::is_waiting(&after)
    }

    /// NaRa adds or removes this app now, so the change of this kind that the next scans find is its own doing.
    pub fn note_own_work(&self, name: &str, kind: DiaryKind) {
        lock(&self.own_work).insert((key_of(name), kind), Moment::now());
    }

    /// Forgets what happened, but not which apps are there: they would look new.
    pub fn clear(&self) {
        let opened = self.opened();
        {
            let _changing = lock(&opened.saved);
            let empty = Arc::new(DiaryData {
                entries: Arc::default(),
                since: Some(Moment::now()),
                ..DiaryData::clone(&opened.data.get())
            });
            opened.data.set(Arc::clone(&empty));
            opened.file.save(empty);
        }
        self.listeners.tell(|| opened.data.get());
    }

    /// Before NaRa ends. The next one has to know until when this one looked.
    pub fn flush(&self) {
        let Some(opened) = self.opened.get() else {
            return;
        };
        {
            let mut saved = lock(&opened.saved);
            let data = opened.data.get();
            if data.since.is_some() && data.last_scan != *saved {
                *saved = data.last_scan;
                opened.file.save(data);
            }
        }
        opened.file.flush();
    }

    fn opened(&self) -> &Opened {
        self.opened.get_or_init(|| {
            let schema = DiaryData::CURRENT_SCHEMA;
            let (file, found) =
                Document::open(self.path.clone(), schema, |reader, root| reader.diary(root));
            let data = found.map(sanitize).unwrap_or_default();
            Opened {
                file,
                saved: Mutex::new(data.last_scan),
                data: Shared::new(data),
            }
        })
    }
}

fn key_of(name: &str) -> String {
    NameKey::of(name).base
}

fn sanitize(data: DiaryData) -> DiaryData {
    let is_text = |text: &str| !is_blank(Some(text));
    let mut entries = Arc::unwrap_or_clone(data.entries);
    entries.retain(|e| is_text(&e.name));
    entries.truncate(ENTRIES_KEPT);
    let mut entries: Vec<_> = entries.into_iter().map(shorten).collect();
    entries.sort_by_key(|e| Reverse(e.when));

    let apps = data.apps.into_iter();
    let apps = apps.filter(|a: &KnownApp| is_text(&a.id) && is_text(&a.name));
    let apps = unique_by(apps, |a| a.id.clone()).take(MOST_KNOWN).collect();
    let startup = data.startup.map(|starts| {
        let starts = starts.into_iter();
        let starts = starts.filter(|s: &KnownStart| is_text(&s.key) && is_text(&s.name));
        let starts = unique_by(starts, |s| chars::upper(&s.key));
        starts.take(MOST_KNOWN).collect()
    });
    DiaryData {
        entries: Arc::new(entries),
        apps,
        startup,
        ..data
    }
}

fn shorten(entry: DiaryEntry) -> DiaryEntry {
    let cut = |text: String, longest| match chars::first(&text, longest) {
        start if start.len() < text.len() => start.to_owned(),
        _ => text,
    };
    DiaryEntry {
        name: cut(entry.name, LONGEST_NAME),
        publisher: entry.publisher.map(|t| cut(t, LONGEST_NAME)),
        from_version: entry.from_version.map(|t| cut(t, LONGEST_VERSION)),
        to_version: entry.to_version.map(|t| cut(t, LONGEST_VERSION)),
        ..entry
    }
}
