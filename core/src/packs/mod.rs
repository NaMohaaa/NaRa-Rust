//! Sets of apps that set up a PC in one go: ready-made ones, those of the user, and those that somebody passed on.

mod collector;
mod file;
mod library;
mod rules;
pub mod templates;

pub use collector::PackCollector;
pub use file::{EXTENSION, PackError, is_pack, read, write};
pub use library::PackLibrary;
pub use rules::{
    DEFAULT_COLOR, DEFAULT_GLYPH, LONGEST_DESCRIPTION, LONGEST_NAME, MOST_APPS, app, is_runtime,
    is_store_id, line, sanitize,
};

use serde::Serialize;

/// An app of a pack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PackApp {
    /// In WinGet, or that of an app on the shelf which only the Microsoft Store has.
    #[serde(rename = "id")]
    pub store_id: String,
    pub name: String,
}

/// Nothing but names and ids: no paths, no addresses, no commands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Pack {
    /// Empty as long as it is not one of the user's.
    pub id: String,
    pub name: String,
    pub description: String,
    pub glyph: String,
    pub color: String,
    pub apps: Vec<PackApp>,
}
