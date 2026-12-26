//! Reads what Steam and Epic write down about the games they installed. `None` means "not an installed game".

use super::steam::KeyValues;
use crate::chars;
use crate::model::EntryKind;
use crate::pattern::Pattern;
use serde_json::Value;

/// An installed game according to the manifest of its store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameManifest {
    pub id: String,
    pub name: String,
    /// From Steam only the name of the folder inside `steamapps\common`.
    pub install_folder: String,
    pub launch_uri: String,
    pub kind: EntryKind,
    pub executable: Option<String>,
}

/// Software sold on Steam that is not a game. Steam says so only in a binary cache, hence this short list of the common ones.
const STEAM_SOFTWARE: [&str; 8] = [
    "431960",  // Wallpaper Engine
    "365670",  // Blender
    "1905180", // OBS Studio
    "993090",  // Lossless Scaling
    "629520",  // Soundpad
    "388080",  // Borderless Gaming
    "227260",  // DisplayFusion
    "250820",  // SteamVR
];
const STEAM_REDISTRIBUTABLES: &str = "228980";
const FULLY_INSTALLED: i32 = 4;

/// Reads an appmanifest_*.acf file of Steam.
pub fn steam_game(acf: &str) -> Option<GameManifest> {
    let root = KeyValues::parse(acf);
    let state = root.child("AppState")?;
    let text = |key| state.value(key).filter(|v| !v.is_empty());
    let (id, name, folder) = (text("appid")?, text("name")?, text("installdir")?);
    let flags: i32 = state.value("StateFlags")?.trim().parse().ok()?;
    if flags & FULLY_INSTALLED == 0 || id == STEAM_REDISTRIBUTABLES || NOT_A_GAME.is_match(name) {
        return None;
    }
    let is_software = STEAM_SOFTWARE.contains(&id);
    Some(GameManifest {
        id: id.to_owned(),
        name: name.to_owned(),
        install_folder: folder.to_owned(),
        launch_uri: format!("steam://rungameid/{id}"),
        kind: if is_software {
            EntryKind::App
        } else {
            EntryKind::Game
        },
        executable: None,
    })
}

/// Reads an *.item file of Epic. It may be half-written while Epic installs something.
pub fn epic_game(json: &str) -> Option<GameManifest> {
    let item: Value = serde_json::from_str(json).ok()?;
    let text = |property| item.get(property)?.as_str().filter(|s| !s.is_empty());

    let (app, name, folder) = (
        text("AppName")?,
        text("DisplayName")?,
        text("InstallLocation")?,
    );
    if item.get("bIsIncompleteInstall") == Some(&Value::Bool(true)) {
        return None;
    }
    // Add-ons are installed into their game and cannot be started.
    if text("MainGameAppName").is_some_and(|main| main != app) {
        return None;
    }
    let executable = text("LaunchExecutable")?;
    if NOT_A_GAME.is_match(name) {
        return None;
    }

    let categories: Vec<String> = match item.get("AppCategories") {
        Some(Value::Array(list)) => list
            .iter()
            .map(|category| chars::lower(category.as_str().unwrap_or("")))
            .collect(),
        _ => Vec::new(),
    };
    let is_a = |category: &str| categories.iter().any(|c| c == category);
    if is_a("addons") || is_a("plugins") {
        return None;
    }
    let id = match (text("CatalogNamespace"), text("CatalogItemId")) {
        (Some(space), Some(catalog)) => format!("{space}%3A{catalog}%3A{app}"),
        _ => app.to_owned(),
    };
    let is_game = is_a("games") || categories.is_empty(); // Unreal Engine is "engines"
    Some(GameManifest {
        id: app.to_owned(),
        name: name.to_owned(),
        install_folder: folder.replace('/', "\\"),
        launch_uri: format!("com.epicgames.launcher://apps/{id}?action=launch&silent=true"),
        kind: if is_game {
            EntryKind::Game
        } else {
            EntryKind::App
        },
        executable: Some(executable.replace('/', "\\")),
    })
}

/// The library folders of libraryfolders.vdf, in the layout of today and in the one before 2021.
pub fn steam_libraries(vdf: &str) -> Vec<String> {
    let root = KeyValues::parse(vdf);
    let Some(folders) = root.child("libraryfolders") else {
        return Vec::new();
    };
    let today = folders
        .children()
        .iter()
        .filter_map(|child| child.value("path"))
        .filter(|p| !p.is_empty());
    let before = (1..).map_while(|i: u32| folders.value(&i.to_string()));
    today.chain(before).map(str::to_owned).collect()
}

static NOT_A_GAME: Pattern = Pattern::new(&[
    r"^steamworks\b|^proton(?: |$)(?:\d|experimental|hotfix|next|easyanticheat|battleye)|^steam linux runtime\b|\bredistributables?$|\bsoundtrack\b|\bdedicated server$|\bost$|\bsdk$|\bartbook$|\bauthoring tools$",
]);

#[cfg(test)]
pub const PATTERNS: &[&Pattern] = &[&NOT_A_GAME];
