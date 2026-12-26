use super::super::{keys, names::NameKey, paths};
use crate::chars;
use crate::model::{AppCandidate, EntryKind, Source};
use std::cmp::Ordering;

/// One candidate with everything the merger compares worked out once. The paths are normalized.
pub struct Item {
    pub candidate: AppCandidate,
    pub keys: Vec<String>,
    pub name: NameKey,
    /// The file that is started, when there is one.
    pub file: Option<String>,
    pub arguments: String,
    pub root: Option<String>,
    pub product: Option<String>,
    pub location: Option<String>,
    pub is_hosted: bool,
    /// Found in a folder that the user added: wanted, even next to a better known app.
    pub is_from_extra_folder: bool,
    /// Which candidate starts the app best, and which one names it best. Lower is better.
    pub launch_rank: u8,
    pub name_rank: u8,
}

impl Item {
    pub fn new(candidate: AppCandidate, extra_folders: &[String]) -> Self {
        let source = candidate.source;
        let target = candidate.target_path.as_deref();
        let file = keys::file_path(&candidate).map(paths::normalize);
        // Everything in the Windows folder shares one "install folder", which says nothing about being the same product.
        let own = file.as_deref().filter(|f| !paths::is_windows_path(f));
        let location = candidate
            .install_location
            .as_deref()
            .filter(|_| matches!(source, Source::Games | Source::ProgramFolders));
        let is_from_extra_folder = source == Source::ProgramFolders
            && file.as_deref().is_some_and(|file| {
                extra_folders
                    .iter()
                    .any(|folder| paths::is_under(file, folder))
            });
        Self {
            keys: keys::identity_keys(&candidate),
            name: NameKey::of(&candidate.name),
            arguments: keys::meaningful_arguments(
                candidate.arguments.as_deref(),
                target.map(paths::file_name),
            ),
            root: own.and_then(paths::install_root),
            product: own.and_then(paths::product_folder),
            location: location.map(paths::normalize),
            is_hosted: keys::is_hosted_app(&candidate),
            is_from_extra_folder,
            launch_rank: launch_rank(&candidate),
            name_rank: name_rank(&candidate, is_from_extra_folder),
            file,
            candidate,
        }
    }

    /// Guessed from files or the registry rather than offered by a shortcut.
    pub fn is_weak(&self) -> bool {
        match self.candidate.source {
            Source::Registry | Source::AppPaths => true,
            Source::ProgramFolders => !self.is_from_extra_folder,
            _ => false,
        }
    }

    pub fn is_vendor_listed(&self) -> bool {
        matches!(
            self.candidate.source,
            Source::StartMenu | Source::AppsFolder
        )
    }

    /// A program lying on the desktop itself, not a shortcut to one.
    pub fn is_loose_desktop_program(&self) -> bool {
        let origin = self
            .candidate
            .origin_path
            .as_deref()
            .filter(|_| self.candidate.source == Source::Desktop);
        match (origin, self.file.as_deref()) {
            (Some(origin), Some(file)) => {
                file.ends_with(".exe") && paths::normalize(origin) == file
            }
            _ => false,
        }
    }

    pub fn is_uninstaller(&self) -> bool {
        self.candidate.kind == EntryKind::Uninstaller
    }

    fn launch_target(&self) -> Option<&str> {
        self.candidate.launch.as_ref().map(|l| l.target.as_str())
    }

    /// Does not depend on the order in which the sources delivered their findings.
    pub fn compare(a: &Self, b: &Self) -> Ordering {
        fn text(a: Option<&str>, b: Option<&str>) -> Ordering {
            match (a, b) {
                (Some(a), Some(b)) => chars::compare(a, b),
                _ => a.is_some().cmp(&b.is_some()),
            }
        }
        let length = |c: &AppCandidate| c.origin_path.as_deref().map_or(0, chars::length);
        let (from, to) = (a.launch_target(), b.launch_target());
        let (x, y) = (&a.candidate, &b.candidate);
        a.launch_rank
            .cmp(&b.launch_rank)
            .then_with(|| length(x).cmp(&length(y)))
            .then_with(|| text(x.origin_path.as_deref(), y.origin_path.as_deref()))
            .then_with(|| text(from, to))
            .then_with(|| text(a.file.as_deref(), b.file.as_deref()))
            .then_with(|| text(x.arguments.as_deref(), y.arguments.as_deref()))
            .then_with(|| chars::compare(&x.name, &y.name))
    }
}

fn launch_rank(c: &AppCandidate) -> u8 {
    match c.source {
        Source::Manual => 0,
        Source::AppsFolder if c.package_family_name.is_some() => 1,
        Source::Games => 2,
        Source::StartMenu => 3,
        Source::Desktop => 4,
        Source::AppsFolder => 5,
        Source::Registry => 6,
        Source::AppPaths => 7,
        Source::ProgramFolders => 8,
    }
}

fn name_rank(c: &AppCandidate, is_from_extra_folder: bool) -> u8 {
    match c.source {
        // The plain file name was suggested by NaRa, not chosen by the user: "7zFM" must not replace "7-Zip File Manager".
        Source::Manual if is_suggested(c) => 8,
        Source::Manual => 0,
        Source::Games => 1,
        Source::StartMenu => 2,
        Source::AppsFolder => 3,
        Source::Desktop => 4,
        Source::Registry => 5,
        Source::ProgramFolders if is_from_extra_folder => 6,
        Source::AppPaths | Source::ProgramFolders => 7,
    }
}

fn is_suggested(manual: &AppCandidate) -> bool {
    manual.launch.as_ref().is_some_and(|launch| {
        // A server's shared folder is a place, not a file with a name.
        let inside = &launch.target[paths::root_length(&launch.target)..];
        let file = paths::file_name(inside);
        let stem = file.rfind('.').map_or(file, |dot| &file[..dot]);
        chars::same_ignoring_case(manual.name.trim(), stem)
    })
}
