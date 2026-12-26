//! Starts apps, opens their folder, and puts shortcuts on the desktop.

pub(crate) mod environment;
pub(crate) mod executor;
mod packages;
mod shortcuts;
#[cfg(test)]
mod tests;

use crate::icons::APPS_FOLDER;
use crate::system::{ItemList, expand, on_shell_thread, parent, read_link};
use executor::execute;
use nara_core::chars::{ends_ignoring_case, is_blank, rest_ignoring_case, same_ignoring_case};
use nara_core::discovery::{extension, is_on_server};
use nara_core::launching::LaunchError;
use nara_core::log;
use nara_core::model::{AppEntry, LaunchKind, LaunchSpec};
use nara_core::pattern::Pattern;
use std::fs;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    ACTIVATEOPTIONS, ASSOCF, ASSOCF_IS_PROTOCOL, ASSOCSTR_COMMAND, ASSOCSTR_PROGID,
    ApplicationActivationManager, AssocQueryStringW, IApplicationActivationManager,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, SHOW_WINDOW_CMD, SW_SHOWNORMAL,
};
use windows::core::{HSTRING, PCWSTR};

pub use environment::{own as own_variables, tidy as tidy_environment};
pub(crate) use packages::is_packaged;

type Outcome = Result<(), LaunchError>;

/// Every call waits until Windows is done with it, which can take as long as a question to the user is open. So none belongs on the
/// thread of the window.
pub struct Launcher {
    /// Where new shortcuts go, when not on the user's desktop.
    shortcuts: Option<String>,
    window: SHOW_WINDOW_CMD,
}

impl Default for Launcher {
    fn default() -> Self {
        Self {
            shortcuts: None,
            window: SW_SHOWNORMAL,
        }
    }
}

/// An error of Windows as one for the user.
pub(crate) fn failure(error: &windows::core::Error, subject: &str, as_admin: bool) -> LaunchError {
    let reason = Some(error.message().trim().to_owned()).filter(|reason| !reason.is_empty());
    LaunchError::windows(error.code().0.cast_unsigned(), subject, as_admin, reason)
}

/// A new thread each time: while a question of Windows is open, the next app must still start.
fn guarded<T: Send>(
    what: &str,
    subject: &str,
    work: impl FnOnce() -> Result<T, LaunchError> + Send,
) -> Result<T, LaunchError> {
    let result = on_shell_thread(work);
    if let Err(error) = &result
        && *error != LaunchError::Cancelled
    {
        log::warn(format_args!("Could not {what} {subject}: {error:?}"));
    }
    result
}

impl Launcher {
    pub fn launch(&self, spec: &LaunchSpec, as_admin: bool) -> Outcome {
        guarded("launch", &spec.target, || match spec.kind {
            LaunchKind::AppsFolder => self.launch_item(spec, &spec.target, as_admin),
            LaunchKind::Uri => self.launch_uri(spec),
            LaunchKind::ShellItem => self.launch_file(spec, as_admin),
        })
    }

    fn launch_file(&self, spec: &LaunchSpec, as_admin: bool) -> Outcome {
        let target = expand(&spec.target).ok_or(LaunchError::NoProgram)?;
        // Windows looks up a bare name like "notepad.exe" by itself, so only full paths can be checked.
        if is_gone(&target) {
            return Err(LaunchError::Missing(target));
        }
        // Windows would search the disk for seconds, and then say that it was cancelled.
        if ends_ignoring_case(&target, ".lnk")
            && let Some(dead) = shortcuts::dead_target(&target)
        {
            return Err(LaunchError::Missing(dead));
        }
        let folder = working_directory(&target, spec.working_directory.as_deref());
        execute(&executor::Request {
            what: executor::What::Name(&target),
            arguments: spec.arguments.as_deref(),
            folder: folder.as_deref(),
            as_admin,
            window: self.window,
        })
        .map_err(|error| failure(&error, &target, as_admin))
    }

    fn launch_item(&self, spec: &LaunchSpec, target: &str, as_admin: bool) -> Outcome {
        let id = app_id(target);
        let arguments = spec.arguments.as_deref();
        if !as_admin && is_packaged(id) {
            match activate(id, arguments) {
                Ok(()) => return Ok(()),
                // Some refuse this while they are updated, but still open through the shell.
                Err(error) => log::warn(format_args!("Cannot activate {id}: {error}")),
            }
        }
        let item = ItemList::parse(&format!("{APPS_FOLDER}{id}"));
        let item = item.map_err(|_| LaunchError::NotRegistered)?;
        if let Some(program) = item.link_target().filter(|program| is_gone(program)) {
            return Err(LaunchError::Missing(program));
        }
        let folder = existing_folder(spec.working_directory.as_deref());
        execute(&executor::Request {
            what: executor::What::Item(&item),
            arguments,
            folder: folder.as_deref(),
            as_admin,
            window: self.window,
        })
        .map_err(|error| {
            let name = item.display_name();
            failure(&error, name.as_deref().unwrap_or(id), as_admin)
        })
    }

