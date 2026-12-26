//! Saves entries of the registry, checks what was saved, and only then removes them.

use crate::launching::executor::{Request, What, start};
use crate::system::{
    Hive, Key, decode, delete_key, delete_value, on_shell_thread, plain_path, real_path,
    system_folder, wait_for,
};
use nara_core::chars::{contains_ignoring_case, first};
use nara_core::log;
use nara_core::uninstalling::{
    Leftover, Reason, RegistryPlaces, WhyStayed, allows_key, removal_file, value_file,
};
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::Duration;
use windows::Win32::Foundation::ERROR_CANCELLED;
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

/// Imports a file with administrator rights. False when they were refused.
type Import = Box<dyn Fn(&str) -> bool + Send + Sync>;

pub struct RegistryRemover {
    pub(super) places: RegistryPlaces,
    /// Tests replace both, because they have no keys of the PC to try it on.
    pub(super) needs_admin: fn(&str) -> bool,
    pub(super) import: Import,
}

impl RegistryRemover {
    pub fn new(places: RegistryPlaces) -> Self {
        Self {
            places,
            needs_admin: |path| !matches!(Hive::split(path), Some((Hive::CurrentUser, _))),
            import: Box::new(import_elevated),
        }
    }

    /// For each item why it stayed, or `None` when it is gone.
    pub fn remove(&self, items: &[&Leftover], backup: &str) -> Vec<Option<WhyStayed>> {
        let mut results = vec![None; items.len()];
        let mut saved = Vec::new();
        for (index, item) in items.iter().enumerate() {
            if !allows_key(item, &self.places) {
                results[index] = Some(WhyStayed::Refused(Reason::Unclear));
            } else if !exists(item) {
                // Somebody was faster.
            } else if save(item, backup, saved.len() + 1) {
                saved.push(index);
            } else {
                results[index] = Some(WhyStayed::NotSaved);
            }
        }
        let (of_pc, own): (Vec<usize>, Vec<_>) = saved
            .into_iter()
            .partition(|&index| (self.needs_admin)(&items[index].path));
        for index in own {
            results[index] = remove_own(items[index]);
        }
        // Together, so that Windows asks once.
        if !of_pc.is_empty() {
            let together: Vec<_> = of_pc.iter().map(|&index| items[index].clone()).collect();
            let was_allowed = self.remove_of_pc(&together, backup);
            for index in of_pc {
                results[index] = exists(items[index]).then_some(if was_allowed {
                    WhyStayed::NotAllowed
                } else {
                    WhyStayed::NoAdminRights
                });
            }
        }
        results
    }

    /// False when the user refused the rights for it.
    fn remove_of_pc(&self, items: &[Leftover], folder: &str) -> bool {
        let file = format!(r"{folder}\removal.tmp.reg");
        let content = to_utf16(&removal_file(items));
        let import = || -> io::Result<bool> {
            fs::write(&file, &content)?;
            // Held open until it is done: what runs with administrator rights must be what was written here. And it is called by the
            // name that it really has, because a folder above it could be a link that leads somewhere else a moment later.
            let mut hold = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ.0)
                .open(&file)?;
            let mut written = Vec::new();
            hold.read_to_end(&mut written)?;
            if written != content {
                return Err(io::Error::other("somebody else wrote to it"));
            }
            let real = plain_path(&real_path(&hold)?);
            let real = real.ok_or_else(|| io::Error::other("its path is no text"))?;
            let was_allowed = (self.import)(&real);
            drop(hold);
            Ok(was_allowed)
        };
        let result = import();
        if let Err(error) = fs::remove_file(&file) {
            log::warn(format_args!("Could not remove {file}: {error}"));
        }
        result.unwrap_or_else(|error| {
            log::warn(format_args!(
                "Could not prepare the removal of registry entries: {error}"
            ));
            true
        })
    }
}

