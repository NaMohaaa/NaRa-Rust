//! Thin and safe covers over the Windows API.

mod changes;
mod clock;
mod com;
mod event;
mod files;
mod folders;
mod items;
mod links;
mod names;
mod processes;
mod registry;
mod text;
mod versions;

pub(crate) use changes::{FolderChanges, What};
pub use clock::clock_time;
pub use com::{Apartment, on_shell_thread};
pub(crate) use com::{KeepMta, on_plain_thread};
pub(crate) use event::{Event, MOST_AT_ONCE, wait_for_any};
pub(crate) use files::{FileOperation, Watcher, can_add_to, can_move_away, is_there, plain_path};
pub use files::{is_gone_for_good, never_ask_for_disks, real_path};
pub use folders::{Folder, expand_guid_prefix, system_folder};
pub(crate) use folders::{distinct, path_of};
pub use items::ItemList;
pub(crate) use items::tell_of_new_file;
pub(crate) use links::{LINK_ARGUMENTS, LINK_TARGET, PACKAGE_FAMILY, PACKAGE_FOLDER, property};
pub use links::{Link, LinkTarget, LinkWriter, read_link};
pub(crate) use links::{installer_product, resolve_link};
pub use names::compare_names;
pub(crate) use processes::{Process, wait_for};
pub use registry::{Hive, Key, Value};
pub(crate) use registry::{delete_key, delete_value, set_value};
pub(crate) use text::{Buffer, expand_variables, take};
pub use text::{as_path, decode, expand, load_indirect, own_language, parent};
pub use versions::{VersionTexts, is_own_program, version_texts};
