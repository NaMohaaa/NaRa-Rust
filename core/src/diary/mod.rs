//! What changed on this PC: apps that came, went or have a new version, and programs that start with Windows.

mod data;
pub mod query;
mod rules;
mod service;
pub mod versions;

pub use data::{DiaryData, DiaryEntry, DiaryKind, KnownApp, KnownStart};
pub use rules::{DiaryScan, ENTRIES_KEPT, SETTLE, StartupProgram, ThisPc, compare, is_waiting};
pub use service::PcDiary;