/// An answer that cannot be had counts as yes.
pub fn exists(item: &Leftover) -> bool {
    let Some((hive, path)) = Hive::split(&item.path) else {
        return true;
    };
    match (Key::find(hive, path), &item.value_name) {
        (Ok(None), _) => false,
        (Ok(Some(_)), None) | (Err(_), _) => true,
        (Ok(Some(key)), Some(name)) => key.has_value(name).unwrap_or(true),
    }
}

fn save(item: &Leftover, folder: &str, number: usize) -> bool {
    let name = match &item.value_name {
        Some(name) => name,
        None => item.path.rsplit('\\').next().unwrap_or(""),
    };
    let file = format!(r"{folder}\{number:02} {}.reg", file_name(name));
    let result = fs::create_dir_all(folder).and_then(|()| match &item.value_name {
        Some(name) => save_value(&item.path, name, &file),
        None => export(&item.path, &file),
    });
    // An export that failed half way must not count as a backup.
    let written = result.and_then(|()| fs::read(&file));
    match written {
        Ok(written) => contains_ignoring_case(&decode(&written), &format!("[{}]", item.path)),
        Err(error) => {
            log::warn(format_args!("Could not save {}: {error}", item.path));
            false
        }
    }
}

fn save_value(path: &str, name: &str, file: &str) -> io::Result<()> {
    let key = Hive::split(path).and_then(|(hive, path)| Key::open(hive, path));
    let value = key.and_then(|key| key.exact_text(name));
    let (text, has_variables) = value.ok_or_else(|| io::Error::other("it is no plain text"))?;
    fs::write(
        file,
        to_utf16(&value_file(path, name, &text, has_variables)),
    )
}

fn reg_exe() -> String {
    format!(r"{}\reg.exe", system_folder())
}

fn export(path: &str, file: &str) -> io::Result<()> {
    let mut process = Command::new(reg_exe())
        .args(["export", path, file, "/y", "/reg:64"])
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    if !wait_for(&process, Duration::from_secs(30)) {
        let _ = process.kill();
        return Err(io::Error::other("reg.exe takes too long"));
    }
    let status = process.wait()?;
    let failed = || io::Error::other(format!("reg.exe ended with {status}"));
    status.success().then_some(()).ok_or_else(failed)
}

/// As Windows writes such files itself.
fn to_utf16(text: &str) -> Vec<u8> {
    let units = std::iter::once(0xFEFF).chain(text.encode_utf16());
    units.flat_map(u16::to_le_bytes).collect()
}

fn remove_own(item: &Leftover) -> Option<WhyStayed> {
    let result = Hive::split(&item.path).map(|(hive, path)| match &item.value_name {
        None => delete_key(hive, path),
        Some(name) => delete_value(hive, path, name),
    });
    if let Some(Err(error)) = result {
        log::warn(format_args!("Could not remove {}: {error}", item.path));
    }
    exists(item).then_some(WhyStayed::NotAllowed)
}

fn import_elevated(file: &str) -> bool {
    let program = reg_exe();
    let arguments = format!("import \"{file}\" /reg:64");
    let result = on_shell_thread(|| {
        start(&Request {
            what: What::Name(&program),
            arguments: Some(&arguments),
            folder: None,
            as_admin: true,
            window: SW_HIDE,
        })
    });
    match result {
        Ok(process) => {
            if process.is_some_and(|process| !wait_for(&process, Duration::from_secs(60))) {
                log::warn(format_args!("reg.exe takes too long"));
            }
            true
        }
        Err(error) => {
            log::warn(format_args!("Could not start reg.exe: {error}"));
            error.code() != ERROR_CANCELLED.to_hresult()
        }
    }
}

/// A name for a file or folder. Never empty.
pub fn file_name(text: &str) -> String {
    let is_wrong = |c: char| c < ' ' || "\\/:*?\"<>|".contains(c);
    let name = text.replace(is_wrong, "_");
    let trim = |text: &str| text.trim_matches([' ', '.']).to_owned();
    match trim(first(&trim(&name), 60)) {
        name if name.is_empty() => "app".into(),
        name => name,
    }
}
