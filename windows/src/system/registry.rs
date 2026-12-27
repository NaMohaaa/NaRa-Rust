use super::event::Event;
use super::text::{Buffer, expand_variables};
use nara_core::chars::same_ignoring_case;
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND,
    ERROR_SUCCESS, FILETIME, WIN32_ERROR,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, REG_BINARY, REG_DWORD,
    REG_EXPAND_SZ, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegDeleteKeyValueW, RegDeleteTreeW, RegEnumKeyExW, RegEnumValueW,
    RegNotifyChangeKeyValue, RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW, RegSetKeyValueW,
};
use windows::core::{HSTRING, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hive {
    LocalMachine,
    CurrentUser,
}

impl Hive {
    /// The name that everybody writes at the start of a path.
    pub fn name(self) -> &'static str {
        match self {
            Self::LocalMachine => "HKEY_LOCAL_MACHINE",
            Self::CurrentUser => "HKEY_CURRENT_USER",
        }
    }

    /// The hive and the rest of a full path.
    pub fn split(path: &str) -> Option<(Self, &str)> {
        let (start, rest) = path.split_once('\\')?;
        let hives = [Self::LocalMachine, Self::CurrentUser];
        let hive = hives
            .into_iter()
            .find(|hive| same_ignoring_case(hive.name(), start))?;
        Some((hive, rest))
    }

    pub(crate) fn handle(self) -> HKEY {
        match self {
            Self::LocalMachine => HKEY_LOCAL_MACHINE,
            Self::CurrentUser => HKEY_CURRENT_USER,
        }
    }
}

/// What a value holds, as far as NaRa cares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// As it is stored, with any variables still in it.
    Text(String),
    Expandable(String),
    Number(u32),
    Other(Vec<u8>),
}

impl Value {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) | Self::Expandable(text) => Some(text),
            _ => None,
        }
    }
}

/// A key that is open for reading, in the view of 64-bit programs.
pub struct Key {
    handle: HKEY,
    path: String,
}

// SAFETY: Windows lets every thread use the handle of a key.
unsafe impl Send for Key {}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: opened by `open`, and closed only here.
        let _ = unsafe { RegCloseKey(self.handle) };
    }
}

impl Key {
    /// `None` when there is no such key or it may not be read.
    pub fn open(hive: Hive, path: &str) -> Option<Self> {
        Self::find(hive, path).ok().flatten()
    }

