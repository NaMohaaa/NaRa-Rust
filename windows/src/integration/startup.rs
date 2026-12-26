use crate::discovery::split_command;
use crate::system::{Folder, Hive, Key, Value, delete_value, set_value};
use nara_core::chars::same_ignoring_case;
use nara_core::diary::StartupProgram;
use nara_core::discovery::strip_decorations;
use nara_core::log;
use std::fs;
use windows::core::Result;

const VERSION: &str = r"Software\Microsoft\Windows\CurrentVersion";
const RUN_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
/// Where Task Manager writes down what the user switched off.
const APPROVED: &str = r"Explorer\StartupApproved";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupState {
    Off,
    On,
    /// NaRa is registered, but the user switched it off in Task Manager or Settings. Windows does not start it.
    BlockedInWindows,
}

/// "Start with Windows", for the current user. It can be seen and switched in Task Manager like that of any other app.
pub struct Startup {
    name: String,
    root: String,
}

impl Startup {
    /// `name` is what Windows calls the entry, so two versions of NaRa need two names.
    pub fn new(name: impl Into<String>) -> Self {
        Self::below(name, VERSION)
    }

    pub(super) fn below(name: impl Into<String>, root: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            root: root.into(),
        }
    }

    fn run(&self) -> String {
        format!(r"{}\Run", self.root)
    }

    fn approved(&self) -> String {
        format!(r"{}\{APPROVED}\Run", self.root)
    }

    pub fn state(&self) -> StartupState {
        let run = Key::open(Hive::CurrentUser, &self.run());
        if run.and_then(|run| run.text(&self.name)).is_none() {
            return StartupState::Off;
        }
        let approved = Key::open(Hive::CurrentUser, &self.approved());
        if is_allowed(approved.as_ref(), &self.name) {
            StartupState::On
        } else {
            StartupState::BlockedInWindows
        }
    }

    /// Also lifts a block set in Task Manager, because the user has just asked for it here. False when Windows did not allow it.
    pub fn switch_on(&self, program: &str, arguments: &str) -> bool {
        let arguments = arguments.trim();
        let space = if arguments.is_empty() { "" } else { " " };
        let command = Value::Text(format!("\"{program}\"{space}{arguments}"));
        let run = self.run();
        let key = Key::open(Hive::CurrentUser, &run);
        let is_same = key.and_then(|key| key.value(&self.name)).as_ref() == Some(&command);
        self.report(|| {
            if !is_same {
                set_value(Hive::CurrentUser, &run, &self.name, &command)?;
            }
            delete_value(Hive::CurrentUser, &self.approved(), &self.name)
        })
    }

    pub fn switch_off(&self) -> bool {
        self.report(|| {
            delete_value(Hive::CurrentUser, &self.run(), &self.name)?;
            delete_value(Hive::CurrentUser, &self.approved(), &self.name)
        })
    }

    fn report(&self, change: impl FnOnce() -> Result<()>) -> bool {
        change()
            .inspect_err(|e| {
                log::warn(format_args!("Could not change the start with Windows: {e}"))
            })
            .is_ok()
    }
}

/// The first byte is 2 or 6 when it is allowed, and 3 or 7 when it was switched off, followed by the time of that. Without a value it
/// is allowed.
fn is_allowed(approved: Option<&Key>, name: &str) -> bool {
    match approved.and_then(|key| key.value(name)) {
        Some(Value::Other(flags)) => flags.first().is_none_or(|first| first & 1 == 0),
        _ => true,
    }
}

/// What Windows starts when the user signs in: the Run keys and Startup folders of the user and the PC. `None` when a part cannot be
/// read, since what is missing then has not stopped starting.
pub fn startup_programs() -> Option<Vec<StartupProgram>> {
    read_programs()
        .inspect_err(|e| log::warn(format_args!("Could not read what starts with Windows: {e}")))
        .ok()
}

fn read_programs() -> Result<Vec<StartupProgram>> {
    let run = format!(r"{VERSION}\Run");
    let (user, pc) = (Hive::CurrentUser, Hive::LocalMachine);
    let mut found = Vec::new();
    read_key(&mut found, user, &run, "Run")?;
    read_key(&mut found, pc, &run, "Run")?;
    read_key(&mut found, pc, RUN_32, "Run32")?;
    read_folder(&mut found, user, Folder::Startup)?;
    read_folder(&mut found, pc, Folder::CommonStartup)?;
    Ok(found)
}

/// Both parts of the diary's name for an entry; it must stay the same for good.
fn hive_name(hive: Hive) -> &'static str {
    match hive {
        Hive::CurrentUser => "CurrentUser",
        Hive::LocalMachine => "LocalMachine",
    }
}

fn read_key(found: &mut Vec<StartupProgram>, hive: Hive, path: &str, list: &str) -> Result<()> {
    let Some(run) = Key::find(hive, path)? else {
        return Ok(());
    };
    let approved = Key::find(hive, &format!(r"{VERSION}\{APPROVED}\{list}"))?;
    for name in run.value_names().into_iter().filter(|n| !n.is_empty()) {
        if let Some(command) = run.text(&name) {
            let key = format!(r"{}\{list}\{name}", hive_name(hive));
            let is_allowed = is_allowed(approved.as_ref(), &name);
            found.push(from_command(key, name.trim(), &command, is_allowed));
        }
    }
    Ok(())
}

fn read_folder(found: &mut Vec<StartupProgram>, hive: Hive, folder: Folder) -> Result<()> {
    let Some(files) = folder.path().map(fs::read_dir) else {
        return Ok(());
    };
    let files = match files {
        Ok(files) => files,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let approved = Key::find(hive, &format!(r"{VERSION}\{APPROVED}\StartupFolder"))?;
    for file in files {
        let file = file?;
        let name = file.file_name().to_string_lossy().into_owned();
        if file.file_type()?.is_dir() || same_ignoring_case(&name, "desktop.ini") {
            continue;
        }
        found.push(StartupProgram {
            key: format!(r"{}\StartupFolder\{name}", hive_name(hive)),
            is_allowed: is_allowed(approved.as_ref(), &name),
            name: strip_decorations(&name),
            path: None,
            arguments: None,
        });
    }
    Ok(())
}

pub(super) fn from_command(
    key: String,
    name: &str,
    command: &str,
    is_allowed: bool,
) -> StartupProgram {
    let (path, arguments) = split_command(command.trim()).unzip();
    let arguments = arguments.map(str::trim).filter(|text| !text.is_empty());
    StartupProgram {
        key,
        name: name.to_owned(),
        path,
        arguments: arguments.map(str::to_owned),
        is_allowed,
    }
}
