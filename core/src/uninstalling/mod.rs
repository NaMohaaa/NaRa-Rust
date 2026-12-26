//! Removing apps. An app is removed by its own uninstaller; what it leaves behind is named here, and only removed after the user
//! said yes to each thing. Pure rules: what is on the PC comes through `PcView` and `PcFacts`.

mod batch;
mod burning;
mod command;
mod own_names;
mod path_guard;
mod planner;
mod reclaimed;
mod reg_file;
mod registry_guard;
mod removal;

pub use batch::{Batch, KeptApp, WhyKept, is_same_program, seen_elsewhere};
pub use burning::{is_gone, will_go};
pub use command::{Command, product_code, program_of};
pub use own_names::{of_vendors as vendor_names, telling as own_names};
pub use path_guard::{
    ProtectedPlaces, Reason, canonical, is_windows, refuse, refuse_data_folder, refuse_gone_folder,
    refuse_install_folder, refuse_program_file,
};
pub use planner::{Planner, is_offered, is_windows_package};
pub use reclaimed::{BinnedItem, MeasuredPlace, Reclaimed, bytes_text};
pub use reg_file::{removal as removal_file, value as value_file};
pub use registry_guard::{RegistryPlaces, allows as allows_key};
pub use removal::{Mention, Removal, RemovedItem, UninstallError, WhyStayed};

use crate::chars::same_ignoring_case;
use crate::language::{Language, Value};
use crate::model::AppEntry;

/// What an installer wrote about an app under "Uninstall" in the registry. Text from strangers: nothing in it is trusted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UninstallRecord {
    /// Full path of the key, starting with HKEY_.
    pub key: String,
    pub name: Option<String>,
    pub publisher: Option<String>,
    pub install_location: Option<String>,
    /// The file of DisplayIcon, without the icon index.
    pub icon: Option<String>,
    pub uninstall_string: Option<String>,
    pub quiet_uninstall_string: Option<String>,
    /// SystemComponent=1: a part of something else that Windows does not list.
    pub is_hidden: bool,
    pub no_remove: bool,
}

impl UninstallRecord {
    pub fn key_name(&self) -> &str {
        self.key.rsplit('\\').next().unwrap_or("")
    }
}

/// An App Paths key or a Run value, and the program it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisteredProgram {
    pub key: String,
    pub value_name: Option<String>,
    pub program: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortcutFact {
    pub path: String,
    /// The program or address it opens. `None` when only Windows knows.
    pub target: Option<String>,
    pub arguments: Option<String>,
    /// For shortcuts made by Windows Installer: the product they belong to.
    pub product_code: Option<String>,
}

/// What this PC says about its programs at one moment.
#[derive(Clone, Debug, Default)]
pub struct PcFacts {
    pub entries: Vec<AppEntry>,
    pub records: Vec<UninstallRecord>,
    pub app_paths: Vec<RegisteredProgram>,
    pub run_entries: Vec<RegisteredProgram>,
    pub shortcuts: Vec<ShortcutFact>,
}

/// The few questions the rules ask the disk and the registry. Read only. Where Windows gives no answer, for example because access
/// is denied, the answer has to be the one that makes NaRa offer less; what that is stands with each question.
pub trait PcView {
    /// In doubt yes: what is not there any more takes its shortcuts and records along.
    fn exists(&self, path: &str) -> bool;
    /// In doubt no.
    fn is_file(&self, path: &str) -> bool;
    /// In doubt no.
    fn is_on_fixed_drive(&self, path: &str) -> bool;
    /// The path with 8.3 names such as "PROGRA~1" written out; the same text when there is nothing to write out.
    fn long_path(&self, path: &str) -> String;
    /// Where Windows really ends up after following junctions, links and substituted drives. `None` when that cannot be told.
    fn real_path(&self, path: &str) -> Option<String>;
    /// Whether the path or a folder above it is a link of any kind or exists only in the cloud. In doubt yes.
    fn has_link(&self, path: &str) -> bool;
    /// Full paths of the folders directly inside. `None` when they cannot be listed.
    fn folders(&self, path: &str) -> Option<Vec<String>>;
    /// Full paths of the keys directly inside, as far as they can be listed.
    fn sub_keys(&self, key: &str) -> Vec<String>;
}

/// Another app on this PC, reduced to what tells whether it uses a folder too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherApp {
    pub name: String,
    pub paths: Vec<String>,
    pub names: Vec<String>,
    pub vendors: Vec<String>,
    pub origins: Vec<String>,
}

/// Why an app is not NaRa's to remove.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    PartOfWindows,
    UnclearLocation,
    ForbiddenByMaker,
}

impl Refusal {
    pub fn text(self, language: Language) -> &'static str {
        match self {
            Self::PartOfWindows => language
                .text("It is a part of Windows or of another program, so NaRa can't uninstall it."),
            Self::UnclearLocation => {
                language.text("Its location is not clear, so NaRa can't uninstall it.")
            }
            Self::ForbiddenByMaker => {
                language.text("Its maker does not allow it to be uninstalled.")
            }
        }
    }
}