    /// Tells one that is not there from one that may not be read.
    pub fn find(hive: Hive, path: &str) -> Result<Option<Self>> {
        let result = Self::open_in(hive.handle(), path, format!(r"{}\{path}", hive.name()));
        match result {
            Ok(key) => Ok(Some(key)),
            Err(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn open_in(parent: HKEY, name: &str, path: String) -> std::result::Result<Self, WIN32_ERROR> {
        let mut handle = HKEY::default();
        let access = KEY_READ | KEY_WOW64_64KEY;
        // SAFETY: the parent is open, and the name lives as long as the call.
        let result =
            unsafe { RegOpenKeyExW(parent, &HSTRING::from(name), None, access, &mut handle) };
        match result {
            ERROR_SUCCESS => Ok(Self { handle, path }),
            error => Err(error),
        }
    }

    /// From the hive on: `HKEY_CURRENT_USER\Software\…`.
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn sub_key(&self, name: &str) -> Option<Self> {
        Self::open_in(self.handle, name, format!(r"{}\{name}", self.path)).ok()
    }

    pub fn sub_key_names(&self) -> Vec<String> {
        let mut name = Buffer::new(256);
        self.list(|index, handle| {
            let mut length = name.length();
            // SAFETY: the buffer is as long as `length` says, and the other places may be left out.
            let result = unsafe {
                let to = Some(name.pointer());
                RegEnumKeyExW(handle, index, to, &mut length, None, None, None, None)
            };
            (
                result,
                String::from_utf16_lossy(&name.space()[..length as usize]),
            )
        })
    }

    pub fn value_names(&self) -> Vec<String> {
        let mut name = Buffer::new(16 * 1024);
        self.list(|index, handle| {
            let mut length = name.length();
            // SAFETY: the buffer is as long as `length` says, and the other places may be left out.
            let result = unsafe {
                let to = Some(name.pointer());
                RegEnumValueW(handle, index, to, &mut length, None, None, None, None)
            };
            (
                result,
                String::from_utf16_lossy(&name.space()[..length as usize]),
            )
        })
    }

    fn list(&self, mut next: impl FnMut(u32, HKEY) -> (WIN32_ERROR, String)) -> Vec<String> {
        (0..)
            .map(|index| next(index, self.handle))
            .take_while(|(result, _)| *result == ERROR_SUCCESS)
            .map(|(_, name)| name)
            .collect()
    }

    /// `""` is the value without a name.
    pub fn value(&self, name: &str) -> Option<Value> {
        let (kind, data) = self.data(name).ok()?;
        Some(value_of(kind, data))
    }

    /// Whether there is such a value. An error when Windows does not say.
    pub fn has_value(&self, name: &str) -> Result<bool> {
        match self.data(name) {
            Ok(_) => Ok(true),
            Err(ERROR_FILE_NOT_FOUND) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// A text that can be written back exactly as it is, and whether it has variables. `None` for everything else.
    pub fn exact_text(&self, name: &str) -> Option<(String, bool)> {
        let (kind, data) = self.data(name).ok()?;
        let (Value::Text(text) | Value::Expandable(text)) = value_of(kind, data.clone()) else {
            return None;
        };
        let units = text.encode_utf16().chain([0]);
        let bytes: Vec<u8> = units.flat_map(u16::to_le_bytes).collect();
        // Some leave out the zero at the end.
        let is_same = bytes == data || bytes[..bytes.len() - 2] == data;
        is_same.then_some((text, kind == REG_EXPAND_SZ))
    }

    fn data(&self, name: &str) -> std::result::Result<(REG_VALUE_TYPE, Vec<u8>), WIN32_ERROR> {
        let name = HSTRING::from(name);
        let mut data = vec![0; 512];
        let mut kind = REG_VALUE_TYPE::default();
        loop {
            let mut length = u32::try_from(data.len()).map_err(|_| ERROR_MORE_DATA)?;
            let (to, size) = (Some(data.as_mut_ptr()), Some(&raw mut length));
            // SAFETY: `data` is as long as `length` says, and everything lives as long as the call.
            let result =
                unsafe { RegQueryValueExW(self.handle, &name, None, Some(&mut kind), to, size) };
            // Somebody may make it longer between two looks.
            if result == ERROR_MORE_DATA {
                data.resize((length as usize).max(data.len() * 2), 0);
                continue;
            }
            data.truncate(length as usize);
            return match result {
                ERROR_SUCCESS => Ok((kind, data)),
                error => Err(error),
            };
        }
    }

    /// A text with its variables filled in, but otherwise as it is. `None` for a blank one and for everything else.
    pub fn text(&self, name: &str) -> Option<String> {
        let text = match self.value(name)? {
            Value::Text(text) => text,
            Value::Expandable(text) => expand_variables(&text),
            _ => return None,
        };
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }

    pub fn number(&self, name: &str) -> Option<u32> {
        match self.value(name)? {
            Value::Number(number) => Some(number),
            _ => None,
        }
    }

    /// The event will happen at the next change below this key, once. The thread that asks has to go on living.
    pub(crate) fn tell_of_change(&self, event: &Event) -> bool {
        let what = REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET;
        // SAFETY: both handles are open during the call. Windows keeps an event of its own, and closing the key ends the request.
        let result =
            unsafe { RegNotifyChangeKeyValue(self.handle, true, what, Some(event.handle()), true) };
        result.is_ok()
    }

    /// When one of its values or keys changed for the last time, in steps of 100 nanoseconds.
    pub fn last_write(&self) -> u64 {
        let mut time = FILETIME::default();
        let to = Some(&raw mut time);
        // SAFETY: everything that is not wanted may be left out.
        let result = unsafe {
            RegQueryInfoKeyW(
                self.handle,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                to,
            )
        };
        if result.is_err() {
            return 0;
        }
        u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
    }
}

/// Writes a value, and makes the key when it is not there yet.
pub fn set_value(hive: Hive, path: &str, name: &str, value: &Value) -> Result<()> {
    check(path)?;
    let text = |text: &str| -> Vec<u8> {
        let units = text.encode_utf16().chain([0]);
        units.flat_map(u16::to_le_bytes).collect()
    };
    let (kind, data) = match value {
        Value::Text(value) => (REG_SZ, text(value)),
        Value::Expandable(value) => (REG_EXPAND_SZ, text(value)),
        Value::Number(number) => (REG_DWORD, number.to_le_bytes().to_vec()),
        Value::Other(bytes) => (REG_BINARY, bytes.clone()),
    };
    let length = u32::try_from(data.len()).map_err(|_| ERROR_INVALID_PARAMETER)?;
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    let from = Some(data.as_ptr().cast());
    // SAFETY: `data` is as long as `length` says, and everything lives as long as the call.
    unsafe { RegSetKeyValueW(hive.handle(), &path, &name, kind.0, from, length) }.ok()
}

/// It is fine when there is none.
pub fn delete_value(hive: Hive, path: &str, name: &str) -> Result<()> {
    check(path)?;
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    // SAFETY: both texts live as long as the call.
    fine_when_missing(unsafe { RegDeleteKeyValueW(hive.handle(), &path, &name) })
}

/// Deletes a key with everything in it. It is fine when there is none.
pub fn delete_key(hive: Hive, path: &str) -> Result<()> {
    check(path)?;
    // SAFETY: the text lives as long as the call, and is not empty, which would mean the whole hive.
    fine_when_missing(unsafe { RegDeleteTreeW(hive.handle(), &HSTRING::from(path)) })
}

fn fine_when_missing(result: WIN32_ERROR) -> Result<()> {
    match result {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
        result => result.ok(),
    }
}

/// NaRa never writes to the first level of a hive. A path with a gap in it was put together wrongly.
fn check(path: &str) -> Result<()> {
    let is_whole = path.contains('\\') && !path.split('\\').any(|name| name.trim().is_empty());
    is_whole
        .then_some(())
        .ok_or_else(|| ERROR_INVALID_PARAMETER.into())
}

fn value_of(kind: REG_VALUE_TYPE, data: Vec<u8>) -> Value {
    let text = || {
        let units = data
            .as_chunks()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair));
        let units: Vec<u16> = units.take_while(|&unit| unit != 0).collect();
        String::from_utf16_lossy(&units)
    };
    match (kind, data.first_chunk()) {
        (REG_SZ, _) => Value::Text(text()),
        (REG_EXPAND_SZ, _) => Value::Expandable(text()),
        (REG_DWORD, Some(&bytes)) => Value::Number(u32::from_le_bytes(bytes)),
        _ => Value::Other(data),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

    #[test]
    fn reads_what_every_pc_has() {
        let key = Key::open(Hive::LocalMachine, VERSION).unwrap();
        assert_eq!(key.path(), format!(r"HKEY_LOCAL_MACHINE\{VERSION}"));
        assert!(key.text("CurrentBuild").unwrap().parse::<u32>().is_ok());
        assert_eq!(key.number("CurrentMajorVersionNumber"), Some(10));
        assert_eq!(key.number("CurrentBuild"), None);
        assert!(key.sub_key_names().contains(&"Fonts".to_owned()));
        assert!(key.sub_key("Fonts").unwrap().value_names().len() > 50);
        assert!(key.last_write() > 0);
        assert_eq!(key.value("there is no such value"), None);
        assert!(Key::open(Hive::CurrentUser, r"Software\there is no such key").is_none());
    }

    #[test]
    fn writes_and_removes_only_what_it_is_told_to() {
        let path = format!(r"Software\NaRa-Rust-Tests\registry {}", std::process::id());
        let user = Hive::CurrentUser;
        let values = [
            ("text", Value::Text("سلام \"a\"".into())),
            ("path", Value::Expandable(r"%TEMP%\a".into())),
            ("", Value::Number(7)),
            ("bytes", Value::Other(vec![3, 0, 1])),
        ];
        for (name, value) in &values {
            set_value(user, &path, name, value).unwrap();
        }
        let key = Key::open(user, &path).unwrap();
        for (name, value) in &values {
            assert_eq!(key.value(name).as_ref(), Some(value));
            assert!(key.has_value(name).unwrap());
        }
        assert_eq!(key.exact_text("path"), Some((r"%TEMP%\a".into(), true)));
        assert_eq!(key.exact_text("bytes"), None);
        delete_value(user, &path, "text").unwrap();
        delete_value(user, &path, "text").unwrap();
        assert!(!key.has_value("text").unwrap());
        assert_eq!(key.value_names().len(), 3);
        drop(key);
        for wrong in [
            "",
            "Software",
            r"Software\",
            r"Software\\a",
            r"\a",
            r"a\ \b",
        ] {
            assert!(delete_key(user, wrong).is_err(), "{wrong}");
        }
        delete_key(user, &path).unwrap();
        delete_key(user, &path).unwrap();
        assert!(Key::find(user, &path).unwrap().is_none());
        // The last one of several test runs takes the parent along.
        let parent = Key::open(user, r"Software\NaRa-Rust-Tests").unwrap();
        if parent.sub_key_names().is_empty() {
            delete_key(user, r"Software\NaRa-Rust-Tests").unwrap();
        }
    }

    #[test]
    fn full_paths_are_taken_apart() {
        let split = Hive::split(r"hkey_current_user\Software\A");
        assert_eq!(split, Some((Hive::CurrentUser, r"Software\A")));
        assert_eq!(Hive::split(r"HKEY_CLASSES_ROOT\a"), None);
        assert_eq!(Hive::split("HKEY_LOCAL_MACHINE"), None);
    }

    #[test]
    fn long_values_are_read_whole() {
        // Much longer than the first guess at the space it needs.
        let user = Hive::CurrentUser;
        let path = format!(r"Software\NaRa-Rust-Tests long {}", std::process::id());
        let long = r"%SystemRoot%\folder;".repeat(500);
        for value in [Value::Expandable(long.clone()), Value::Text(long)] {
            set_value(user, &path, "Path", &value).unwrap();
            let read = Key::open(user, &path).unwrap().value("Path");
            assert!(read.as_ref() == Some(&value));
        }
        delete_key(user, &path).unwrap();
    }
}
