use super::listing::{add_files, created_at, files, is_file, is_folder, join};
use super::registry::{UNINSTALL_KEYS, icon_file};
use super::{Found, State, go_on};
use crate::system::{Folder, Hive, Key, as_path, distinct, parent};
use nara_core::Cancellation;
use nara_core::catalog::{AppSource, ScanOptions};
use nara_core::chars::starts_ignoring_case;
use nara_core::discovery::{
    Digest, epic_game, file_name, file_name_without_extension, steam_game, steam_libraries,
};
use nara_core::log;
use nara_core::model::{AppCandidate, LaunchKind, LaunchSpec, Source};
use nara_core::uninstalling::canonical;
use std::collections::HashSet;
use std::fs;

/// Installed games, according to the files of Steam and the Epic Games Store.
pub struct Games;

impl AppSource for Games {
    fn kind(&self) -> Source {
        Source::Games
    }

    fn fingerprint(&self, _: &ScanOptions, _: &Cancellation) -> State {
        let libraries = libraries(&steam_folders()).into_iter();
        let digest = libraries.fold(Digest::default(), |digest, library| {
            add_files(digest, &library, &files(&library, 0, &[".acf"]))
        });
        let digest = match epic_folder() {
            Some(folder) => add_files(digest, &folder, &files(&folder, 0, &[".item"])),
            None => digest,
        };
        Ok(Some(digest.finish()))
    }

    fn scan(&self, _: &ScanOptions, cancellation: &Cancellation) -> Found {
        let mut found = Vec::new();
        scan_steam(&mut found, cancellation)?;
        scan_epic(&mut found, cancellation)?;
        Ok(found)
    }
}

/// Folders that hold one folder for each game.
pub fn libraries_of_this_pc() -> Vec<String> {
    let steam = libraries(&steam_folders()).into_iter();
    let steam = steam.flat_map(|library| [join(&library, "common"), library]);
    let mut games = Vec::new();
    // What could not be read is only one place less to look after.
    let _ = scan_steam(&mut games, &Cancellation::default());
    let _ = scan_epic(&mut games, &Cancellation::default());
    let games = games.into_iter().filter_map(|game| game.install_location);
    let gog = Key::open(Hive::LocalMachine, r"SOFTWARE\WOW6432Node\GOG.com\Games");
    let gog = gog.into_iter().flat_map(|games| {
        let names = games.sub_key_names().into_iter();
        names.filter_map(move |name| games.sub_key(&name)?.text("path"))
    });
    let above = games
        .chain(gog)
        .filter_map(|game| parent(&canonical(&game)?));
    distinct(steam.chain(above).map(Some))
}

fn read_text(path: &str) -> Option<String> {
    let bytes = fs::read(path)
        .inspect_err(|e| log::warn(format_args!("Unreadable list of games {path}: {e}")));
    let text = String::from_utf8_lossy(&bytes.ok()?).into_owned();
    Some(
        text.strip_prefix('\u{FEFF}')
            .map_or(text.clone(), String::from),
    )
}

// ---- Steam --------------------------------------------------------------------------------------

/// Where Steam may be installed. The registry can name the folder above or below the real one.
fn steam_folders() -> Vec<String> {
    let places = [
        (Hive::CurrentUser, r"Software\Valve\Steam", "SteamPath"),
        (
            Hive::LocalMachine,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
        ),
        (Hive::LocalMachine, r"SOFTWARE\Valve\Steam", "InstallPath"),
    ];
    let paths = places.into_iter().filter_map(|(hive, key, value)| {
        let path = as_path(&Key::open(hive, key)?.text(value)?)?;
        Some(path.trim_end_matches('\\').to_owned())
    });
    let folders = paths.flat_map(|path| {
        let below = join(&path, "Steam");
        let above = parent(&path);
        [Some(path), Some(below), above]
    });
    let is_steam = |folder: &String| {
        is_folder(&join(folder, "steamapps"))
            || is_file(&join(folder, r"config\libraryfolders.vdf"))
    };
    distinct(folders.map(|folder| folder.filter(is_steam)))
}

