//! The rules of NaRa, without a window and without the Windows API, so that they can be compared with the C# version.

pub mod catalog;
pub mod categories;
pub mod chars;
pub mod diary;
pub mod discovery;
pub mod fire;
pub mod language;
pub mod launching;
pub mod library;
pub mod log;
pub mod model;
pub mod own_name;
pub mod packs;
pub mod pattern;
pub mod search;
pub mod storage;
pub mod store;
mod sync;
pub mod uninstalling;
pub mod updates;

pub use sync::{Cancellation, lock};
