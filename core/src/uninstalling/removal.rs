//! What came of removing things, in words.

use super::{Leftover, Reason};
use crate::language::{Language, Value};
use crate::launching::LaunchError;

/// Why something is still there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhyStayed {
    /// The rules do not allow it.
    Refused(Reason),
    /// It is no longer what the user saw in the list.
    Changed,
    /// Its program is still there and needs it, and so does Windows, to uninstall it another day.
    FolderStays,
    NoBin,
    InUse,
    NotAllowed,
    NoAdminRights,
    Cancelled,
    CannotBeOpened,
    NotSaved,
}

impl WhyStayed {
    /// The end of a sentence.
    pub fn text(self, language: Language) -> &'static str {
        match self {
            Self::Refused(reason) => reason.text(language),
            Self::Changed => language.text("it changed in the meantime, so NaRa left it alone"),
            Self::FolderStays => {
                language.text("it is kept because the program's folder is still there")
            }
            Self::NoBin => language.text("this drive has no Recycle Bin, or it is switched off"),
            Self::InUse => {
                language.text("something in it is in use. Restart Windows and try again")
            }
            Self::NotAllowed => language.text("Windows did not allow it"),
            Self::NoAdminRights => language.text("administrator rights were not given"),
            Self::Cancelled => language.text("it was cancelled"),
            Self::CannotBeOpened => language.text("Windows could not open it"),
            Self::NotSaved => language.text("it could not be saved first"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemovedItem {
    pub item: Leftover,
    /// `None` when it is gone.
    pub why_stayed: Option<WhyStayed>,
    /// Where a file or folder is in the Recycle Bin, if Windows said so.
    pub in_bin: Option<String>,
}

/// Something that still starts a program from a folder that is gone. It is only named, never touched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mention {
    Service(String),
    Task(String),
}

impl Mention {
    pub fn text(&self, language: Language) -> String {
        match self {
            Self::Service(name) => language.fill("the service {0}", &[Value::Text(name)]),
            Self::Task(name) => language.fill("the scheduled task {0}", &[Value::Text(name)]),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Removal {
    /// In the order in which they were chosen.
    pub items: Vec<RemovedItem>,
    /// Where the entries of the registry were saved. `None` when there were none.
    pub backup_folder: Option<String>,
    pub mentions: Vec<Mention>,
}

/// Why the app's own uninstaller did not start, or Windows did not remove an app from the Store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UninstallError {
    NoUninstaller(String),
    /// Another program does it, for example the store of a game, and that is gone.
    NoInstaller(String),
    NotStarted(LaunchError),
    PartOfWindows,
    IsPartOfWindows(String),
    NotInstalled(String),
    /// Windows tried, and gave up.
    Refused(String),
    Failed(String),
}

impl UninstallError {
    /// `None` when there is nothing to say.
    pub fn text(&self, language: Language) -> Option<String> {
        match self {
            Self::NoUninstaller(name) => {
                Some(language.fill("{0} has no working uninstaller.", &[Value::Text(name)]))
            }
            Self::NoInstaller(name) => Some(language.fill("The program that installed {0} is no longer there.", &[Value::Text(name)])),
            Self::NotStarted(error) => error.text(language),
            Self::PartOfWindows => Some(language.text("This app is a part of Windows.").to_owned()),
            Self::IsPartOfWindows(name) => Some(language.fill(
                "{0} is a part of Windows and can't be uninstalled.",
                &[Value::Text(name)],
            )),
            Self::NotInstalled(name) => {
                Some(language.fill("{0} is no longer installed.", &[Value::Text(name)]))
            }
            Self::Refused(name) => Some(language.fill(
                "Windows could not uninstall {0}. Close it and try again, or uninstall it in Windows Settings under Apps.",
                &[Value::Text(name)],
            )),
            Self::Failed(name) => Some(language.fill(
                "Windows could not uninstall {0}. Try it in Windows Settings under Apps.",
                &[Value::Text(name)],
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reason_has_words_in_both_languages() {
        for why in [
            WhyStayed::Refused(Reason::Yours),
            WhyStayed::Changed,
            WhyStayed::FolderStays,
            WhyStayed::NoBin,
            WhyStayed::InUse,
            WhyStayed::NotAllowed,
            WhyStayed::NoAdminRights,
            WhyStayed::Cancelled,
            WhyStayed::CannotBeOpened,
            WhyStayed::NotSaved,
        ] {
            assert_ne!(why.text(Language::English), why.text(Language::Arabic));
        }
        for error in [
            UninstallError::NoUninstaller("Tool".into()),
            UninstallError::NoInstaller("Tool".into()),
            UninstallError::IsPartOfWindows("Tool".into()),
            UninstallError::NotInstalled("Tool".into()),
            UninstallError::Refused("Tool".into()),
            UninstallError::Failed("Tool".into()),
        ] {
            let texts = [Language::English, Language::Arabic].map(|l| error.text(l));
            assert_ne!(texts[0], texts[1]);
            assert!(texts.iter().flatten().all(|text| text.contains("Tool")));
        }
        let cancelled = UninstallError::NotStarted(LaunchError::Cancelled);
        assert_eq!(cancelled.text(Language::English), None);
    }
}
