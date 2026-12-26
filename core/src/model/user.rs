use super::{Category, Moment};
use indexmap::IndexMap;
use serde::Serialize;

/// What the user decided about one app. Survives uninstalling and reinstalling it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUserData {
    pub favorite: bool,
    pub hidden: bool,
    /// Gone everywhere until it is restored in the settings.
    pub removed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_path: Option<String>,
    /// #RRGGBB for its name; `None` for the colour of the theme.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working_directory: Option<String>,
    pub always_admin: bool,
    pub launch_count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_launched: Option<Moment>,
    /// Newest first, and not all of them. Decides what is used most.
    pub recent_launches: Vec<Moment>,
    /// The identity keys of the app, so that this finds it again if it gets another id.
    pub keys: Vec<String>,
    /// For lists that mention apps that are no longer installed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_known_name: Option<String>,
}

/// What the "Edit details" dialog can change. `None` or blank is what was found on the PC.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppEdits {
    pub name: Option<String>,
    pub category_id: Option<String>,
    pub icon_path: Option<String>,
    pub target: Option<String>,
    pub arguments: Option<String>,
    pub working_directory: Option<String>,
    pub always_admin: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppCollection {
    pub id: String,
    pub name: String,
    /// A character of the Segoe Fluent Icons font.
    pub glyph: String,
    /// #RRGGBB
    pub color: String,
    pub app_ids: Vec<String>,
}

/// A category as it is shown: one of NaRa's own, or one the user made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryInfo {
    pub id: String,
    pub name: String,
    pub glyph: String,
    pub built_in: bool,
}

impl From<Category> for CategoryInfo {
    /// With its English name.
    fn from(category: Category) -> Self {
        Self {
            id: category.id().into(),
            name: category.name().into(),
            glyph: category.glyph().into(),
            built_in: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualApp {
    pub id: String,
    pub name: String,
    /// The path of any file, or a URI.
    pub target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working_directory: Option<String>,
    pub added_at: Moment,
}

/// A shortcut that "Tidy desktop" moved away, with what is needed to put it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivedShortcut {
    pub original_path: String,
    pub archived_path: String,
    pub moved_at: Moment,
}

/// library.json: the only file whose loss would hurt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryData {
    pub schema: i32,
    pub apps: IndexMap<String, AppUserData>,
    /// The favourites that are neither hidden nor removed.
    pub favorite_order: Vec<String>,
    pub custom_order: Vec<String>,
    pub collections: Vec<AppCollection>,
    pub custom_categories: Vec<CategoryInfo>,
    pub manual_apps: Vec<ManualApp>,
    pub archived_shortcuts: Vec<ArchivedShortcut>,
}

impl LibraryData {
    pub const CURRENT_SCHEMA: i32 = 1;

    /// Of an app the user never touched, the defaults.
    pub fn get(&self, app_id: &str) -> &AppUserData {
        static UNTOUCHED: AppUserData = AppUserData {
            favorite: false,
            hidden: false,
            removed: false,
            name: None,
            category_id: None,
            icon_path: None,
            name_color: None,
            target: None,
            arguments: None,
            working_directory: None,
            always_admin: false,
            launch_count: 0,
            last_launched: None,
            recent_launches: Vec::new(),
            keys: Vec::new(),
            last_known_name: None,
        };
        self.apps.get(app_id).unwrap_or(&UNTOUCHED)
    }
}

impl Default for LibraryData {
    fn default() -> Self {
        Self {
            schema: Self::CURRENT_SCHEMA,
            apps: IndexMap::new(),
            favorite_order: Vec::new(),
            custom_order: Vec::new(),
            collections: Vec::new(),
            custom_categories: Vec::new(),
            manual_apps: Vec::new(),
            archived_shortcuts: Vec::new(),
        }
    }
}
