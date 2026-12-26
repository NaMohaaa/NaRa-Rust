use crate::discovery::UrlFile;
use crate::icons::APPS_FOLDER;
use crate::launching::{is_packaged, scheme};
use crate::system::{
    FileOperation, Folder, ItemList, Link, Watcher, can_add_to, can_move_away, compare_names,
    is_there, on_shell_thread, parent, read_link,
};
use nara_core::chars::{
    contains_ignoring_case, is_blank, same_ignoring_case, starts_ignoring_case, upper,
};
use nara_core::discovery::{extension, file_name, file_name_without_extension};
use nara_core::model::{ArchivedShortcut, Moment};
use nara_core::{log, own_name};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::rc::Rc;
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR, FOF_NOERRORUI, FOF_RENAMEONCOLLISION,
    FOF_SILENT,
};

const PROGRAMS: [&str; 7] = [".exe", ".com", ".bat", ".cmd", ".msc", ".cpl", ".appref-ms"];
/// Addresses that lead to something to read, and not to an app.
const DOCUMENT_SCHEMES: [&str; 5] = ["http", "https", "file", "ftp", "mailto"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopShortcut {
    pub path: String,
    pub name: String,
    /// On the desktop that all users of the PC share. Moving it needs administrator rights.
    pub is_public: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tidied {
    /// After tidying: where each shortcut was, and is now. After putting back: the given ones that are back.
    pub moved: Vec<ArchivedShortcut>,
    /// The full paths of those that stayed where they were.
    pub failed: Vec<String>,
    /// The user said no to the question for administrator rights. What needs none was moved all the same.
    pub is_cancelled: bool,
}

/// Moves shortcuts of apps off the desktop and back. Nothing is ever deleted or overwritten.
pub struct DesktopTidy {
    user: String,
    public: String,
}

/// One file to move. The name is still free in the folder.
struct Move {
    from: String,
    folder: String,
    name: String,
}

impl DesktopTidy {
    /// The real desktops, wherever OneDrive or the user has moved them.
    pub fn of_this_pc() -> Self {
        let path = |folder: Folder| folder.path().unwrap_or_default();
        Self::new(path(Folder::Desktop), path(Folder::PublicDesktop))
    }

    pub fn new(user: impl Into<String>, public: impl Into<String>) -> Self {
        Self {
            user: user.into(),
            public: public.into(),
        }
    }

    /// Shortcuts on the desktop that start an app. Never documents, folders, programs themselves, shortcuts to any of the first two or
    /// to web pages, or a shortcut to NaRa. `is_known` says whether NaRa shows the app behind a shortcut: what it does not show is
    /// left out, because it would be out of reach once it is off the desktop.
    pub fn find(&self, is_known: impl Fn(&str) -> bool) -> Vec<DesktopShortcut> {
        let mut found = on_shell_thread(|| {
            let mut found = app_shortcuts(&self.user, false);
            found.extend(app_shortcuts(&self.public, true));
            found
        });
        found.retain(|shortcut| is_known(&shortcut.path));
        found.sort_by(|a, b| compare_names(&a.name, &b.name));
        found
    }

    /// Moves the shortcuts into a folder. `owner` is the window that a question of Windows belongs to; there is one at most.
    pub fn archive(
        &self,
        items: &[DesktopShortcut],
        archive: &str,
        owner: Option<isize>,
    ) -> Tidied {
        on_shell_thread(|| {
            if let Err(error) = fs::create_dir_all(archive) {
                log::warn(format_args!("Could not make {archive}: {error}"));
            }
            let mut names = Names::default();
            let mut seen = HashSet::new();
            let plan: Vec<_> = items
                .iter()
                .filter(|item| seen.insert(upper(&item.path)))
                .map(|item| Move {
                    from: item.path.clone(),
                    folder: archive.to_owned(),
                    name: names.free_in(archive, file_name(&item.path)),
                })
                .collect();
            let (moved, is_cancelled) = perform(&plan, owner);
            let now = Moment::now();
            let mut result = Tidied {
                is_cancelled,
                ..Tidied::default()
            };
            for step in plan {
                match moved.get(&upper(&step.from)) {
                    Some(to) => result.moved.push(ArchivedShortcut {
                        original_path: step.from,
                        archived_path: to.clone(),
                        moved_at: now,
                    }),
                    None => result.failed.push(step.from),
                }
            }
            result.report("tidied")
        })
    }

    /// Puts shortcuts back on the desktop they came from, under a new name if theirs is taken by now.
    pub fn restore(
        &self,
        items: &[ArchivedShortcut],
        archive: &str,
        owner: Option<isize>,
    ) -> Tidied {
        on_shell_thread(|| {
            let mut result = Tidied::default();
            let mut names = Names::default();
            let (mut seen, mut sources) = (HashSet::new(), HashSet::new());
            let (mut plan, mut planned) = (Vec::new(), Vec::new());
            for item in items {
                if !seen.insert(upper(&item.archived_path)) {
                    continue;
                }
                let archived = find_archived(item, archive);
                let Some(from) = archived.filter(|path| sources.insert(upper(path))) else {
                    // Explorer's "undo" brings files back as well.
                    if Path::new(&item.original_path).is_file() {
                        result.moved.push(item.clone());
                    } else {
                        result.failed.push(item.archived_path.clone());
                    }
                    continue;
                };
                // The desktop moves too when OneDrive takes care of it, and its old folder often stays behind. So only the present ones
                // count.
                let was_in = parent(&item.original_path);
                let is_public = was_in.is_some_and(|f| same_ignoring_case(&f, &self.public));
                let folder = if is_public { &self.public } else { &self.user };
                plan.push(Move {
                    from,
                    folder: folder.clone(),
                    name: names.free_in(folder, file_name(&item.original_path)),
                });
                planned.push(item);
            }
            let (moved, is_cancelled) = perform(&plan, owner);
            for (step, item) in plan.into_iter().zip(planned) {
                if moved.contains_key(&upper(&step.from)) {
                    result.moved.push(item.clone());
                } else {
                    result.failed.push(step.from);
                }
            }
            result.is_cancelled = is_cancelled;
            result.report("put back")
        })
    }
}

impl Tidied {
    fn report(self, what: &str) -> Self {
        log::info(format_args!(
            "Desktop shortcuts {what}: {}, not moved: {}{}",
            self.moved.len(),
            self.failed.len(),
            if self.is_cancelled {
                ", administrator rights refused"
            } else {
                ""
            }
        ));
        self
    }
}

/// Where such a shortcut is now, or `None` when it is gone. When OneDrive starts or stops taking care of the documents, they move, and
/// the archive with them. So it is looked for in the present archive as well.
pub fn find_archived(item: &ArchivedShortcut, archive: &str) -> Option<String> {
    let here = format!(r"{archive}\{}", file_name(&item.archived_path));
    let mut places = [item.archived_path.clone(), here].into_iter();
    places.find(|path| Path::new(path).is_file())
}

/// Finds names that are free, also among the files that are still on their way.
#[derive(Default)]
struct Names(HashSet<String>);

impl Names {
    fn free_in(&mut self, folder: &str, file: &str) -> String {
        let (name, ending) = file.split_at(file_name_without_extension(file).len());
        let numbered = (2..).map(|number| format!("{name} ({number}){ending}"));
        let mut names = std::iter::once(file.to_owned()).chain(numbered);
        let is_free = |name: &String| {
            let path = format!(r"{folder}\{name}");
            // Marked as taken only when it is free on the disk too.
            !self.0.contains(&upper(&path)) && !Path::new(&path).exists()
        };
        let name = names.find(is_free).unwrap_or_else(|| file.to_owned());
        self.0.insert(upper(&format!(r"{folder}\{name}")));
        name
    }
}

type Moved = HashMap<String, String>;

/// First what the user may move alone, then the rest with administrator rights. So refusing those costs only the rest.
fn perform(plan: &[Move], owner: Option<isize>) -> (Moved, bool) {
    let mut writable = HashMap::new();
    let mut is_free = |step: &Move| {
        can_move_away(&step.from)
            && *writable
                .entry(upper(&step.folder))
                .or_insert_with(|| can_add_to(&step.folder))
    };
    let there = plan.iter().filter(|step| Path::new(&step.from).is_file());
    let (free, guarded): (Vec<_>, Vec<_>) = there.partition(|step| is_free(step));
    let (mut moved, is_cancelled) = move_files(&free, false, owner);
    let (others, is_refused) = move_files(&guarded, true, owner);
    moved.extend(others);
    (moved, is_cancelled || is_refused)
}

/// Learns where each file ended up.
#[derive(Default)]
struct Destinations(RefCell<Moved>);

impl Watcher for Destinations {
    fn moved(&self, from: &str, to: String) {
        self.0.borrow_mut().insert(upper(from), to);
    }
}

/// All as one operation, and so with one question at most. Tells the new path of each that moved, by its old one in capitals.
fn move_files(plan: &[&Move], needs_admin: bool, owner: Option<isize>) -> (Moved, bool) {
    let mut done = Moved::new();
    if plan.is_empty() {
        return (done, false);
    }
    let how = FOF_SILENT
        | FOF_RENAMEONCOLLISION
        | FOF_NOCONFIRMATION
        | FOF_ALLOWUNDO
        | FOF_NOCONFIRMMKDIR
        | FOF_NOERRORUI;
    let new_places = Rc::new(Destinations::default());
    let operation = match FileOperation::new(how, needs_admin, owner, new_places.clone()) {
        Ok(operation) => operation,
        Err(error) => {
            log::warn(format_args!("Windows does not move files: {error}"));
            return (done, false);
        }
    };
    let mut queued = 0;
    for step in plan {
        match operation.move_to(&step.from, &step.folder, &step.name) {
            Ok(()) => queued += 1,
            Err(error) => log::warn(format_args!("Could not prepare {}: {error}", step.from)),
        }
    }
    if queued == 0 {
        return (done, false);
    }
    let is_stopped = operation.perform();
    // The disk has the last word. What Windows said only helps when the name is not the planned one.
    let new_places = new_places.0.borrow();
    for step in plan {
        let from = upper(&step.from);
        let planned = || format!(r"{}\{}", step.folder, step.name);
        let to = new_places.get(&from).cloned().unwrap_or_else(planned);
        if !is_there(&step.from) && Path::new(&to).is_file() {
            done.insert(from, to);
        }
    }
    let is_cancelled = is_stopped && done.len() < plan.len();
    (done, is_cancelled)
}

// ---- What counts as the shortcut of an app --------------------------------------------------------

fn app_shortcuts(desktop: &str, is_public: bool) -> Vec<DesktopShortcut> {
    let files = match fs::read_dir(desktop) {
        Ok(files) => files,
        Err(error) => {
            log::warn(format_args!("Could not list {desktop}: {error}"));
            return Vec::new();
        }
    };
    let files = files.flatten().filter(|file| {
        let kind = file.file_type();
        kind.is_ok_and(|kind| !kind.is_dir())
    });
    let paths = files.filter_map(|file| file.path().into_os_string().into_string().ok());
    let apps = paths.filter(|path| is_app_shortcut(path));
    apps.map(|path| DesktopShortcut {
        name: file_name_without_extension(&path).to_owned(),
        path,
        is_public,
    })
    .collect()
}

pub(super) fn is_app_shortcut(file: &str) -> bool {
    match extension(file).as_str() {
        ".appref-ms" => true,
        ".url" => UrlFile::read(file).is_some_and(|file| is_app_address(&file.url)),
        ".lnk" => read_link(file).is_some_and(|link| leads_to_app(&link)),
        _ => false,
    }
}

/// "steam://rungameid/…" starts something; a web address is a document.
fn is_app_address(address: &str) -> bool {
    let is_document = |scheme| {
        let mut all = DOCUMENT_SCHEMES.iter();
        all.any(|document| same_ignoring_case(document, scheme))
    };
    scheme(address).is_some_and(|scheme| !is_document(scheme))
}

fn leads_to_app(link: &Link) -> bool {
    // From Windows Installer. Only that knows the real target, which always is a program.
    if link.is_advertised {
        return true;
    }
    if let Some(target) = &link.target {
        return leads_to_program(target, link.arguments.as_deref());
    }
    if let Some(address) = &link.uri {
        return is_app_address(address);
    }
    match &link.shell_target {
        // Places such as the Recycle Bin.
        Some(place) if starts_ignoring_case(place, "::") => false,
        Some(id) => is_in_apps_folder(id),
        None => {
            let id = link.aumid.as_deref();
            id.is_some_and(|id| is_packaged(id) || is_in_apps_folder(id))
        }
    }
}

fn is_in_apps_folder(id: &str) -> bool {
    ItemList::parse(&format!("{APPS_FOLDER}{id}")).is_ok()
}

fn leads_to_program(target: &str, arguments: Option<&str>) -> bool {
    if !PROGRAMS.contains(&extension(target).as_str()) || Path::new(target).is_dir() {
        return false;
    }
    let is_this = std::env::current_exe().is_ok_and(|own| {
        own.to_str()
            .is_some_and(|own| same_ignoring_case(own, target))
    });
    if is_this || own_name::is_program(target) {
        return false;
    }
    // "explorer.exe D:\Photos" is a folder in disguise; "explorer.exe shell:AppsFolder\…" is an app.
    !same_ignoring_case(file_name(target), "explorer.exe")
        || is_blank(arguments)
        || arguments.is_some_and(|text| contains_ignoring_case(text, "shell:AppsFolder"))
}
