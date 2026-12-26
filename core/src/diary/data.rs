use crate::model::{Moment, Sources, choice};
use serde::Serialize;
use std::ops::Not;
use std::sync::Arc;
use time::Date;

choice!(DiaryKind {
    Added,
    Updated,
    Removed,
    StartsWithWindows,
    NoLongerStarts
});

/// One thing that changed on the PC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiaryEntry {
    pub when: Moment,
    /// Only the day is known; `when` is its beginning.
    #[serde(skip_serializing_if = "Not::not")]
    pub day_only: bool,
    /// NaRa was not running and nothing says when it happened: some time after this, and before `when`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<Moment>,
    pub kind: DiaryKind,
    /// The id in the catalog, if NaRa knows which app it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_version: Option<String>,
    /// "Get apps" or "Force uninstall" did it.
    #[serde(rename = "byNaRa", skip_serializing_if = "Not::not")]
    pub by_nara: bool,
}

impl DiaryEntry {
    /// As the calendar on the wall had it then: a day stays the same day in another time zone.
    pub fn day(&self) -> Date {
        if self.day_only {
            self.when.wall().date()
        } else {
            self.when.day()
        }
    }
}

/// An app the diary knows about: what the next scan is compared with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownApp {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_family: Option<String>,
    pub sources: Sources,
    /// The file that is gone once the app is. `None` if there is none that would tell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proof: Option<String>,
    /// The disk with the proof on it, if that is not the one with Windows: another one may get its letter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk: Option<String>,
    /// First seen then, and not written down yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new: Option<Moment>,
    /// The day it came, if that was before NaRa saw it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub came: Option<Moment>,
    /// Not there since then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<Moment>,
    /// When NaRa last looked before that, if it was a while ago.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<Moment>,
    /// Not in the list of Windows since then, which is normal for a moment during an update.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unlisted: Option<Moment>,
    /// Written down as removed. Kept a while longer, in case it was only being replaced.
    #[serde(skip_serializing_if = "Not::not")]
    pub is_removed: bool,
}

/// Something registered to start with Windows, switched on or not.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownStart {
    pub key: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// What the diary has it down as.
    #[serde(skip_serializing_if = "Not::not")]
    pub is_on: bool,
    /// Different since then, and not written down yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed: Option<Moment>,
    /// When NaRa last looked before that, if it was a while ago.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<Moment>,
}

/// diary.json.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiaryData {
    pub schema: i32,
    /// From here on NaRa has watched itself. What is older comes from Windows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<Moment>,
    pub last_scan: Moment,
    /// Which sources, folders and version of NaRa the known apps come from. What another one finds is not new because of that.
    pub sources: Sources,
    pub folders: Vec<String>,
    pub reader: String,
    /// Newest first. Shared, because most scans change none of them.
    #[serde(serialize_with = "entries")]
    pub entries: Arc<Vec<DiaryEntry>>,
    pub apps: Vec<KnownApp>,
    /// `None` until they were read for the first time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub startup: Option<Vec<KnownStart>>,
}

impl DiaryData {
    pub const CURRENT_SCHEMA: i32 = 1;
}

impl Default for DiaryData {
    fn default() -> Self {
        Self {
            schema: Self::CURRENT_SCHEMA,
            since: None,
            last_scan: Moment::default(),
            sources: Sources::NONE,
            folders: Vec::new(),
            reader: String::new(),
            entries: Arc::default(),
            apps: Vec::new(),
            startup: None,
        }
    }
}

fn entries<S: serde::Serializer>(entries: &Arc<Vec<DiaryEntry>>, to: S) -> Result<S::Ok, S::Error> {
    entries.serialize(to)
}