    fn launch_uri(&self, spec: &LaunchSpec) -> Outcome {
        let uri = spec.target.trim();
        // People type these into the edit dialog, where they look like any other address.
        if rest_ignoring_case(uri, APPS_FOLDER).is_some() {
            return self.launch_item(spec, uri, false);
        }
        let scheme = scheme(uri).ok_or_else(|| LaunchError::NotAnAddress(uri.to_owned()))?;
        // Windows would offer to look for an app in the Store.
        if !same_ignoring_case(scheme, "shell") && !has_handler(scheme) {
            return Err(LaunchError::NoHandler(scheme.to_owned()));
        }
        execute(&executor::Request {
            what: executor::What::Name(uri),
            arguments: spec.arguments.as_deref(),
            folder: None,
            as_admin: false,
            window: self.window,
        })
        .map_err(|error| failure(&error, uri, false))
    }

    pub fn can_run_as_admin(&self, entry: &AppEntry) -> bool {
        let target = entry.target_path.as_deref();
        let launched = entry.launch.target.as_str();
        match entry.launch.kind {
            LaunchKind::Uri => false,
            LaunchKind::AppsFolder if is_packaged(launched) => {
                packages::is_full_trust(launched, entry.install_location.as_deref())
            }
            // Desktop programs are there as "{folder}\7-Zip\7zFM.exe", or with an id that says nothing.
            LaunchKind::AppsFolder => can_be_elevated(target.unwrap_or(launched)),
            LaunchKind::ShellItem => {
                let launched = expand(launched).unwrap_or_default();
                if !ends_ignoring_case(&launched, ".lnk") {
                    return can_be_elevated(&launched);
                }
                let known = target.map(String::from);
                let target = known.or_else(|| on_shell_thread(|| read_link(&launched)?.target));
                target.is_some_and(|target| can_be_elevated(&target))
            }
        }
    }

    pub fn can_open_location(&self, entry: &AppEntry) -> bool {
        entry.package_family_name.is_some() || find_location(entry).is_some()
    }

    /// Shows a file selected in its folder. A folder is opened itself: selecting "Firefox" inside "Program Files" is not what the user
    /// asked for.
    pub fn open_location(&self, entry: &AppEntry) -> Outcome {
        guarded("open the folder of", &entry.name, || {
            // SAFETY: a plain call.
            let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
            let place = find_location(entry);
            if let Some(place) = &place
                && let Ok(item) = ItemList::parse(place)
            {
                let result = if existing_folder(Some(place)).is_some() {
                    open_folder(&item)
                } else {
                    item.select_in_explorer()
                };
                match result {
                    Ok(()) => return Ok(()),
                    Err(error) => log::warn(format_args!("Cannot show {place}: {error}")),
                }
            }
            if entry.package_family_name.is_none() {
                return Err(match &entry.target_path {
                    Some(gone) => LaunchError::Missing(gone.clone()),
                    None => LaunchError::UnknownPlace(entry.name.clone()),
                });
            }
            let apps = ItemList::parse(APPS_FOLDER.trim_end_matches('\\'));
            let apps = apps.map_err(|_| LaunchError::NoAppsFolder)?;
            open_folder(&apps).map_err(|_| LaunchError::NoAppsFolder)
        })
    }

    /// Never replaces anything. Returns the path of the new shortcut.
    pub fn create_desktop_shortcut(
        &self,
        entry: &AppEntry,
        name: &str,
        spec: &LaunchSpec,
    ) -> Result<String, LaunchError> {
        guarded("create a shortcut to", &entry.name, || {
            let folder = self.shortcuts.clone();
            shortcuts::create(folder, entry, name, spec).inspect(|file| {
                log::info(format_args!("Created {file}"));
            })
        })
    }
}

fn open_folder(item: &ItemList) -> windows::core::Result<()> {
    execute(&executor::Request {
        what: executor::What::Item(item),
        arguments: None,
        folder: None,
        as_admin: false,
        window: SW_SHOWNORMAL,
    })
}

