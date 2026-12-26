use super::listing::is_cloud_only;
use crate::system::version_texts;
use nara_core::chars;
use nara_core::discovery::{ExeFacts, clean_publisher};
use nara_core::log;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::windows::fs::MetadataExt;
use std::sync::{LazyLock, Mutex, PoisonError};

struct Known {
    size: u64,
    written: u64,
    facts: Option<ExeFacts>,
}

/// Several sources look at the same programs, and every scan again at those of the last one.
static KNOWN: LazyLock<Mutex<HashMap<String, Known>>> = LazyLock::new(Mutex::default);
/// More than any PC has. A folder full of new programs every day must not fill the memory.
const MOST_KNOWN: usize = 4000;

/// What a program says about itself. `None` when the file is missing, no program, or only in the cloud.
pub fn inspect(path: &str) -> Option<ExeFacts> {
    let details = fs::metadata(path).ok()?;
    if !details.is_file() || is_cloud_only(&details) {
        return None;
    }
    let (size, written) = (details.len(), details.last_write_time());
    let key = chars::lower(path);
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = known().get(&key)
        && (known.size, known.written) == (size, written)
    {
        return known.facts.clone();
    }
    // Whoever has it open right now, such as a virus scanner, lets go of it again. So that is no answer to remember.
    let facts = read(path, size)
        .inspect_err(|e| log::warn(format_args!("Cannot read {path}: {e}")))
        .ok()?;
    let mut known = known();
    if known.len() >= MOST_KNOWN {
        known.clear();
    }
    let entry = Known {
        size,
        written,
        facts: facts.clone(),
    };
    known.insert(key, entry);
    facts
}

