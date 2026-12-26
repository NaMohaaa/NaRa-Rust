//! Finds the best picture for a request. Runs on the threads of the icons, which the shell is prepared for.

use super::compare::{Signature, remove_frame};
use super::composer::{VISIBLE, compose};
use super::picture::Picture;
use super::request::{APPS_FOLDER, IconRequest, IconSource, Kind};
use super::{decoder, frames, gdi};
use crate::discovery::{UrlFile, is_cloud_only};
use crate::system::{as_path, read_link};
use nara_core::chars::rest_ignoring_case;
use nara_core::discovery::{extension, is_on_server};
use nara_core::log;
use std::fs;
use windows::Win32::Foundation::SIZE;
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY,
};
use windows::core::{HSTRING, Result};

/// What is this large needs no better one: the finished icon is not much larger.
const GOOD_SIDE: usize = 96;
const TOO_LARGE: u64 = 64 * 1024 * 1024;

/// What came of looking for an icon.
pub enum Outcome {
    Icon(Picture),
    /// The app only has the icon that every program or document has.
    Nothing,
    /// Something could not be read now, so "no icon" must not be remembered for long.
    Unclear,
}

pub fn extract(request: &IconRequest, canvas: usize) -> Outcome {
    let mut is_complete = true;
    let mut best: Option<(Picture, Signature, usize)> = None;
    for source in &request.sources {
        let is_file = !request.is_custom && source.kind != Kind::AppItem;
        if is_file && is_only_in_cloud(&source.location) {
            is_complete = false;
            continue;
        }
        let picture = match load(source) {
            Ok(Some(picture)) => picture,
            Ok(None) => continue,
            Err(error) => {
                // Extensions of the shell and damaged files can say anything. The next place may still work.
                let place = &source.location;
                log::warn(format_args!(
                    "No icon from {place},{}: {error}",
                    source.index
                ));
                is_complete = false;
                continue;
            }
        };
        let Some(area) = picture.area(VISIBLE) else {
            continue;
        };
        let Some(signature) = Signature::of(&picture).filter(|s| !s.is_generic()) else {
            continue;
        };
        // A later one replaces an earlier one only when it is the same picture, but sharper: the program behind a shortcut may well
        // have another icon than the shortcut.
        let is_better = best
            .as_ref()
            .is_none_or(|(_, known, side)| area.side() > side * 5 / 4 && signature.is_like(known));
        if is_better {
            best = Some((picture, signature, area.side()));
        }
        if best.as_ref().is_some_and(|(_, _, side)| *side >= GOOD_SIDE) {
            break;
        }
    }
    match best.and_then(|(picture, ..)| compose(&picture, canvas)) {
        Some(icon) => Outcome::Icon(icon),
        None if is_complete => Outcome::Nothing,
        None => Outcome::Unclear,
    }
}

/// Reading it would make OneDrive download it.
fn is_only_in_cloud(path: &str) -> bool {
    !is_on_server(path) && fs::metadata(path).is_ok_and(|details| is_cloud_only(&details))
}

fn is_file(path: &str) -> bool {
    fs::metadata(path).is_ok_and(|details| details.is_file())
}

fn load(source: &IconSource) -> Result<Option<Picture>> {
    let location = source.location.as_str();
    match source.kind {
        Kind::AppItem => from_shell(&format!("{APPS_FOLDER}{location}")),
        Kind::Shortcut => from_shortcut(location),
        Kind::Artwork => from_artwork(location, source.index),
        Kind::ShellFile if is_file(location) => from_shell(location),
        Kind::ShellFile => Ok(None),
    }
}

fn from_shortcut(path: &str) -> Result<Option<Picture>> {
    if !is_file(path) || names_server(path) {
        return Ok(None);
    }
    let own = match extension(path).as_str() {
        ".url" => UrlFile::read(path).and_then(|url| try_artwork(&url.icon_path?, url.icon_index)),
        ".lnk" => read_link(path).and_then(|link| match (link.icon_path, link.target) {
            (Some(icon), _) => try_artwork(&icon, link.icon_index),
            (None, Some(program)) if extension(&program) == ".exe" => try_artwork(&program, 0),
            _ => None,
        }),
        _ => None,
    };
    own.map_or_else(|| from_shell(path), |own| Ok(Some(own)))
}

/// Whether finding the icon of a shortcut would mean signing in to a server that whoever made it has chosen. The shell must not be
/// asked either: it goes the same ways.
pub fn names_server(shortcut: &str) -> bool {
    let is_far = |path: &Option<String>| path.as_deref().is_some_and(is_on_server);
    match extension(shortcut).as_str() {
        ".url" => UrlFile::read(shortcut)
            .is_some_and(|file| is_far(&file.icon_path) || is_address_on_server(&file.url)),
        ".lnk" => read_link(shortcut).is_some_and(|link| {
            is_far(&link.icon_path)
                || is_far(&link.target)
                || is_far(&link.shell_target)
                || link.uri.as_deref().is_some_and(is_address_on_server)
        }),
        _ => false,
    }
}

/// `file://server/share` and `file:////server/share`, but neither `file:///C:/a.exe` nor `file://C:/a.exe`.
fn is_address_on_server(address: &str) -> bool {
    let address = address.trim().replace('\\', "/");
    if is_on_server(&address) {
        return true;
    }
    let Some(place) = rest_ignoring_case(&address, "file:") else {
        return false;
    };
    let slashes = place.len() - place.trim_start_matches('/').len();
    let is_drive = matches!(place.as_bytes().get(slashes..), Some([letter, b':' | b'|', ..]) if letter.is_ascii_alphabetic());
    slashes == 2 && !is_drive || slashes > 3
}

/// For what a shortcut names. That it cannot be read says nothing about the shortcut.
fn try_artwork(path: &str, index: i32) -> Option<Picture> {
    let path = as_path(path).filter(|path| !is_on_server(path) && !is_only_in_cloud(path))?;
    from_artwork(&path, index)
        .inspect_err(|e| log::warn(format_args!("Cannot read the icon in {path}: {e}")))
        .ok()
        .flatten()
}

fn from_artwork(path: &str, index: i32) -> Result<Option<Picture>> {
    let Some(details) = fs::metadata(path).ok().filter(fs::Metadata::is_file) else {
        return Ok(None);
    };
    let is_picture = matches!(
        extension(path).as_str(),
        ".ico" | ".png" | ".jpg" | ".jpeg" | ".bmp" | ".gif" | ".webp"
    );
    if !is_picture {
        return frames::from_program(path, index);
    }
    if details.len() > TOO_LARGE {
        return Ok(None);
    }
    // The content decides, since plenty of ".ico" files are pictures with another name.
    let data = fs::read(path)?;
    match frames::from_ico(&data) {
        None if !frames::is_ico(&data) => decoder::decode(&data).map(Some),
        icon => Ok(icon),
    }
}

fn from_shell(name: &str) -> Result<Option<Picture>> {
    // SAFETY: the name lives as long as the call.
    let item = unsafe { SHCreateItemFromParsingName(&HSTRING::from(name), None) };
    // It is not there, or not any more.
    let Ok(item): Result<IShellItemImageFactory> = item else {
        return Ok(None);
    };
    let size = SIZE { cx: 256, cy: 256 };
    // SAFETY: the bitmap is ours, and `Bitmap` deletes it.
    let bitmap = gdi::Bitmap(unsafe { item.GetImage(size, SIIGBF_ICONONLY) }?);
    Ok(gdi::from_shell(&bitmap).map(remove_frame))
}
