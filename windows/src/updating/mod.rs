//! Going online for updates, and running the setup of a newer version over this one.

#[cfg(test)]
mod tests;
mod web;

pub use web::WinHttp;

use crate::launching::{environment, executor};
use nara_core::log;
use nara_core::updates::{Setup, UpdateError};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitStatus};
use windows::Win32::System::Threading::CREATE_BREAKAWAY_FROM_JOB;

/// Only a copy that the setup put there can be updated by it. One that was copied or built stays as it is.
pub fn is_installed(folder: &Path) -> bool {
    folder.join("unins000.exe").is_file()
}

/// Runs the setup. It asks NaRa to quit and starts the new version at the end, so when all goes well this never returns. Holding on
/// to the checked file is what guarantees that this very file is started.
pub fn run_setup(setup: &Setup, folder: &Path) -> Result<ExitStatus, UpdateError> {
    run(setup.path(), folder)
}

fn run(setup: &Path, folder: &Path) -> Result<ExitStatus, UpdateError> {
    let start = |may_leave| {
        let mut command = command(setup, folder);
        if may_leave {
            command.creation_flags(CREATE_BREAKAWAY_FROM_JOB.0);
        }
        command.spawn()
    };
    // Whatever NaRa was started from may take its programs along when it ends.
    let mut child = start(executor::is_in_open_job()).map_err(|error| {
        log::warn(format_args!("The setup didn't start: {error}"));
        UpdateError::NotStarted
    })?;
    log::info(format_args!("Started {}", setup.display()));
    child.wait().map_err(|error| {
        log::warn(format_args!("The setup can't be watched: {error}"));
        UpdateError::NotStarted
    })
}

fn command(setup: &Path, folder: &Path) -> Command {
    let mut command = Command::new(setup);
    let folder = folder.to_string_lossy();
    // Without the last backslash: in front of a closing quote it would mean something else. A whole drive needs it.
    let folder = match folder.trim_end_matches('\\') {
        drive if drive.ends_with(':') => &folder,
        folder => folder,
    };
    command.args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/UPDATE=1"]);
    command.arg(format!("/DIR={folder}"));
    // The new NaRa inherits these. Its own stay: they say which running copy the setup has to ask to quit.
    for (name, value) in environment::changes_now() {
        match value {
            _ if is_own(&name) => {}
            Some(value) => drop(command.env(name, value)),
            None => drop(command.env_remove(name)),
        }
    }
    command
}

fn is_own(name: &str) -> bool {
    ["NARA_", "NEXUS_"]
        .iter()
        .any(|start| nara_core::chars::starts_ignoring_case(name, start))
}