/// `None` when it is no program.
fn read(path: &str, size: u64) -> io::Result<Option<ExeFacts>> {
    let mut file = File::open(path)?;
    // Tells a file that cannot be read from one that is none.
    file.read_exact(&mut [0; 1]).or_else(|e| match e.kind() {
        io::ErrorKind::UnexpectedEof => Ok(()),
        _ => Err(e),
    })?;
    let Some(header) = read_header(&mut file) else {
        return Ok(None);
    };
    let texts = version_texts(path);
    Ok(Some(ExeFacts {
        path: path.to_owned(),
        size,
        is_gui: header.is_gui,
        has_icon: header.has_icon,
        product_name: texts.product,
        file_description: texts.description,
        company_name: clean_publisher(texts.company.as_deref()),
        version: texts.product_version.or(texts.file_version),
    }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Header {
    is_gui: bool,
    has_icon: bool,
}

const MOST_SECTIONS: usize = 40;
/// Signature, file header, optional header and the list of sections.
const LONGEST_HEADER: u64 = 4 + 20 + 240 + 40 * MOST_SECTIONS as u64;
const ICON_GROUP: u32 = 14;

fn word(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn long(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn part(file: &mut (impl Read + Seek), at: u64, longest: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(at)).ok()?;
    file.take(longest).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// `None` when it is no program for Windows.
fn read_header(file: &mut (impl Read + Seek)) -> Option<Header> {
    let dos = part(file, 0, 64)?;
    if dos.len() < 64 || !dos.starts_with(b"MZ") {
        return None;
    }
    let start = u64::try_from(long(&dos, 60)?.cast_signed()).ok()?;
    let header = part(file, start, LONGEST_HEADER)?;
    if header.len() < 4 + 20 + 96 || !header.starts_with(b"PE") {
        return None;
    }
    let sections = usize::from(word(&header, 4 + 2)?);
    let optional_size = usize::from(word(&header, 4 + 16)?);
    let optional = &header[24..];
    let is_gui = word(optional, 68)? == 2;
    let has_icon = resources(optional, optional_size, sections)
        .is_some_and(|at| has_icon_group(file, at).unwrap_or(false));
    Some(Header { is_gui, has_icon })
}

/// Where the resources are in the file.
fn resources(optional: &[u8], optional_size: usize, sections: usize) -> Option<u64> {
    let is_64_bit = word(optional, 0)? == 0x20B;
    let entry = if is_64_bit { 112 } else { 96 } + 2 * 8;
    if optional_size < entry + 8 {
        return None;
    }
    let address = long(optional, entry).filter(|&address| address != 0)?;
    (0..sections).find_map(|section| {
        let section = optional.get(optional_size + section * 40..)?.get(..40)?;
        let (size, start) = (long(section, 8)?, long(section, 12)?);
        let length = size.max(long(section, 16)?);
        let offset = address.checked_sub(start).filter(|&o| o < length)?;
        Some(u64::from(long(section, 20)?) + u64::from(offset))
    })
}

fn has_icon_group(file: &mut (impl Read + Seek), at: u64) -> Option<bool> {
    let folder = part(file, at, 16 + 64 * 8)?;
    let count = usize::from(word(&folder, 12)?) + usize::from(word(&folder, 14)?);
    let mut entries = folder.get(16..)?.as_chunks::<8>().0.iter().take(count);
    Some(entries.any(|entry| long(entry, 0) == Some(ICON_GROUP)))
}

#[cfg(test)]
pub(super) use tests::smallest_program;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::io::Cursor;

    fn put(file: &mut [u8], at: usize, bytes: &[u8]) {
        file[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// The smallest file that has everything `read_header` looks at.
    fn program(is_64_bit: bool, subsystem: u16, resource: u32) -> Vec<u8> {
        let mut file = vec![0; 1024];
        put(&mut file, 0, b"MZ");
        put(&mut file, 60, &128u32.to_le_bytes());
        put(&mut file, 128, b"PE");
        put(&mut file, 134, &1u16.to_le_bytes());
        let size: u16 = if is_64_bit { 240 } else { 224 };
        put(&mut file, 148, &size.to_le_bytes());
        let magic: u16 = if is_64_bit { 0x20B } else { 0x10B };
        put(&mut file, 152, &magic.to_le_bytes());
        put(&mut file, 152 + 68, &subsystem.to_le_bytes());
        let table = 152 + if is_64_bit { 112 } else { 96 } + 16;
        put(&mut file, table, &0x2010u32.to_le_bytes());
        let section = 152 + usize::from(size);
        put(&mut file, section + 8, &0x100u32.to_le_bytes());
        put(&mut file, section + 12, &0x2000u32.to_le_bytes());
        put(&mut file, section + 20, &0x200u32.to_le_bytes());
        put(&mut file, 0x210 + 14, &1u16.to_le_bytes());
        put(&mut file, 0x210 + 16, &resource.to_le_bytes());
        file
    }

    /// With a window and an icon.
    pub fn smallest_program() -> Vec<u8> {
        program(true, 2, 14)
    }

    fn header(file: Vec<u8>) -> Option<Header> {
        read_header(&mut Cursor::new(file))
    }

    #[test]
    fn reads_subsystem_and_icon_from_the_header() {
        for is_64_bit in [true, false] {
            for (subsystem, resource) in [(2, 14), (3, 14), (2, 3)] {
                let expected = Header {
                    is_gui: subsystem == 2,
                    has_icon: resource == 14,
                };
                assert_eq!(
                    header(program(is_64_bit, subsystem, resource)),
                    Some(expected)
                );
            }
        }
    }

    #[test]
    fn files_that_are_no_programs_are_nothing() {
        assert_eq!(header(Vec::new()), None);
        assert_eq!(header(b"MZ".to_vec()), None);
        assert_eq!(header(vec![0; 2000]), None);
        let mut far = program(true, 2, 14);
        put(&mut far, 60, &(-1i32).to_le_bytes());
        assert_eq!(header(far), None);
    }

    /// Whatever somebody writes into a file, reading it must end.
    #[test]
    fn damaged_programs_do_no_harm() {
        let whole = program(true, 2, 14);
        for length in 0..whole.len() {
            header(whole[..length].to_vec());
        }
        for at in 128..600 {
            for value in [0, 0x7F, 0xFF] {
                let mut damaged = whole.clone();
                damaged[at] = value;
                header(damaged);
            }
        }
    }

    #[test]
    fn knows_windowed_from_console_programs() {
        let windows = std::env::var("SystemRoot").unwrap();
        let gui = inspect(&format!(r"{windows}\explorer.exe")).unwrap();
        assert!(gui.is_gui && gui.has_icon);
        assert!(
            !inspect(&format!(r"{windows}\System32\where.exe"))
                .unwrap()
                .is_gui
        );
        assert_eq!(inspect(&windows), None);
    }
}
