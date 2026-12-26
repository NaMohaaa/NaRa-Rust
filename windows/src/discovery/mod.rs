//! The places where Windows and others write down which applications there are.

mod app_paths;
mod apps_folder;
mod candidates;
mod desktop;
mod games;
mod listing;
mod localized;
mod manual;
mod probe;
mod program_files;
mod program_folders;
mod registry;
mod scanner;
mod start_menu;
#[cfg(test)]
mod tests;
mod url_file;

pub(crate) use candidates::LAUNCHABLE;
pub(crate) use games::libraries_of_this_pc as game_libraries;
pub(crate) use listing::{created_at, is_cloud_only, shortcut_files};
pub use probe::DiskProbe;
pub(crate) use probe::is_remote;
pub use program_files::inspect;
pub(crate) use registry::{UNINSTALL_KEYS, split as split_command};
pub use registry::{icon_file, program_of};
pub use url_file::UrlFile;

use crate::system::Apartment;
use nara_core::Cancellation;
use nara_core::catalog::{AppSource, ScanOptions};
use nara_core::model::{AppCandidate, Source};
use std::sync::Arc;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

pub(crate) type Found = Result<Vec<AppCandidate>, String>;
pub(crate) type State = Result<Option<String>, String>;

/// A source stops at the next chance once nobody waits for it any more.
fn go_on(cancellation: &Cancellation) -> Result<(), String> {
    if cancellation.is_cancelled() {
        return Err("Cancelled".into());
    }
    Ok(())
}

/// Every place where applications can be registered.
pub fn sources() -> Vec<Arc<dyn AppSource>> {
    vec![
        shell(apps_folder::AppsFolder),
        shell(start_menu::StartMenu::default()),
        shell(desktop::Desktop),
        shell(registry::Registry),
        shell(app_paths::AppPaths),
        shell(program_folders::ProgramFolders),
        shell(games::Games),
        shell(manual::Manual),
    ]
}

/// For tests: only the shortcuts below one folder.
pub fn shortcuts_below(folder: &str, kind: Source) -> Arc<dyn AppSource> {
    shell(start_menu::StartMenu::only(folder, kind))
}

fn shell(source: impl AppSource + 'static) -> Arc<dyn AppSource> {
    Arc::new(OnShellThread(source))
}

/// The scan gives every source a new thread. The shell wants it prepared, and the user wants it to stay behind what they do.
struct OnShellThread<S>(S);

impl<S: AppSource> AppSource for OnShellThread<S> {
    fn kind(&self) -> Source {
        self.0.kind()
    }

    fn fingerprint(&self, options: &ScanOptions, cancellation: &Cancellation) -> State {
        // SAFETY: the handle always means the thread that asks.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
        self.0.fingerprint(options, cancellation)
    }

    fn scan(&self, options: &ScanOptions, cancellation: &Cancellation) -> Found {
        let _apartment = Apartment::enter().map_err(|e| e.to_string())?;
        self.0.scan(options, cancellation)
    }
}
