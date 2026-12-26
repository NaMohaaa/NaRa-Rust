use super::StoreApp;
use crate::chars;
use crate::library::rules::unique_by;

/// The name that was typed, names that begin with it, words that begin with it, then the rest. Shorter names first.
///
/// The C# version compares by the rules of the language of Windows, where "é" may be written as one sign or as two. WinGet has
/// names in Latin letters, in which this makes no difference.
pub fn order(apps: Vec<StoreApp>, text: &str, most: usize) -> Vec<StoreApp> {
    let mut apps: Vec<_> = unique_by(apps.into_iter(), |app| chars::upper(&app.id)).collect();
    apps.sort_by_cached_key(|app| match rank(&app.name, text) {
        4 => (4, 0),
        rank => (rank, chars::length(&app.name)),
    });
    apps.truncate(most);
    apps
}

fn rank(name: &str, text: &str) -> u8 {
    match () {
        () if chars::same_ignoring_case(name, text) => 0,
        () if chars::starts_ignoring_case(name, text) => 1,
        () if chars::contains_ignoring_case(name, &format!(" {text}")) => 2,
        () if chars::contains_ignoring_case(name, text) => 3,
        () => 4,
    }
}
