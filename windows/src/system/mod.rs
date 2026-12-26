//! Thin and safe covers over the Windows API.

mod changes;
mod com;
mod event;
mod folders;
mod items;
mod links;
mod registry;
mod text;
mod versions;

pub(crate) use changes::{FolderChanges, What};
pub use com::{Apartment, on_shell_thread};
pub(crate) use event::{Event, MOST_AT_ONCE, wait_for_any};
pub(crate) use folders::distinct;
pub use folders::{Folder, expand_guid_prefix};
pub use items::ItemList;
pub(crate) use items::tell_of_new_file;
pub(crate) use links::resolve_link;
pub(crate) use links::{LINK_ARGUMENTS, LINK_TARGET, PACKAGE_FAMILY, PACKAGE_FOLDER, property};
pub use links::{Link, LinkTarget, LinkWriter, read_link};
pub use registry::{Hive, Key, Value};
pub(crate) use text::{Buffer, take};
pub use text::{as_path, decode, expand, load_indirect, own_language, parent};
pub use versions::{VersionTexts, version_texts};
