use super::listing::{is_file, join};
use crate::system::{Buffer, load_indirect, parent};
use nara_core::chars;
use std::collections::HashMap;
use windows::Win32::System::WindowsProgramming::GetPrivateProfileSectionW;
use windows::core::HSTRING;

/// Names that Windows keeps in the desktop.ini of a folder: `dfrgui.lnk` is shown as "Defragment and Optimize Drives", in the
/// language of the user.
#[derive(Default)]
pub struct LocalizedNames(HashMap<String, HashMap<String, String>>);

impl LocalizedNames {
    pub fn name_of(&mut self, file: &str) -> Option<String> {
        let folder = parent(file)?;
        let name = chars::upper(nara_core::discovery::file_name(file));
        let names = self
            .0
            .entry(chars::upper(&folder))
            .or_insert_with(|| read(&join(&folder, "desktop.ini")));
        load_indirect(names.get(&name)?)
    }
}

fn read(ini: &str) -> HashMap<String, String> {
    if !is_file(ini) {
        return HashMap::new();
    }
    let mut buffer = Buffer::new(32 * 1024);
    let (section, ini) = (HSTRING::from("LocalizedFileNames"), HSTRING::from(ini));
    // SAFETY: the texts live as long as the call, and the buffer knows its length.
    let length = unsafe { GetPrivateProfileSectionW(&section, Some(buffer.space()), &ini) };
    let lines = String::from_utf16_lossy(&buffer.space()[..length as usize]);
    let lines = lines.split('\0').filter_map(|line| line.split_once('='));
    lines
        .filter(|(name, _)| !name.is_empty())
        .map(|(name, source)| (chars::upper(name), source.to_owned()))
        .collect()
}
