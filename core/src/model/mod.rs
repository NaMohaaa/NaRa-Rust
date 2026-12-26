//! What is known about the apps of a PC and what the user decided, in the form that the C# version stores in its JSON files.

mod apps;
mod categories;
mod hotkey;
mod launch;
mod moment;
mod settings;
mod user;

pub use apps::{AppCandidate, AppEntry, Catalog, EntryKind, Source, Sources};
pub use categories::Category;
pub use hotkey::Hotkey;
pub use launch::{LaunchKind, LaunchSpec, looks_like_uri};
pub use moment::{Clock, Moment};
pub use settings::{
    Backdrop, Click, DesktopMode, FlameSpot, HotkeyAction, IconScale, Layout, Settings, SortMode,
    Theme, UiLanguage, WindowPlacement, parts,
};
pub(crate) use settings::{Choice, choice};
pub use user::{
    AppCollection, AppEdits, AppUserData, ArchivedShortcut, CategoryInfo, LibraryData, ManualApp,
};
