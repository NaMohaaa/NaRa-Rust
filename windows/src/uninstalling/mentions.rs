//! Names services and scheduled tasks that still start something from a folder that is gone. They are only named, never touched.

use crate::system::{Hive, Key, expand_variables};
use nara_core::chars::contains_ignoring_case;
use nara_core::discovery::is_under;
use nara_core::log;
use nara_core::uninstalling::{Mention, program_of};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::TaskScheduler::{
    ITaskFolder, ITaskService, TASK_ENUM_HIDDEN, TaskScheduler,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, Result};

/// Needs an [`Apartment`](crate::system::Apartment).
pub fn of(folder: &str) -> Vec<Mention> {
    let mut found = services(folder);
    if let Err(error) = scheduled_tasks(folder, &mut found) {
        // Only a hint that is missing.
        log::warn(format_args!(
            "Could not look through the scheduled tasks: {error}"
        ));
    }
    found
}

fn services(folder: &str) -> Vec<Mention> {
    let services = Key::open(Hive::LocalMachine, r"SYSTEM\CurrentControlSet\Services");
    let Some(services) = services else {
        return Vec::new();
    };
    let names = services.sub_key_names().into_iter();
    let is_from_there = |name: &String| {
        let command = services.sub_key(name).and_then(|s| s.text("ImagePath"));
        let command = command.map(|command| expand_variables(&command));
        let program = command.and_then(|c| program_of(c.strip_prefix(r"\??\").unwrap_or(&c)));
        program.is_some_and(|program| is_under(&program, folder))
    };
    names.filter(is_from_there).map(Mention::Service).collect()
}

fn scheduled_tasks(folder: &str, found: &mut Vec<Mention>) -> Result<()> {
    // SAFETY: plain calls, whose texts live long enough.
    let root = unsafe {
        let scheduler: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let nothing = VARIANT::default();
        scheduler.Connect(&nothing, &nothing, &nothing, &nothing)?;
        scheduler.GetFolder(&BSTR::from(r"\"))?
    };
    // In XML some signs are written differently.
    let plain = format!(r"{folder}\");
    let escaped = plain.replace('&', "&amp;").replace('\'', "&apos;");
    look_through(&root, &[plain, escaped], found)
}

fn look_through(folder: &ITaskFolder, texts: &[String], found: &mut Vec<Mention>) -> Result<()> {
    // SAFETY: plain calls; the lists count from one.
    unsafe {
        let tasks = folder.GetTasks(TASK_ENUM_HIDDEN.0)?;
        for index in 1..=tasks.Count()? {
            let task = tasks.get_Item(&VARIANT::from(index))?;
            let Ok(xml) = task.Xml() else {
                continue;
            };
            let xml = xml.to_string();
            if texts.iter().any(|text| contains_ignoring_case(&xml, text)) {
                found.push(Mention::Task(task.Name()?.to_string()));
            }
        }
        let folders = folder.GetFolders(0)?;
        for index in 1..=folders.Count()? {
            look_through(&folders.get_Item(&VARIANT::from(index))?, texts, found)?;
        }
    }
    Ok(())
}
