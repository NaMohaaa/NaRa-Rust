use super::{Moment, Sources};
use crate::chars;
use serde::Serialize;

/// A setting with a few possible values, stored under the name of one.
pub(crate) trait Choice: Copy + 'static {
    const ALL: &'static [(&'static str, Self)];
}

macro_rules! choice {
    ($(#[$about:meta])* $name:ident { $($value:ident),+ }) => {
        $(#[$about])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
        pub enum $name { $($value),+ }

        impl $crate::model::Choice for $name {
            const ALL: &'static [(&'static str, Self)] = &[$((stringify!($value), Self::$value)),+];
        }
    };
}

pub(crate) use choice;

choice!(
    /// System is the language Windows has, if NaRa speaks it.
    UiLanguage {
        System,
        English,
        Arabic
    }
);
choice!(Theme {
    Dark,
    Light,
    System
});
choice!(Backdrop {
    Mica,
    Acrylic,
    Solid
});
choice!(IconScale {
    Small,
    Medium,
    Large
});
choice!(Layout { Grid, List });
choice!(Click { Single, Double });
choice!(SortMode {
    Custom,
    Name,
    MostUsed,
    RecentlyUsed,
    RecentlyInstalled
});
choice!(HotkeyAction {
    QuickSearch,
    Dashboard
});
choice!(DesktopMode {
    Supplement,
    Replace
});

/// In pixels of the whole desktop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowPlacement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monitor: Option<String>,
    pub dpi: i32,
}

/// Where the flame on the desktop was put, in pixels of the whole desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct FlameSpot {
    pub x: i32,
    pub y: i32,
}

/// settings.json.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub schema: i32,

    // Appearance
    pub language: UiLanguage,
    pub theme: Theme,
    /// "system" or #RRGGBB.
    pub accent: String,
    /// #RRGGBB, or `None` for the colour of the theme.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidebar_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading_color: Option<String>,
    pub backdrop: Backdrop,
    pub animations: bool,
    pub icon_scale: IconScale,
    pub layout: Layout,
    pub sort: SortMode,
    /// Parts of the window that the user doesn't want to see, see `parts`. Everything else is shown, also what later versions add.
    pub hidden_parts: Vec<String>,
    /// The flame in the window follows how hard the PC works.
    pub flame_follows_pc: bool,
    /// A small flame on the desktop as well.
    pub flame_on_desktop: bool,

    // Behaviour
    pub grid_click: Click,
    pub hotkey_enabled: bool,
    pub hotkey: String,
    pub hotkey_action: HotkeyAction,
    pub start_with_windows: bool,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub minimize_to_tray: bool,
    pub hide_after_launch: bool,
    pub desktop_mode: DesktopMode,

    // Finding apps
    pub watch_for_changes: bool,
    /// How often to look again even if nothing seems to have changed. 0 is never.
    pub rescan_minutes: i32,
    pub sources: Sources,
    pub extra_folders: Vec<String>,
    pub show_helpers: bool,
    pub show_system_tools: bool,
    pub notify_new_apps: bool,

    // Updates
    pub update_check: bool,

    // What NaRa notes down for itself
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flame_spot: Option<FlameSpot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement: Option<WindowPlacement>,
    pub first_run_done: bool,
    /// The last time GitHub answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_update_check: Option<Moment>,
    /// The version the tray told about, so that it does so once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub announced_update: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: Self::CURRENT_SCHEMA,
            language: UiLanguage::System,
            theme: Theme::Dark,
            accent: "#5B8CFF".into(),
            sidebar_color: None,
            heading_color: None,
            backdrop: Backdrop::Mica,
            animations: true,
            icon_scale: IconScale::Medium,
            layout: Layout::Grid,
            sort: SortMode::Name,
            hidden_parts: Vec::new(),
            flame_follows_pc: true,
            flame_on_desktop: false,
            grid_click: Click::Double,
            hotkey_enabled: true,
            hotkey: "Alt+Space".into(),
            hotkey_action: HotkeyAction::QuickSearch,
            start_with_windows: false,
            start_minimized: true,
            close_to_tray: true,
            minimize_to_tray: true,
            hide_after_launch: false,
            desktop_mode: DesktopMode::Supplement,
            watch_for_changes: true,
            rescan_minutes: 60,
            sources: Sources::ALL,
            extra_folders: Vec::new(),
            show_helpers: false,
            show_system_tools: true,
            notify_new_apps: true,
            update_check: true,
            flame_spot: None,
            placement: None,
            first_run_done: false,
            last_update_check: None,
            announced_update: None,
        }
    }
}

impl Settings {
    pub const CURRENT_SCHEMA: i32 = 1;

    pub fn shows(&self, part: &str) -> bool {
        !self
            .hidden_parts
            .iter()
            .any(|hidden| chars::same_ignoring_case(hidden, part))
    }

    /// For comparing: what NaRa notes down for itself changes nothing the user sees.
    pub fn without_notes(&self) -> Self {
        Self {
            placement: None,
            flame_spot: None,
            last_update_check: None,
            announced_update: None,
            ..self.clone()
        }
    }
}

/// The parts of the window that can be hidden, as they are written in the settings.
pub mod parts {
    use crate::chars;

    pub const COLLECTIONS: &str = "section:collections";
    pub const CATEGORIES: &str = "section:categories";
    pub const HOME_FAVORITES: &str = "home:favorites";
    pub const HOME_RECENT: &str = "home:recent";
    pub const HOME_FREQUENT: &str = "home:frequent";
    pub const HOME_COLLECTIONS: &str = "home:collections";
    pub const HOME_APPS: &str = "home:apps";

    pub fn row(name: &str) -> String {
        format!("row:{}", chars::lower(name))
    }

    pub fn collection(id: &str) -> String {
        format!("collection:{id}")
    }

    pub fn category(id: &str) -> String {
        format!("category:{id}")
    }
}
