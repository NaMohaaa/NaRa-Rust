//! What NaRa does on the PC besides starting apps: it tidies the desktop, starts with Windows, and knows how busy the PC is.

mod balloon;
mod desktop_icons;
mod desktop_tidy;
mod load;
mod startup;
#[cfg(test)]
mod tests;
mod this_pc;

pub use balloon::Balloons;
pub use desktop_icons::{are_desktop_icons_visible, show_desktop_icons};
pub use desktop_tidy::{DesktopShortcut, DesktopTidy, Tidied, find_archived};
pub use load::{LoadMeter, Usage};
pub use startup::{Startup, StartupState, startup_programs};
pub use this_pc::DiaryPc;