fn activate(id: &str, arguments: Option<&str>) -> windows::core::Result<()> {
    let arguments = arguments
        .filter(|text| !is_blank(Some(text)))
        .map(HSTRING::from);
    // SAFETY: plain calls; the texts live as long as they do.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let how = CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER;
        let manager: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, how)?;
        let arguments = arguments
            .as_ref()
            .map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr()));
        manager.ActivateApplication(&HSTRING::from(id), arguments, ACTIVATEOPTIONS(0))?;
    }
    Ok(())
}

/// The id of an item of the Apps folder, whether or not the folder is written in front of it.
fn app_id(target: &str) -> &str {
    rest_ignoring_case(target, APPS_FOLDER).unwrap_or(target)
}

/// The scheme of an address that Windows can open. One letter would be a drive.
pub(crate) fn scheme(uri: &str) -> Option<&str> {
    static ADDRESS: Pattern = Pattern::new(&[r"^[a-z][a-z0-9+.\-]+:[^\s\x00-\x1F]"]);
    let is_address = ADDRESS.is_match(uri) && !uri.contains(char::is_control);
    is_address
        .then(|| uri.split_once(':'))
        .flatten()
        .map(|(scheme, _)| scheme)
}

pub(crate) fn has_handler(scheme: &str) -> bool {
    let scheme = HSTRING::from(scheme);
    [ASSOCSTR_PROGID, ASSOCSTR_COMMAND].into_iter().any(|what| {
        let mut length = 0;
        let how = ASSOCF(ASSOCF_IS_PROTOCOL.0);
        // SAFETY: without a buffer it only says how long the answer is.
        let result =
            unsafe { AssocQueryStringW(how, what, &scheme, PCWSTR::null(), None, &mut length) };
        result.is_ok() && length > 1
    })
}

/// Programs expect to start in their own folder. Shortcuts have a setting of their own, which this would replace.
fn working_directory(target: &str, wanted: Option<&str>) -> Option<String> {
    existing_folder(wanted).or_else(|| {
        let is_own = !is_shortcut(target) && is_full_path(target);
        is_own.then(|| parent(target)).flatten()
    })
}

/// Windows refuses to start a program in a folder that is gone, although the program itself is fine.
fn existing_folder(path: Option<&str>) -> Option<String> {
    let path = expand(path?)?;
    fs::metadata(&path)
        .is_ok_and(|details| details.is_dir())
        .then_some(path)
}

fn existing_file(path: Option<&str>) -> Option<String> {
    let path = expand(path?).filter(|path| is_full_path(path))?;
    fs::metadata(&path)
        .is_ok_and(|details| details.is_file())
        .then_some(path)
}

fn is_full_path(path: &str) -> bool {
    let is_on_drive =
        matches!(path.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic());
    is_on_drive || is_on_server(path)
}

fn is_shortcut(path: &str) -> bool {
    matches!(extension(path).as_str(), ".lnk" | ".url" | ".appref-ms")
}

fn can_be_elevated(path: &str) -> bool {
    let endings = [".exe", ".com", ".bat", ".cmd", ".msc"];
    endings
        .iter()
        .any(|ending| ends_ignoring_case(path, ending))
}

/// Certainly not there. What cannot be reached or may not be seen is not gone.
pub(crate) fn is_gone(path: &str) -> bool {
    const FILE_NOT_FOUND: i32 = 2;
    const PATH_NOT_FOUND: i32 = 3;
    is_full_path(path)
        && fs::symlink_metadata(path).is_err_and(|error| {
            matches!(error.raw_os_error(), Some(FILE_NOT_FOUND | PATH_NOT_FOUND))
        })
}

/// The program, else a shortcut to it, else the folder it was installed in.
fn find_location(entry: &AppEntry) -> Option<String> {
    let full_folder = |path: Option<&str>| existing_folder(path).filter(|path| is_full_path(path));
    let installed = full_folder(entry.install_location.as_deref());
    if let Some(family) = &entry.package_family_name {
        return installed.or_else(|| packages::find_folder(family));
    }
    let launched = Some(entry.launch.target.as_str());
    let launched = launched.filter(|_| entry.launch.kind == LaunchKind::ShellItem);
    let mut shortcuts = entry
        .origin_paths
        .iter()
        .filter(|origin| is_shortcut(origin));
    existing_file(entry.target_path.as_deref())
        .or_else(|| existing_file(launched))
        .or_else(|| full_folder(launched))
        .or_else(|| shortcuts.find_map(|origin| existing_file(Some(origin))))
        .or(installed)
}
