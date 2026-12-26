//! The files of NaRa. What the user chose survives a crash, a damaged file and a version that knows less or more.

mod backup;
mod document;
mod file;
mod paths;
mod reading;
mod settings;

pub use backup::{BackupFile, Backups, Import, ImportError, ImportedCommand};
pub(crate) use document::Document;
pub(crate) use file::{beside, export, new_id, save as save_file};
pub use paths::Paths;
pub(crate) use reading::parse as parse_json;
pub use settings::SettingsService;
