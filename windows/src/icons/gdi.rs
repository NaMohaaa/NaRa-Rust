use super::picture::Picture;
use nara_core::log;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, HBITMAP, ReleaseDC,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW,
};

/// A bitmap that is ours, and deleted with this.
pub struct Bitmap(pub HBITMAP);

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: nobody else has it.
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

/// A bitmap of the shell: its colours are multiplied by the alpha. Some extensions deliver plain ones or no alpha at all. Nothing says
/// so, but the pixels do.
pub fn from_shell(bitmap: &Bitmap) -> Option<Picture> {
    let mut picture = read(bitmap.0)?;
    let brightest = |&[b, g, r, _]: &[u8; 4]| b.max(g).max(r);
    let pixels = &mut picture.pixels;
    if pixels.iter().all(|pixel| pixel[3] == 0) {
        if pixels.iter().all(|pixel| brightest(pixel) == 0) {
            return None;
        }
        pixels.iter_mut().for_each(|pixel| pixel[3] = 255);
        return Some(picture);
    }
    // A multiplied colour can never exceed its alpha, but for one step of rounding.
    let is_plain = |pixel: &[u8; 4]| pixel[3] != 0 && brightest(pixel) > pixel[3].saturating_add(1);
    if !pixels.iter().any(is_plain) {
        picture.unmultiply();
    }
    Some(picture)
}

/// From an icon library of 16-bit Windows.
pub fn from_old_library(path: &str, index: i32) -> Option<Picture> {
    let mut name = [0; 260];
    let units: Vec<u16> = path.encode_utf16().collect();
    name.get_mut(..units.len())
        .filter(|_| units.len() < 260)?
        .copy_from_slice(&units);
    let mut icons = [HICON::default()];
    // SAFETY: the name ends with a zero, and there is room for one icon.
    let count = unsafe { PrivateExtractIconsW(&name, index, 256, 256, Some(&mut icons), None, 0) };
    let [icon] = icons;
    if matches!(count, 0 | u32::MAX) || icon.is_invalid() {
        return None;
    }
    let picture = from_icon(icon);
    // SAFETY: it was made for us, and is not used any more.
    let _ = unsafe { DestroyIcon(icon) };
    picture
}

/// Icons have a plain alpha, or, when they are older, a mask with one bit for each pixel.
fn from_icon(icon: HICON) -> Option<Picture> {
    let mut info = ICONINFO::default();
    // SAFETY: the icon is there, and there is room for what is said about it.
    unsafe { GetIconInfo(icon, &mut info) }.ok()?;
    let (mask, colours) = (Bitmap(info.hbmMask), Bitmap(info.hbmColor));
    let mask = (!mask.0.is_invalid()).then(|| read(mask.0)).flatten();
    let opacity = |mask: &[u8; 4]| if mask[0] == 0 { 255 } else { 0 };
    if colours.0.is_invalid() {
        // Black and white: the mask is twice as high, with the picture below.
        let mask = mask?;
        let height = mask.height / 2;
        let (above, below) = mask.pixels.split_at(mask.width * height);
        let pixels = above.iter().zip(below);
        return Some(Picture {
            width: mask.width,
            height,
            pixels: pixels
                .map(|(m, p)| [p[0], p[0], p[0], opacity(m)])
                .collect(),
        });
    }
    let mut picture = read(colours.0)?;
    if picture.pixels.iter().all(|pixel| pixel[3] == 0) {
        let mut mask = mask.iter().flat_map(|mask| &mask.pixels);
        for pixel in &mut picture.pixels {
            pixel[3] = mask.next().map_or(255, opacity);
        }
    }
    Some(picture)
}

/// Lets GDI copy the pixels. It knows whether the lowest row is the first.
fn read(bitmap: HBITMAP) -> Option<Picture> {
    let mut shape = BITMAP::default();
    let size = size_of::<BITMAP>() as i32;
    // SAFETY: there is as much room as the size says.
    let written = unsafe { GetObjectW(bitmap.into(), size, Some((&raw mut shape).cast())) };
    let (width, height) = (shape.bmWidth, shape.bmHeight.checked_abs()?);
    if written == 0 || !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
        return None;
    }
    let mut picture = Picture::empty(width as usize, height as usize);
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the picture has exactly the pixels that the header asks for, with 4 bytes each.
    let copied = unsafe {
        let screen = GetDC(None);
        let to = Some(picture.pixels.as_mut_ptr().cast());
        let rows = height as u32;
        let copied = GetDIBits(screen, bitmap, 0, rows, to, &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        copied
    };
    if copied != height {
        log::warn(format_args!("Cannot read the bitmap of an icon"));
        return None;
    }
    Some(picture)
}

#[cfg(test)]
pub use tests::bitmap;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use windows::Win32::Graphics::Gdi::CreateDIBSection;

    /// With exactly these bytes. The lowest row is the first, or the last.
    pub fn bitmap(picture: &Picture, is_bottom_up: bool) -> Bitmap {
        let height = picture.height as i32;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: picture.width as i32,
                biHeight: if is_bottom_up { height } else { -height },
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut place = std::ptr::null_mut();
        // SAFETY: the bitmap has room for as many pixels as the header says, which are those of the picture.
        unsafe {
            let bitmap =
                CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut place, None, 0).unwrap();
            let pixels: &mut [[u8; 4]] =
                std::slice::from_raw_parts_mut(place.cast(), picture.pixels.len());
            let rows = picture.pixels.chunks(picture.width).enumerate();
            for (y, row) in rows {
                let y = if is_bottom_up {
                    picture.height - 1 - y
                } else {
                    y
                };
                pixels[y * picture.width..][..picture.width].copy_from_slice(row);
            }
            Bitmap(bitmap)
        }
    }
}
