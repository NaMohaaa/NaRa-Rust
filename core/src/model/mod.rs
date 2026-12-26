//! What is known about the apps of a PC, in the form that the C# version stores in its JSON files.

mod apps;
mod categories;
mod launch;
mod moment;

pub use apps::{AppCandidate, AppEntry, Catalog, EntryKind, Source, Sources};
pub use categories::Category;
pub use launch::{LaunchKind, LaunchSpec, looks_like_uri};
pub use moment::Moment;
