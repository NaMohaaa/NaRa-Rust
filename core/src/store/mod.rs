//! Apps that can be downloaded. NaRa has no downloads of its own: the Windows Package Manager (WinGet) does the work, behind
//! `AppStore`.

mod errors;
mod queue;
mod ranking;
mod search;
mod shelf;

pub use errors::{StoreError, is_restart};
pub use queue::{Job, JobState, StoreQueue};
pub use ranking::order;
pub use search::{WORDS, for_winget, on_shelf};
pub use shelf::{Offer, SHELF, Section, find};

use crate::sync::Cancellation;

/// Can apps be downloaded on this PC?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreState {
    Ready,
    /// WinGet is not there, or not yet: Windows sets it up some time after the first sign-in.
    Missing,
    /// It is there, but from before it could install what NaRa asks for. The Microsoft Store has a newer one.
    Outdated,
    /// An administrator has switched it off.
    Blocked,
    /// It is there, but its list of apps could not be reached.
    Offline,
}

/// An app that can be downloaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreApp {
    /// The one of WinGet, for example "Discord.Discord".
    pub id: String,
    pub name: String,
    /// The version on this PC.
    pub installed: Option<String>,
}

/// What people should know before they say yes. Takes about a second for each app, so it is only read when needed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreDetails {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub description: Option<String>,
    pub website: Option<String>,
    pub license: Option<String>,
    pub license_url: Option<String>,
    /// Windows is going to ask for permission.
    pub needs_admin: bool,
    /// What the publisher wants to be accepted explicitly.
    pub terms: Vec<StoreTerms>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreTerms {
    pub title: Option<String>,
    pub text: Option<String>,
    pub url: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum StoreProgress {
    #[default]
    Waiting,
    /// From 0 to 1, when somebody knows.
    Downloading(Option<f64>),
    Installing,
    Finishing,
}

impl StoreProgress {
    /// A setup that is already writing files is left to finish: half an app is worse than one too many.
    pub fn can_be_cancelled(self) -> bool {
        matches!(self, Self::Waiting | Self::Downloading(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreResult {
    Installed { needs_restart: bool },
    Cancelled,
    Failed(StoreError),
}

/// All of these may take seconds, so they are not for the thread that draws the window. A question without an answer is an error, so
/// that nobody takes it for "there is no such app".
pub trait AppStore: Send + Sync {
    /// Connects. Goes online, so only once somebody opens the page. May be called again after a failure.
    fn open(&self) -> StoreState;

    /// These apps in the order of the ids, with what is installed of them. Ids that no longer exist are left out.
    fn find(&self, ids: &[String]) -> Result<Vec<StoreApp>, StoreError>;

    /// Best matches first.
    fn search(&self, text: &str) -> Result<Vec<StoreApp>, StoreError>;

    /// What is installed on this PC and can be had from WinGet as well, by name.
    fn installed(&self) -> Result<Vec<StoreApp>, StoreError>;

    /// `None` if the app is gone or has nothing for this PC.
    fn details(&self, id: &str) -> Result<Option<StoreDetails>, StoreError>;

    /// Only after the user said yes to exactly this app. `accepted` are the terms that the user has seen: they may have changed
    /// since, and then the installation stops. Whether it is cancelled counts until `progress` has heard of a step that cannot be
    /// cancelled, and not afterwards.
    fn install(
        &self,
        id: &str,
        accepted: &[StoreTerms],
        progress: &dyn Fn(StoreProgress),
        cancellation: &Cancellation,
    ) -> StoreResult;

    /// Asks Windows to set WinGet up for this user, which is all it needs on a new PC. `false`: it has to come from the Microsoft
    /// Store.
    fn set_up(&self) -> bool;
}