/// Everything known about one app before its uninstaller runs, because that destroys the evidence. It names things; what of them may
/// be offered is decided by `Planner::leftovers`, each time anew.
#[derive(Clone, Debug)]
pub struct Plan {
    pub name: String,
    pub entry: AppEntry,
    /// Everything below is empty when there is one.
    pub refusal: Option<Refusal>,
    pub program: Option<String>,
    /// Its uninstall records. Several only when they all run the same command.
    pub records: Vec<UninstallRecord>,
    /// `None` when there is no uninstaller, or its program is gone.
    pub command: Option<Command>,
    /// Of Store apps, which Windows itself removes.
    pub package_family: Option<String>,
    pub folder: Option<String>,
    /// The app's own record points into the folder, so it is not a guess.
    pub is_folder_confirmed: bool,
    /// Why no folder is named although the app has one.
    pub folder_note: Option<FolderNote>,
    /// A single file someone put somewhere. What lies beside it is none of our business.
    pub is_loose: bool,
    /// A web page, script or game that another program starts: that program must stay.
    pub is_hosted: bool,
    /// A web page that a browser shows as an app. It is nothing but its shortcuts and its entry in Windows.
    pub is_web_app: bool,
    pub is_game: bool,
    /// What a folder of this app may be called, reduced to letters and digits.
    pub names: Vec<String>,
    pub vendors: Vec<String>,
    pub others: Vec<OtherApp>,
    /// Other entries of the same program, which go with it: Excel with Word.
    pub together: Vec<String>,
    /// Windows lists an app of this name, but nothing proves that it is this one.
    pub namesake: Option<String>,
}

impl Plan {
    pub fn new(name: impl Into<String>, entry: AppEntry) -> Self {
        Self {
            name: name.into(),
            entry,
            refusal: None,
            program: None,
            records: Vec::new(),
            command: None,
            package_family: None,
            folder: None,
            is_folder_confirmed: false,
            folder_note: None,
            is_loose: false,
            is_hosted: false,
            is_web_app: false,
            is_game: false,
            names: Vec::new(),
            vendors: Vec::new(),
            others: Vec::new(),
            together: Vec::new(),
            namesake: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LeftoverKind {
    InstallFolder,
    ProgramFile,
    Shortcut,
    UninstallRecord,
    AppPath,
    RunEntry,
    DataFolder,
    SoftwareKey,
}

impl LeftoverKind {
    pub fn is_registry(self) -> bool {
        matches!(
            self,
            Self::UninstallRecord | Self::AppPath | Self::RunEntry | Self::SoftwareKey
        )
    }

    pub fn is_folder(self) -> bool {
        matches!(self, Self::InstallFolder | Self::DataFolder)
    }
}

/// One thing that can be removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leftover {
    pub kind: LeftoverKind,
    /// A file, a folder, or a registry key starting with HKEY_.
    pub path: String,
    /// Set when only this value of the key is meant.
    pub value_name: Option<String>,
    /// It certainly belongs to the program alone.
    pub is_ticked: bool,
    /// Settings, saves or documents may be in it.
    pub may_hold_user_data: bool,
}

impl Leftover {
    pub fn new(kind: LeftoverKind, path: impl Into<String>) -> Self {
        Self {
            kind,
            path: path.into(),
            value_name: None,
            is_ticked: false,
            may_hold_user_data: false,
        }
    }

    pub fn is_same_thing(&self, other: &Self) -> bool {
        self.kind == other.kind
            && same_ignoring_case(&self.path, &other.path)
            && match (&self.value_name, &other.value_name) {
                (Some(a), Some(b)) => same_ignoring_case(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leftovers {
    pub items: Vec<Leftover>,
    /// What was left alone on purpose.
    pub notes: Vec<Note>,
}

/// Why a folder is not taken for the app's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderNote {
    /// The installer gives this as its folder.
    NotOfItsOwn(String),
    OfItsMaker(String),
    Unproven(String),
}

impl FolderNote {
    fn text(&self, language: Language) -> String {
        match self {
            Self::NotOfItsOwn(folder) => language.fill(
                "its installer gives {0} as its folder, which is not a folder of its own",
                &[Value::Text(folder)],
            ),
            Self::OfItsMaker(folder) => language.fill(
                "{0} is the folder of its maker, not its own",
                &[Value::Text(folder)],
            ),
            Self::Unproven(folder) => language.fill(
                "nothing proves that {0} is its own folder",
                &[Value::Text(folder)],
            ),
        }
    }
}

/// What was left alone, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    Folder(FolderNote),
    LeftAlone(String, Reason),
    /// Other apps are started with this program too.
    StartsOthers(String),
}

impl Note {
    pub fn text(&self, language: Language) -> String {
        match self {
            Self::Folder(note) => language.fill(
                "Its folder is left alone: {0}.",
                &[Value::Text(&note.text(language))],
            ),
            Self::LeftAlone(path, reason) => language.fill(
                "{0} is left alone: {1}.",
                &[Value::Text(path), Value::Text(reason.text(language))],
            ),
            Self::StartsOthers(program) => language.fill(
                "{0} is left alone: other apps are started with it too.",
                &[Value::Text(program)],
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn all_patterns_compile() {
        let lists = [
            super::command::PATTERNS,
            super::own_names::PATTERNS,
            super::planner::PATTERNS,
        ];
        assert!(lists.concat().iter().all(|p| p.compiles()));
    }
}
