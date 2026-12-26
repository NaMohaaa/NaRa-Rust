//! Reads the pictures inside .ico files and programs directly. Asked for "the icon at 256", Windows makes a picture of 32 pixels larger
//! without a word, and nobody knows how good it really is.

use super::picture::Picture;
use super::{decoder, gdi};
use nara_core::log;
use std::borrow::Cow;
use windows::Win32::Foundation::{ERROR_BAD_EXE_FORMAT, FreeLibrary, HMODULE};
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::LibraryLoader::{
    EnumResourceNamesW, FindResourceW, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE,
    LoadLibraryExW, LoadResource, LockResource, SizeofResource,
};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::WindowsAndMessaging::{RT_GROUP_ICON, RT_ICON};
use windows::core::{BOOL, HSTRING, PCWSTR, Result};

const BEST_SIDE: u32 = 256;

type Bytes<'a> = Cow<'a, [u8]>;

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*data.get(at..)?.first_chunk()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*data.get(at..)?.first_chunk()?))
}

fn is_png(data: &[u8]) -> bool {
    data.starts_with(b"\x89PNG")
}

/// Whether it says that it is an icon or a cursor. Plenty of ".ico" files are pictures with another name.
pub fn is_ico(data: &[u8]) -> bool {
    matches!(data, [0, 0, 1 | 2, 0, ..])
}

/// The best picture of an .ico file. `None` when there is none that can be read.
pub fn from_ico(file: &[u8]) -> Option<Picture> {
    let count = u16_at(file, 4).filter(|_| file.starts_with(&[0, 0]))?;
    let entries = file.get(6..)?.as_chunks::<16>().0.iter().take(count.into());
    let frames = entries.filter_map(|entry| {
        let (length, start) = (u32_at(entry, 8)? as usize, u32_at(entry, 12)? as usize);
        let data = file.get(start..start.checked_add(length)?)?;
        (length > 0).then(|| (score(entry, data), Cow::Borrowed(data)))
    });
    best(frames.collect())
}

/// An icon of an .exe, .dll and so on: by its place, or by its number when that is negative, as the shell does it.
pub fn from_program(path: &str, index: i32) -> Result<Option<Picture>> {
    let module = match Module::open(path) {
        Ok(module) => module,
        // Icon libraries of 16-bit Windows are nothing the loader knows, but GDI still reads them.
        Err(error) if error == ERROR_BAD_EXE_FORMAT.into() => {
            return Ok(gdi::from_old_library(path, index));
        }
        Err(error) => return Err(error),
    };
    Ok(module.icon(index))
}

/// Bigger is better up to 256, but a picture with 16 colours loses against a smaller one with all of them. What the list says about size
/// and depth is often wrong (0 means "256 or more"), so the picture itself is asked.
fn score(entry: &[u8], data: &[u8]) -> f64 {
    let own = if is_png(data) && data.len() > 24 {
        let side = |at: usize| {
            data[at..]
                .first_chunk()
                .map_or(0, |b| u32::from_be_bytes(*b))
        };
        Some((side(16), side(20), 32))
    } else {
        let height = u32_at(data, 8).map(|h| h.cast_signed().unsigned_abs() / 2);
        let size = u32_at(data, 4).zip(height).filter(|_| data.len() >= 40);
        size.zip(u16_at(data, 14))
            .map(|((width, height), bits)| (width, height, bits))
    };
    let (width, height, bits) = own.unwrap_or((entry[0].into(), entry[1].into(), 0));
    let side = width.max(height);
    let size = if side <= BEST_SIDE {
        side
    } else {
        BEST_SIDE - ((side - BEST_SIDE) / 8).min(BEST_SIDE / 2)
    };
    let quality = match bits {
        32.. => 1.0,
        16.. => 0.9,
        8.. => 0.6,
        _ => 0.4,
    };
    f64::from(size) * quality
}

/// One damaged picture must not cost the whole icon, so the next best one is tried.
fn best(mut frames: Vec<(f64, Bytes<'_>)>) -> Option<Picture> {
    frames.sort_by(|a, b| b.0.total_cmp(&a.0));
    frames.iter().find_map(|(_, data)| {
        let picture = if is_png(data) {
            let picture = decoder::decode(data);
            picture
                .inspect_err(|e| log::warn(format_args!("Skipped a damaged icon: {e}")))
                .ok()
        } else {
            decode_bitmap(data)
        };
        picture.filter(|picture| picture.area(1).is_some())
    })
}

/// The bitmap of an icon: header, palette, colours, then a mask with one bit for each pixel. The lowest row is the first.
pub fn decode_bitmap(data: &[u8]) -> Option<Picture> {
    let header = u32_at(data, 0).filter(|_| data.len() >= 40)? as usize;
    let width = u32_at(data, 4)? as usize;
    let stored_height = u32_at(data, 8)?.cast_signed();
    let height = stored_height.unsigned_abs() as usize / 2;
    let bits = usize::from(u16_at(data, 14)?);
    let compression = u32_at(data, 16)?;
    let used = u32_at(data, 32)? as usize;
    let is_known = matches!(bits, 1 | 4 | 8 | 16 | 24 | 32) && matches!(compression, 0 | 3);
    if !is_known || !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
        return None;
    }

    let palette_size = match (bits, used) {
        (..=8, 1..=256) => used,
        (..=8, _) => 1 << bits,
        _ => 0,
    };
    let palette = data
        .get(header..)?
        .get(..palette_size * 4)?
        .as_chunks::<4>()
        .0;
    // Masks for the colours can stand between header and colours. They are always the same.
    let masks = if compression == 3 && header == 40 {
        12
    } else {
        0
    };
    let colours = data.get(header + palette_size * 4 + masks..)?;
    let stride = (width * bits).div_ceil(32) * 4;
    let mask_stride = width.div_ceil(32) * 4;
    let (colours, mask) = colours.split_at_checked(stride * height)?;
    // Icons with 32 bits can do without the mask.
    let mask = mask.get(..mask_stride * height);
    let row_of = |y: usize| if stored_height > 0 { height - 1 - y } else { y };

    let mut picture = Picture::empty(width, height);
    for (y, pixels) in picture.pixels.chunks_mut(width).enumerate() {
        let row = &colours[row_of(y) * stride..][..stride];
        for (x, pixel) in pixels.iter_mut().enumerate() {
            match bits {
                ..=8 => {
                    let shift = 8 - bits - x * bits % 8;
                    let index = usize::from(row[x * bits / 8]) >> shift & ((1 << bits) - 1);
                    if let Some([b, g, r, _]) = palette.get(index) {
                        *pixel = [*b, *g, *r, 0];
                    }
                }
                16 => {
                    let value = u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]);
                    let part = |shift: u16| ((value >> shift & 31) * 255 / 31) as u8;
                    *pixel = [part(0), part(5), part(10), 0];
                }
                24 => *pixel = [row[x * 3], row[x * 3 + 1], row[x * 3 + 2], 0],
                _ => pixel.copy_from_slice(&row[x * 4..][..4]),
            }
        }
    }
    if picture.pixels.iter().all(|pixel| pixel[3] == 0) {
        for (y, pixels) in picture.pixels.chunks_mut(width).enumerate() {
            for (x, pixel) in pixels.iter_mut().enumerate() {
                let byte = mask.map_or(0, |mask| mask[row_of(y) * mask_stride + x / 8]);
                pixel[3] = if byte >> (7 - x % 8) & 1 == 0 { 255 } else { 0 };
            }
        }
    }
    Some(picture)
}

