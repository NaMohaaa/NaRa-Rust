use super::folders::expand_guid_prefix;
use nara_core::discovery::is_on_server;
use std::path::Path;
use windows::Win32::Globalization::{
    CP_ACP, GetUserDefaultLocaleName, GetUserPreferredUILanguages, MUI_LANGUAGE_NAME,
    MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::core::{HSTRING, PWSTR};

/// Room for a text that Windows writes.
pub(crate) struct Buffer(Vec<u16>);

impl From<Vec<u16>> for Buffer {
    fn from(units: Vec<u16>) -> Self {
        Self(units)
    }
}

impl Buffer {
    pub fn new(length: usize) -> Self {
        Self(vec![0; length])
    }

    pub fn space(&mut self) -> &mut [u16] {
        &mut self.0
    }

    pub fn pointer(&mut self) -> PWSTR {
        PWSTR(self.0.as_mut_ptr())
    }

    pub fn length(&self) -> u32 {
        u32::try_from(self.0.len()).unwrap_or(u32::MAX)
    }

    /// What is there up to the first zero, without spaces around it. `None` when that is nothing.
    pub fn text(&self) -> Option<String> {
        let text = self.untrimmed();
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }

    pub fn untrimmed(&self) -> String {
        let end = self.0.iter().position(|&unit| unit == 0);
        String::from_utf16_lossy(&self.0[..end.unwrap_or(self.0.len())])
    }

    /// The same after a call that says whether it worked.
    pub fn after<T>(&self, result: windows::core::Result<T>) -> Option<String> {
        result.ok().and_then(|_| self.text())
    }
}

/// Copies a text that Windows made for us, and frees it.
pub(crate) fn take(text: PWSTR) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: not null, ends with a zero, and nobody else owns it.
    let copy = unsafe { text.to_string() };
    // SAFETY: the functions that return such a text say that it is freed like this. It is not used any more.
    unsafe { CoTaskMemFree(Some(text.0.cast())) };
    copy.ok().filter(|text| !text.trim().is_empty())
}

/// Those that do not exist stay as they are.
pub(crate) fn expand_variables(text: &str) -> String {
    if !text.contains('%') {
        return text.to_owned();
    }
    let source = HSTRING::from(text);
    // SAFETY: both texts live as long as the call; without room it only says how much is needed.
    let length = unsafe { ExpandEnvironmentStringsW(&source, None) };
    let mut buffer = Buffer::new(length as usize);
    // SAFETY: as above, and the buffer knows its length.
    let written = unsafe { ExpandEnvironmentStringsW(&source, Some(buffer.space())) };
    if written == 0 || written > length {
        return text.to_owned();
    }
    buffer.untrimmed()
}

/// Without quotes and spaces around it, and with the variables filled in. `None` when nothing is left.
pub fn expand(text: &str) -> Option<String> {
    let text = expand_variables(text.trim().trim_matches('"'));
    (!text.trim().is_empty()).then_some(text)
}

/// The text when it is a path on a drive or a server, after filling in variables and a known folder at its start.
pub fn as_path(text: &str) -> Option<String> {
    let mut text = expand(text)?;
    if text.starts_with('{') {
        text = expand_guid_prefix(&text).unwrap_or(text);
    }
    let is_on_drive =
        matches!(text.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic());
    let is_on_share = text.starts_with(r"\\") && !text.starts_with(r"\\?\");
    (is_on_drive || is_on_share).then(|| text.replace('/', "\\"))
}

/// The folder of a file. `C:\` for a file on the drive itself, `None` for a drive or a bare name.
pub fn parent(path: &str) -> Option<String> {
    let folder = Path::new(path).parent()?.to_str()?;
    (!folder.is_empty()).then(|| folder.replace('/', "\\"))
}

/// Looks up `@file,-123` and `@{package?ms-resource://…}`. `None` when it is gone or on a server, which is not asked.
pub fn load_indirect(source: &str) -> Option<String> {
    let place = source.trim_start_matches(['@', ' ', '"']);
    if is_on_server(&expand_variables(place)) {
        return None;
    }
    let mut buffer = Buffer::new(512);
    // SAFETY: the buffer knows its length, and the reserved pointer has to be null.
    let result = unsafe { SHLoadIndirectString(&HSTRING::from(source), buffer.space(), None) };
    buffer.after(result)
}

/// The language in which Windows shows its own names.
pub fn own_language() -> String {
    let (mut count, mut length) = (0, 128);
    let mut names = Buffer::new(length as usize);
    // SAFETY: the buffer is as long as `length` says.
    let result = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(names.pointer()),
            &mut length,
        )
    };
    names.after(result).unwrap_or_else(|| {
        let mut name = Buffer::new(85);
        // SAFETY: the buffer knows its length.
        unsafe { GetUserDefaultLocaleName(name.space()) };
        name.text().unwrap_or_default()
    })
}

