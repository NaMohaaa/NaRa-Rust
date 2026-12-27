use nara_core::own_name;
use std::ffi::c_void;
use std::ptr::null_mut;
use windows::Win32::Storage::FileSystem::{
    FILE_VER_GET_LOCALISED, GetFileVersionInfoExW, GetFileVersionInfoSizeExW, VerQueryValueW,
};
use windows::core::{HSTRING, PCWSTR};

/// What the maker of a program wrote into it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VersionTexts {
    pub company: Option<String>,
    pub description: Option<String>,
    pub file_version: Option<String>,
    pub product: Option<String>,
    pub product_version: Option<String>,
}

/// English, first in the usual character set and then in those of older tools.
const OTHER_LANGUAGES: [u32; 3] = [0x0409_04B0, 0x0409_04E4, 0x0409_0000];

/// In the language that the file names first, or else in English. Everything is missing when the file has no such texts.
pub fn version_texts(path: &str) -> VersionTexts {
    let path = HSTRING::from(path);
    let mut ignored = 0;
    // SAFETY: the path lives as long as the call.
    let size = unsafe { GetFileVersionInfoSizeExW(FILE_VER_GET_LOCALISED, &path, &mut ignored) };
    if size == 0 {
        return VersionTexts::default();
    }
    let mut block = Block(vec![0; size as usize]);
    let to = block.0.as_mut_ptr().cast();
    // SAFETY: the block is as long as `size` says.
    if unsafe { GetFileVersionInfoExW(FILE_VER_GET_LOCALISED, &path, None, size, to) }.is_err() {
        return VersionTexts::default();
    }
    let first = block.language().unwrap_or(OTHER_LANGUAGES[1]);
    let mut languages = [first].into_iter().chain(OTHER_LANGUAGES);
    let has_version = |&language: &u32| block.text(language, "FileVersion").is_some();
    let language = languages.find(has_version).unwrap_or(OTHER_LANGUAGES[2]);
    let text = |name| block.text(language, name);
    VersionTexts {
        company: text("CompanyName"),
        description: text("FileDescription"),
        file_version: text("FileVersion"),
        product: text("ProductName"),
        product_version: text("ProductVersion"),
    }
}

/// NaRa itself, in any version and wherever it lies.
pub fn is_own_program(path: &str) -> bool {
    own_name::is_program(path) && own_name::is_ours(path, version_texts(path).company.as_deref())
}

struct Block(Vec<u8>);

impl Block {
    /// Where something is in the block, and how long it says it is.
    fn find(&self, name: &str) -> Option<(*const c_void, usize)> {
        let (mut at, mut length) = (null_mut(), 0);
        // SAFETY: the block was filled by Windows, which finds its way in it. The answer points into the block.
        let found = unsafe {
            let block = self.0.as_ptr().cast();
            VerQueryValueW(block, &HSTRING::from(name), &mut at, &mut length)
        };
        (found.as_bool() && !at.is_null()).then_some((at, length as usize))
    }

    fn language(&self) -> Option<u32> {
        let (at, length) = self.find(r"\VarFileInfo\Translation")?;
        if length < 4 {
            return None;
        }
        // SAFETY: there are at least four bytes, and they may lie at any address.
        let [language, page] = unsafe { at.cast::<[u16; 2]>().read_unaligned() };
        Some(u32::from(language) << 16 | u32::from(page))
    }

    fn text(&self, language: u32, name: &str) -> Option<String> {
        let (at, length) = self.find(&format!(r"\StringFileInfo\{language:08X}\{name}"))?;
        if length == 0 {
            return None;
        }
        // SAFETY: Windows ends every text in the block with a zero.
        let text = unsafe { PCWSTR(at.cast()).to_hstring() }.to_string_lossy();
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_says_who_made_it() {
        let windows = std::env::var("SystemRoot").unwrap_or_default();
        let texts = version_texts(&format!(r"{windows}\explorer.exe"));
        assert_eq!(texts.company.as_deref(), Some("Microsoft Corporation"));
        assert!(texts.product_version.is_some_and(|v| v.starts_with("10.")));
    }

    #[test]
    fn other_files_say_nothing() {
        let windows = std::env::var("SystemRoot").unwrap_or_default();
        assert_eq!(
            version_texts(&format!(r"{windows}\win.ini")),
            VersionTexts::default()
        );
        assert_eq!(
            version_texts(r"C:\there is no such file.exe"),
            VersionTexts::default()
        );
    }
}