// ---- Programs -----------------------------------------------------------------------------------

/// How a program calls one of its icons.
enum Name {
    Number(u16),
    Text(HSTRING),
}

impl Name {
    fn as_pcwstr(&self) -> PCWSTR {
        match self {
            // Small numbers take the place of the address of a text.
            Self::Number(number) => PCWSTR(usize::from(*number) as *const u16),
            Self::Text(text) => PCWSTR(text.as_ptr()),
        }
    }
}

struct Module(HMODULE);

impl Drop for Module {
    fn drop(&mut self) {
        // SAFETY: loaded by `open`, and nothing that was read from it is a reference.
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

impl Module {
    /// Only as data: none of its code runs. This also finds the separate files into which Windows puts the icons of its own programs.
    fn open(path: &str) -> Result<Self> {
        let how = LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE;
        // SAFETY: the path lives as long as the call.
        unsafe { LoadLibraryExW(&HSTRING::from(path), None, how) }.map(Self)
    }

    fn icon(&self, index: i32) -> Option<Picture> {
        let name = if index < 0 {
            // There is no icon with the number 0.
            Name::Number(u16::try_from(index.unsigned_abs()).ok()?)
        } else {
            self.name_at(index)?
        };
        let group = self.read(&name, RT_GROUP_ICON)?;
        let count = u16_at(&group, 4)?;
        let entries = group
            .get(6..)?
            .as_chunks::<14>()
            .0
            .iter()
            .take(count.into());
        let frames = entries.filter_map(|entry| {
            let data = self.read(&Name::Number(u16_at(entry, 12)?), RT_ICON)?;
            Some((score(entry, &data), Cow::Owned(data)))
        });
        best(frames.collect())
    }

    fn name_at(&self, index: i32) -> Option<Name> {
        struct Search {
            remaining: i32,
            found: Option<Name>,
        }
        unsafe extern "system" fn visit(
            _: HMODULE,
            _: PCWSTR,
            name: PCWSTR,
            search: isize,
        ) -> BOOL {
            // SAFETY: the address of the search below, which nobody else uses in the meantime.
            let search = unsafe { &mut *(search as *mut Search) };
            if search.remaining > 0 {
                search.remaining -= 1;
                return true.into();
            }
            search.found = Some(match u16::try_from(name.0 as usize) {
                Ok(number) => Name::Number(number),
                // SAFETY: anything larger is the address of a text, which lives until this function returns.
                Err(_) => Name::Text(HSTRING::from_wide(unsafe { name.as_wide() })),
            });
            false.into()
        }
        let mut search = Search {
            remaining: index,
            found: None,
        };
        let place = &raw mut search as isize;
        // It ends with an error when the search ends early, which says nothing.
        // SAFETY: the module is loaded, and the search lives as long as the call.
        let _ = unsafe { EnumResourceNamesW(Some(self.0), RT_GROUP_ICON, Some(visit), place) };
        search.found
    }

    fn read(&self, name: &Name, kind: PCWSTR) -> Option<Vec<u8>> {
        // SAFETY: the module is loaded, and the name lives as long as the call.
        let place = unsafe { FindResourceW(Some(self.0), name.as_pcwstr(), kind) };
        if place.is_invalid() {
            return None;
        }
        // SAFETY: the place is one of this module.
        let (size, data) = unsafe {
            let data = LoadResource(Some(self.0), place).ok()?;
            (SizeofResource(Some(self.0), place), LockResource(data))
        };
        if data.is_null() || size == 0 {
            return None;
        }
        // The file is only mapped. If it is on a stick that is pulled out right now, reading it would end NaRa. This call only fails.
        let mut bytes = vec![0; size as usize];
        // SAFETY: there is room for as many bytes as it is told, and Windows itself checks where they come from.
        unsafe {
            let this = GetCurrentProcess();
            ReadProcessMemory(this, data, bytes.as_mut_ptr().cast(), bytes.len(), None)
        }
        .ok()?;
        Some(bytes)
    }
}