/// The folder "steamapps" of every library whose drive is there.
fn libraries(steam_folders: &[String]) -> Vec<String> {
    let lists = steam_folders.iter().flat_map(|steam| {
        ["steamapps", "config"].map(|folder| join(steam, &format!(r"{folder}\libraryfolders.vdf")))
    });
    let texts = lists
        .filter(|list| is_file(list))
        .filter_map(|list| read_text(&list));
    let listed = texts.flat_map(|text| steam_libraries(&text));
    let listed = listed.filter_map(|library| as_path(&library));
    // Steam's own list first: it has the paths in their proper spelling, and the registry in small letters.
    let all = listed.chain(steam_folders.iter().cloned());
    let all = all.map(|library| join(&library, "steamapps"));
    distinct(all.map(|library| Some(library).filter(|l| is_folder(l))))
}

fn scan_steam(found: &mut Vec<AppCandidate>, cancellation: &Cancellation) -> Result<(), String> {
    let steam = steam_folders();
    let mut seen = HashSet::new();
    for library in libraries(&steam) {
        for file in files(&library, 0, &[".acf"]) {
            go_on(cancellation)?;
            if !starts_ignoring_case(file_name(&file.path), "appmanifest_") {
                continue;
            }
            let Some(game) = read_text(&file.path).and_then(|text| steam_game(&text)) else {
                continue;
            };
            let folder = join(&library, &format!(r"common\{}", game.install_folder));
            if !is_folder(&folder) || !seen.insert(game.id.clone()) {
                continue;
            }
            let (icon_path, icon_index) = steam_icon(&game.id, &steam);
            found.push(AppCandidate {
                launch: Some(LaunchSpec::new(LaunchKind::Uri, game.launch_uri)),
                kind: game.kind,
                origin_path: Some(file.path),
                installed_at: created_at(&folder),
                install_location: Some(folder),
                icon_path,
                icon_index,
                ..AppCandidate::new(Source::Games, game.name)
            });
        }
    }
    Ok(())
}

fn steam_icon(id: &str, steam_folders: &[String]) -> (Option<String>, i32) {
    let registered = UNINSTALL_KEYS.into_iter().find_map(|(hive, path)| {
        let key = Key::open(hive, &format!(r"{path}\Steam App {id}"))?;
        let (icon, index) = icon_file(key.text("DisplayIcon").as_deref());
        Some((icon.filter(|icon| is_file(icon))?, index))
    });
    if let Some((icon, index)) = registered {
        return (Some(icon), index);
    }
    let cached = steam_folders.iter().find_map(|steam| {
        let cache = join(steam, r"appcache\librarycache");
        // Older versions have "381210_icon.jpg", newer ones "381210\<hash>.jpg", the only file there with such a name.
        let old = join(&cache, &format!("{id}_icon.jpg"));
        if is_file(&old) {
            return Some(old);
        }
        let is_hash = |name: &str| name.len() == 40 && name.bytes().all(|b| b.is_ascii_hexdigit());
        let pictures = files(&join(&cache, id), 0, &[".jpg"]).into_iter();
        let mut pictures = pictures.map(|picture| picture.path);
        pictures.find(|path| is_hash(file_name_without_extension(path)))
    });
    (cached, 0)
}

// ---- Epic ---------------------------------------------------------------------------------------

fn epic_folder() -> Option<String> {
    let data = Folder::ProgramData.path()?;
    Some(join(&data, r"Epic\EpicGamesLauncher\Data\Manifests"))
}

fn scan_epic(found: &mut Vec<AppCandidate>, cancellation: &Cancellation) -> Result<(), String> {
    let folder = epic_folder().unwrap_or_default();
    for file in files(&folder, 0, &[".item"]) {
        go_on(cancellation)?;
        let game = read_text(&file.path).and_then(|text| epic_game(&text));
        let Some(game) = game.filter(|game| is_folder(&game.install_folder)) else {
            continue;
        };
        let program = game.executable.map(|exe| join(&game.install_folder, &exe));
        let program = program.filter(|program| is_file(program));
        found.push(AppCandidate {
            launch: Some(LaunchSpec::new(LaunchKind::Uri, game.launch_uri)),
            kind: game.kind,
            origin_path: Some(file.path),
            target_path: program.clone(),
            icon_path: program,
            installed_at: created_at(&game.install_folder),
            install_location: Some(game.install_folder),
            ..AppCandidate::new(Source::Games, game.name)
        });
    }
    Ok(())
}
