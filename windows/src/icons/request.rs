use crate::discovery::{icon_file, is_remote};
use crate::system::as_path;
use nara_core::chars::{is_blank, rest_ignoring_case, same_ignoring_case, upper};
use nara_core::discovery::{Digest, extension, is_on_server};
use nara_core::model::{AppEntry, LaunchKind};
use std::fs;
use std::os::windows::fs::MetadataExt;

/// To be raised when the pictures would come out differently, so that those of older versions are made again.
const PIPELINE: i64 = 1;

/// Where the shell keeps every app that Windows knows.
pub const APPS_FOLDER: &str = r"shell:AppsFolder\";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An item of the Apps folder, by its id.
    AppItem,
    /// A .lnk, .url or .appref-ms file.
    Shortcut,
    /// A picture, or a file with icons in it.
    Artwork,
    /// Whatever Explorer shows for a file.
    ShellFile,
}

/// One place an icon can come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconSource {
    pub kind: Kind,
    pub location: String,
    pub index: i32,
    /// Another one when the file or package behind it is updated.
    stamp: String,
}

/// Where to look for one icon, the best place first.
#[derive(Clone, Debug)]
pub struct IconRequest {
    pub sources: Vec<IconSource>,
    /// The user picked this very picture, so it is worth a download and a question to a server.
    pub is_custom: bool,
    /// The name of its file. Everything that decides how the icon looks is in it.
    pub key: String,
}

fn is_shortcut(path: &str) -> bool {
    matches!(extension(path).as_str(), ".lnk" | ".url" | ".appref-ms")
}

#[rustfmt::skip]
fn holds_artwork(path: &str) -> bool {
    matches!(
        extension(path).as_str(),
        ".exe" | ".dll" | ".ico" | ".icl" | ".cpl" | ".scr" | ".mun" | ".ocx" | ".png" | ".jpg" | ".jpeg" | ".bmp" | ".gif" | ".webp"
    )
}

fn stamp(path: &str) -> String {
    // A server that is off takes half a minute to say so.
    if is_remote(path) {
        return "remote".into();
    }
    match fs::metadata(path) {
        Ok(file) => format!("{:x}-{:x}", file.last_write_time(), file.len()),
        Err(_) => "missing".into(),
    }
}

fn new(sources: Vec<IconSource>, is_custom: bool, generation: u32) -> IconRequest {
    let digest = Digest::default().number(PIPELINE).number(generation.into());
    let digest = sources.iter().fold(digest, |digest, source| {
        digest
            .number(source.kind as i64)
            .text(Some(&upper(&source.location)))
            .number(source.index.into())
            .text(Some(&source.stamp))
    });
    IconRequest {
        sources,
        is_custom,
        key: digest.finish(),
    }
}

impl IconRequest {
    /// A picture that the user picked: a path, or `path,index` for programs and icon libraries.
    pub fn custom(text: &str) -> Option<Self> {
        let (path, index) = icon_file(Some(text));
        let location = path?;
        let source = IconSource {
            kind: Kind::Artwork,
            stamp: stamp(&location),
            location,
            index,
        };
        Some(new(vec![source], true, 0))
    }

    /// The generation changes when the user wants to see it made anew.
    pub fn of(entry: &AppEntry, generation: u32) -> Self {
        let mut sources = Sources(Vec::new());
        let launch = &entry.launch;
        let is_file = launch.kind == LaunchKind::ShellItem;
        let target = is_file.then(|| as_path(&launch.target)).flatten();
        let app = rest_ignoring_case(&launch.target, APPS_FOLDER);
        if let Some(id) = app.or((launch.kind == LaunchKind::AppsFolder).then_some(&launch.target))
        {
            let part = |part: &Option<String>| part.clone().unwrap_or_default();
            let is_package = entry.package_family_name.is_some();
            sources.0.push(IconSource {
                kind: Kind::AppItem,
                location: id.to_owned(),
                index: 0,
                // The folder has the version in its name, for scans that did not find one.
                stamp: if is_package {
                    format!("{}|{}", part(&entry.version), part(&entry.install_location))
                } else {
                    String::new()
                },
            });
        }
        let own = target.as_deref();
        sources.add(own.filter(|path| is_shortcut(path)), 0);
        // Whoever made a shortcut chose the server it names. Showing a tile is no reason to sign in there.
        let is_allowed = |path: &str| {
            !is_on_server(path) || own.is_some_and(|own| same_ignoring_case(own, path))
        };
        let (icon, embedded) = icon_file(entry.icon_path.as_deref());
        let index = if entry.icon_index == 0 {
            embedded
        } else {
            entry.icon_index
        };
        sources.add(icon.as_deref().filter(|path| is_allowed(path)), index);
        sources.add(own, 0);
        let program = entry.target_path.as_deref().and_then(as_path);
        sources.add(program.as_deref().filter(|path| is_allowed(path)), 0);
        for origin in &entry.origin_paths {
            sources.add(
                Some(origin)
                    .filter(|path| is_shortcut(path))
                    .map(String::as_str),
                0,
            );
        }
        new(sources.0, false, generation)
    }
}

struct Sources(Vec<IconSource>);

impl Sources {
    fn add(&mut self, path: Option<&str>, index: i32) {
        let Some(path) = path.filter(|path| !is_blank(Some(path))) else {
            return;
        };
        let (kind, index) = if is_shortcut(path) {
            (Kind::Shortcut, 0)
        } else if holds_artwork(path) {
            (Kind::Artwork, index)
        } else {
            (Kind::ShellFile, index)
        };
        let is_known = |s: &IconSource| s.index == index && same_ignoring_case(&s.location, path);
        if !self.0.iter().any(is_known) {
            self.0.push(IconSource {
                kind,
                location: path.to_owned(),
                index,
                stamp: stamp(path),
            });
        }
    }
}
