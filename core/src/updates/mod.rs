//! New versions of NaRa: which there are, what changed, and how their setup gets here. Nothing is downloaded or started unless the
//! caller says so.

mod feed;
mod monitor;
mod notes;
mod service;
mod version;
mod web;

pub use feed::{Feed, LARGEST_SETUP, version_of_file};
pub use monitor::{FIRST_LOOK, LOOK_EVERY, Monitor, Source};
pub use notes::to_text as notes_to_text;
pub use service::{Setup, UpdateService};
pub use version::Version;
pub use web::{Answer, Web, WebError};

use crate::language::{Language, Value};
use url::Url;

/// A newer version that can be installed. `Feed` has checked everything in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub version: Version,
    /// What changed, as plain text.
    pub notes: String,
    pub file_name: String,
    pub address: Url,
    pub size: u64,
    /// In lower-case hex, as GitHub computed it when the file was published.
    pub sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateError {
    NoConnection,
    /// Somebody else answered, such as the sign-in page of a hotel.
    NotGitHub,
    /// Too many questions from this network.
    Refused,
    OutOfOrder,
    Gone,
    Interrupted,
    /// The file is not the one that was announced.
    WrongFile,
    /// The release is not the one that was found.
    Replaced,
    /// Somebody changed the file after NaRa had checked it.
    ChangedHere,
    CannotOpen,
    /// With the megabytes that would be enough.
    NoSpace(u64),
    CannotSave,
    /// Windows refused to start the setup.
    NotStarted,
    Cancelled,
}

impl UpdateError {
    /// What is known about the update no longer matches what GitHub has, so trying the same again is pointless.
    pub fn is_outdated(self) -> bool {
        matches!(self, Self::Gone | Self::WrongFile | Self::Replaced)
    }

    pub fn text(self, language: Language) -> String {
        let text = match self {
            Self::NoConnection => language.text(
                "NaRa can't reach GitHub. Check your internet connection, then try again.",
            ),
            Self::NotGitHub => language.text(
                "The answer didn't come from GitHub. If this network has a sign-in page, sign in there first, then try again.",
            ),
            Self::Refused => language
                .text("GitHub isn't answering this network right now. Try again in an hour."),
            Self::OutOfOrder => {
                language.text("GitHub has a problem right now. Try again later.")
            }
            Self::Gone => language.text(
                "This version is no longer on GitHub. Check for updates again in Settings.",
            ),
            Self::Interrupted => language.text(
                "The download stopped before it was complete. Check your internet connection, then try again.",
            ),
            Self::WrongFile => language.text(
                "The file on GitHub is not the one that was announced, so NaRa didn't use it. Check for updates again in Settings.",
            ),
            Self::Replaced => language.text(
                "This update was changed or replaced on GitHub in the meantime. Check for updates again in Settings.",
            ),
            Self::ChangedHere => language.text(
                "The downloaded file was changed on this PC, so NaRa didn't open it. Try again to download it anew.",
            ),
            Self::CannotOpen => language.text(
                "The downloaded file can't be opened. A virus scanner may have taken it. Try again to download it anew.",
            ),
            Self::NoSpace(megabytes) => {
                let megabytes = i64::try_from(megabytes).unwrap_or(i64::MAX);
                return language.fill(
                    "There isn't enough space for the update. Free about {0} MB, then try again.",
                    &[Value::Number(megabytes)],
                );
            }
            Self::CannotSave => {
                language.text("The update couldn't be saved. Restart your PC, then try again.")
            }
            Self::NotStarted => language.text(
                "Windows didn't let the update start. A virus scanner or a rule on this PC may block it.",
            ),
            Self::Cancelled => language.text("It was cancelled."),
        };
        text.to_owned()
    }
}
