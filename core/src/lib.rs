//! The rules of NaRa, without a window and without the Windows API, so that they can be compared with the C# version.

pub mod categories;
mod chars;
pub mod diary;
pub mod discovery;
pub mod language;
pub mod library;
pub mod log;
pub mod model;
pub mod own_name;
pub mod packs;
mod pattern;
pub mod search;
pub mod storage;
pub mod store;
mod sync;
pub mod uninstalling;
pub mod updates;

pub use sync::Cancellation;
