//! New shortcuts, like the ones that Explorer makes.

use super::{app_id, failure, is_gone, is_shortcut};
use crate::icons::APPS_FOLDER;
use crate::system::{
    Folder, ItemList, LinkTarget, LinkWriter, expand, parent, read_link, resolve_link,
    tell_of_new_file,
};
use nara_core::chars::{first, is_blank, same_ignoring_case};
use nara_core::discovery::extension;
use nara_core::launching::LaunchError;
use nara_core::model::{AppEntry, LaunchKind, LaunchSpec};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

const LONGEST_NAME: usize = 120;

/// The program that a shortcut names, when it is gone. One that was only moved is not: Windows follows it, and repairs the shortcut
/// when it is opened.
pub fn dead_target(link: &str) -> Option<String> {
    let read = read_link(link).filter(|link| !link.is_advertised)?;
    let target = read.target.filter(|target| is_gone(target))?;
    match resolve_link(link) {
        Some(found) if !is_gone(&found) => None,
        _ => Some(target),
    }
}

/// Returns the path of the new shortcut.
pub fn create(
    folder: Option<String>,
    entry: &AppEntry,
    name: &str,
    spec: &LaunchSpec,
) -> Result<String, LaunchError> {
    // The desktop can be in OneDrive, or under a name in any language.
    let folder = folder.or_else(|| Folder::Desktop.path());
    let folder = folder.ok_or_else(|| LaunchError::UnknownPlace("Desktop".into()))?;
    let failed = |error: io::Error| failure(&error.into(), name, false);
    fs::create_dir_all(&folder).map_err(failed)?;
    let place = Place {
        folder: &folder,
        name: &safe_name(name),
    };
    let file = match spec.kind {
        LaunchKind::Uri => write_url(&place, entry, spec).map_err(failed)?,
        LaunchKind::AppsFolder => {
            let target = &spec.target;
            let item = ItemList::parse(&format!("{APPS_FOLDER}{}", app_id(target)));
            let item = item.map_err(|_| LaunchError::Missing(target.clone()))?;
            let link = LinkWriter {
                target: LinkTarget::Item(&item),
                arguments: given(spec.arguments.as_deref()),
                working_directory: None,
                description: given(entry.description.as_deref()),
                icon: None,
            };
            save(&place, &link)?
        }
        LaunchKind::ShellItem => create_for_file(&place, entry, spec)?,
    };
    tell_of_new_file(&file);
    Ok(file)
}

struct Place<'a> {
    folder: &'a str,
    name: &'a str,
}

impl Place<'_> {
    fn free_path(&self, ending: &str) -> String {
        let Self { folder, name } = self;
        let numbered = (2..).map(|number| format!(r"{folder}\{name} ({number}){ending}"));
        let mut paths = std::iter::once(format!(r"{folder}\{name}{ending}")).chain(numbered);
        let is_free = |path: &String| fs::symlink_metadata(path).is_err();
        paths.find(is_free).unwrap_or_default()
    }
}

fn given(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !is_blank(Some(text)))
}

fn save(place: &Place<'_>, link: &LinkWriter<'_>) -> Result<String, LaunchError> {
    let file = place.free_path(".lnk");
    link.save(&file)
        .map_err(|error| failure(&error, &file, false))?;
    Ok(file)
}

fn create_for_file(
    place: &Place<'_>,
    entry: &AppEntry,
    spec: &LaunchSpec,
) -> Result<String, LaunchError> {
    let target = expand(&spec.target).ok_or(LaunchError::NoProgram)?;
    if !Path::new(&target).exists() {
        return Err(LaunchError::Missing(target));
    }
    let (arguments, folder) = (
        given(spec.arguments.as_deref()),
        given(spec.working_directory.as_deref()),
    );
    let description = given(entry.description.as_deref());
    let icon = given(entry.icon_path.as_deref()).map(|icon| (icon, entry.icon_index));
    if !is_shortcut(&target) {
        let own_folder = parent(&target);
        return save(
            place,
            &LinkWriter {
                target: LinkTarget::Path(&target),
                arguments,
                working_directory: folder.or(own_folder.as_deref()),
                description,
                icon: icon.filter(|(icon, _)| Path::new(icon).is_file()),
            },
        );
    }
    let is_changed = (arguments.is_some() || folder.is_some()) && extension(&target) == ".lnk";
    let link = is_changed.then(|| read_link(&target)).flatten();
    if let Some(link) = link.filter(|link| !link.is_advertised)
        && let Some(program) = link.target.as_deref()
    {
        // A shortcut to a shortcut ignores arguments, so this one leads to the program.
        let own_icon = link
            .icon_path
            .as_deref()
            .map(|icon| (icon, link.icon_index));
        return save(
            place,
            &LinkWriter {
                target: LinkTarget::Path(program),
                arguments: arguments.or(link.arguments.as_deref()),
                working_directory: folder.or(link.working_directory.as_deref()),
                description,
                icon: own_icon.or(icon).or(Some((program, 0))),
            },
        );
    }
    // A copy keeps everything that a shortcut can hold: "run as administrator", the state of the window, its place in the taskbar.
    let file = place.free_path(&extension(&target));
    let copy = || {
        fs::copy(&target, &file)?;
        let mut permissions = fs::metadata(&file)?.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(&file, permissions)
    };
    copy().map_err(|error: io::Error| failure(&error.into(), &target, false))?;
    Ok(file)
}

fn write_url(place: &Place<'_>, entry: &AppEntry, spec: &LaunchSpec) -> io::Result<String> {
    let file = place.free_path(".url");
    let mut text = format!(
        "\u{FEFF}[InternetShortcut]\r\nURL={}\r\n",
        spec.target.trim()
    );
    let (icon, index) = match &entry.icon_path {
        Some(icon) => (Some(icon), entry.icon_index),
        None => (entry.target_path.as_ref(), 0),
    };
    if let Some(icon) = icon.filter(|icon| Path::new(icon).is_file()) {
        text.push_str(&format!("IconFile={icon}\r\nIconIndex={index}\r\n"));
    }
    // Only in this form can Windows read every name.
    let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    File::create_new(&file)?.write_all(&bytes)?;
    Ok(file)
}

/// A name that a file can have.
pub fn safe_name(name: &str) -> String {
    let is_forbidden = |c: char| c < ' ' || "\"<>|:*?\\/".contains(c);
    let parts = name
        .split(|c| c == ' ' || is_forbidden(c))
        .filter(|part| !part.is_empty());
    let clean = parts.collect::<Vec<_>>().join(" ");
    let clean = first(&clean, LONGEST_NAME).trim_end_matches(['.', ' ']);
    // "NUL.anything" is still the device that swallows everything.
    let start = clean.split('.').next().unwrap_or_default();
    let is_numbered = |device: &str| {
        let rest = start
            .get(..3)
            .filter(|s| same_ignoring_case(s, device))
            .map(|_| &start[3..]);
        rest.is_some_and(|rest| matches!(rest.as_bytes(), [b'1'..=b'9']))
    };
    let is_device = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|d| same_ignoring_case(d, start))
        || is_numbered("COM")
        || is_numbered("LPT");
    match clean {
        "" => "Shortcut".into(),
        clean if is_device => format!("_{clean}"),
        clean => clean.into(),
    }
}