/// The text of a file: UTF-16 or UTF-8 with a mark at its start, UTF-8 without one, or else the code page of this PC. Windows writes
/// shortcuts to addresses in the last form, and `C:\Users\Jürgen` read the wrong way leads nowhere.
pub fn decode(bytes: &[u8]) -> String {
    let units = |order: fn([u8; 2]) -> u16| {
        let pairs = bytes[2..].as_chunks().0.iter().map(|pair| order(*pair));
        String::from_utf16_lossy(&pairs.collect::<Vec<_>>())
    };
    match bytes {
        [0xFF, 0xFE, ..] => return units(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => return units(u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => return String::from_utf8_lossy(rest).into_owned(),
        [] => return String::new(),
        _ => {}
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    let plain = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    // SAFETY: both know their length; without room it only says how much is needed.
    let length = unsafe { MultiByteToWideChar(CP_ACP, plain, bytes, None) };
    let mut wide = vec![0; usize::try_from(length).unwrap_or(0)];
    // SAFETY: as above.
    unsafe { MultiByteToWideChar(CP_ACP, plain, bytes, Some(&mut wide)) };
    String::from_utf16_lossy(&wide)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn paths_are_told_from_other_texts() {
        let windows = std::env::var("SystemRoot").unwrap();
        for (text, path) in [
            (r#" "C:\a b\c.exe" "#, Some(r"C:\a b\c.exe".to_owned())),
            ("C:/a/b.exe", Some(r"C:\a\b.exe".into())),
            (r"\\server\share\x", Some(r"\\server\share\x".into())),
            (r"%SystemRoot%\x.exe", Some(format!(r"{windows}\x.exe"))),
            (r"%no such variable%\x.exe", None),
            (r"\\?\C:\x", None),
            ("C:", None),
            ("steam://run/1", None),
            ("  ", None),
            ("", None),
        ] {
            assert_eq!(as_path(text), path, "{text}");
        }
    }

    #[test]
    fn filling_in_variables_changes_nothing_else() {
        let windows = std::env::var("SystemRoot").unwrap();
        let text = r#""%SystemRoot%\a b.exe" /x "%1" "#;
        let filled = format!(r#""{windows}\a b.exe" /x "%1" "#);
        assert_eq!(expand_variables(text), filled);
    }

    #[test]
    fn folders_of_files() {
        assert_eq!(parent(r"C:\a\b.exe").unwrap(), r"C:\a");
        assert_eq!(parent(r"C:\b.exe").unwrap(), r"C:\");
        assert_eq!(parent(r"C:\"), None);
        assert_eq!(parent("b.exe"), None);
    }

    #[test]
    fn files_are_read_in_every_form_that_windows_writes() {
        assert_eq!(decode(b"\xFF\xFEa\0\xFC\0"), "aü");
        assert_eq!(decode(b"\xFE\xFF\0a\0\xFC"), "aü");
        assert_eq!(decode(b"\xEF\xBB\xBFa\xC3\xBC"), "aü");
        assert_eq!(decode(b"a\xC3\xBC"), "aü");
        assert_eq!(decode(b""), "");
        assert_eq!(decode(b"\xFF\xFE"), "");
        assert_eq!(decode(b"a\xFC").chars().count(), 2);
    }

    #[test]
    fn servers_are_not_asked_for_a_name() {
        assert_eq!(load_indirect(r"@\\server\share\x.dll,-1"), None);
        assert_eq!(load_indirect("@\"//server/share/x.dll,-1"), None);
        assert!(load_indirect(r"@%SystemRoot%\system32\shell32.dll,-21770").is_some());
    }
}
