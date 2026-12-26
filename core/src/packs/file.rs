//! A pack to pass on, as a .narapack file. Whoever made the file may mean harm, so all of it is checked and nothing in it is ever
//! started.

use super::rules::{self, MOST_APPS};
use super::{Pack, PackApp};
use crate::chars;
use crate::language::{Language, Value as Part};
use crate::storage::{export, parse_json};
use serde::Serialize;
use serde_json::Value;
use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

pub const EXTENSION: &str = ".narapack";
const FORMAT: &str = "nara-pack";
const VERSION: i32 = 1;
const MOST_BYTES: u64 = 256 * 1024;

#[derive(Serialize)]
struct Written<'a> {
    format: &'a str,
    version: i32,
    name: &'a str,
    description: &'a str,
    glyph: &'a str,
    color: &'a str,
    apps: &'a [PackApp],
}

/// Why a file cannot be used.
#[derive(Debug)]
pub enum PackError {
    NotAPack,
    TooBig,
    TooNew,
    NoApps,
    /// It could not be read.
    Disk(io::Error),
}

impl PackError {
    /// What to tell the user. `None` when Windows has to say it.
    pub fn text(&self, language: Language) -> Option<String> {
        let text = match self {
            Self::NotAPack => language.text("This file is not a NaRa pack."),
            Self::TooBig => {
                let most = [Part::Number(MOST_APPS as i64)];
                return Some(
                    language.fill("This pack is too big. NaRa takes up to {0} apps.", &most),
                );
            }
            Self::TooNew => language
                .text("This pack was made by a newer version of NaRa. Update NaRa and try again."),
            Self::NoApps => language.text("There is no app in this pack that NaRa can install."),
            Self::Disk(_) => return None,
        };
        Some(text.into())
    }
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disk(error) => error.fmt(f),
            _ => f.write_str(&self.text(Language::English).unwrap_or_default()),
        }
    }
}

impl std::error::Error for PackError {}

impl From<io::Error> for PackError {
    fn from(error: io::Error) -> Self {
        Self::Disk(error)
    }
}

/// By its name, which Windows hands over when somebody opens one.
pub fn is_pack(path: &str) -> bool {
    chars::ends_ignoring_case(path, EXTENSION)
}

/// Without the id, which is one of this PC.
pub fn write(path: &Path, pack: &Pack) -> io::Result<()> {
    let written = Written {
        format: FORMAT,
        version: VERSION,
        name: &pack.name,
        description: &pack.description,
        glyph: &pack.glyph,
        color: &pack.color,
        apps: &pack.apps,
    };
    export(path, &written)
}

/// The pack has no id yet.
pub fn read(path: &Path, language: Language) -> Result<Pack, PackError> {
    // Not the length that Windows gives, because the file may still grow.
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MOST_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MOST_BYTES {
        return Err(PackError::TooBig);
    }
    parse(&bytes, language)
}

fn parse(bytes: &[u8], language: Language) -> Result<Pack, PackError> {
    let (root, mut reader) = parse_json(bytes).ok_or(PackError::NotAPack)?;
    let root = root
        .as_object()
        .filter(|root| root.get("format").and_then(Value::as_str) == Some(FORMAT))
        .ok_or(PackError::NotAPack)?;
    let version = root.get("version").and_then(Value::as_i64);
    match version.and_then(|v| i32::try_from(v).ok()) {
        // Before the rest is read, which may look different by then.
        Some(version) if version > VERSION => return Err(PackError::TooNew),
        Some(1..) => {}
        _ => return Err(PackError::NotAPack),
    }
    let pack = reader.pack(root, String::new());
    if !reader.dropped().is_empty() {
        return Err(PackError::NotAPack);
    }
    let apps = root.get("apps").and_then(Value::as_array);
    if apps.is_some_and(|apps| apps.len() > MOST_APPS) {
        return Err(PackError::TooBig);
    }
    let pack = rules::sanitize(pack, language);
    if pack.apps.is_empty() {
        return Err(PackError::NoApps);
    }
    Ok(pack)
}
