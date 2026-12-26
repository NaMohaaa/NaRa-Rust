use super::event::Event;
use super::text::{Buffer, expand_variables};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS, FILETIME, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, REG_DWORD,
    REG_EXPAND_SZ, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegNotifyChangeKeyValue, RegOpenKeyExW,
    RegQueryInfoKeyW, RegQueryValueExW,
};
use windows::core::HSTRING;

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
        Self::open_in(hive.handle(), path, format!(r"{}\{path}", hive.name()))
    }

    fn open_in(parent: HKEY, name: &str, path: String) -> Option<Self> {
        let mut handle = HKEY::default();
        let access = KEY_READ | KEY_WOW64_64KEY;
        // SAFETY: the parent is open, and the name lives as long as the call.
        let result =
            unsafe { RegOpenKeyExW(parent, &HSTRING::from(name), None, access, &mut handle) };
        result.is_ok().then_some(Self { handle, path })
    }

    /// From the hive on: `HKEY_CURRENT_USER\Software\…`.
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn sub_key(&self, name: &str) -> Option<Self> {
        Self::open_in(self.handle, name, format!(r"{}\{name}", self.path))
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
        let name = HSTRING::from(name);
        let mut data = vec![0; 512];
        let mut kind = REG_VALUE_TYPE::default();
        loop {
            let mut length = u32::try_from(data.len()).ok()?;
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
            return result.is_ok().then(|| value_of(kind, data));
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
    fn long_values_are_read_whole() {
        // The search path of the PC is nearly always longer than the first guess; the user's environment has it at least as text.
        let key = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
        let path = Key::open(Hive::LocalMachine, key)
            .unwrap()
            .value("Path")
            .unwrap();
        assert!(matches!(path, Value::Expandable(_)));
    }
}
