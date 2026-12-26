//! What valid library data looks like. The same for loading, importing and editing.

use crate::chars::is_blank;
use crate::discovery::file_name_without_extension;
use crate::model::{
    AppCollection, AppUserData, ArchivedShortcut, Category, CategoryInfo, LibraryData, ManualApp,
    looks_like_uri,
};
use indexmap::IndexMap;
use std::cmp::Reverse;
use std::collections::HashSet;
use std::hash::Hash;

pub const MOST_RECENT_LAUNCHES: usize = 60;

/// Characters of the Segoe Fluent Icons font.
const COLLECTION_GLYPH: &str = "\u{E8B7}";
pub const CATEGORY_GLYPH: &str = "\u{E8EC}";
const COLLECTION_COLOR: &str = "#7C8CFF";

/// Without spaces around it. `None` when nothing is left that can be seen: signs without a width would give an app no name at all.
pub fn visible(text: &str) -> Option<String> {
    let invisible = [
        '\u{200B}', '\u{200C}', '\u{200D}', '\u{200E}', '\u{200F}', '\u{FEFF}',
    ];
    // All at once, so that cleaning a text twice changes nothing: an import is checked after the first time.
    let text = text.trim_matches(|c: char| c.is_whitespace() || invisible.contains(&c));
    (!text.is_empty()).then(|| text.into())
}

fn visible_part(text: Option<String>) -> Option<String> {
    text.as_deref().and_then(visible)
}

/// "#RRGGBB" in upper case.
pub fn hex_color(text: &str) -> Option<String> {
    let text = text.trim();
    let digits = text.strip_prefix('#')?;
    let is_color = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit());
    is_color.then(|| text.to_ascii_uppercase())
}

/// The first of those with the same key.
pub fn unique_by<T, K: Eq + Hash>(
    items: impl Iterator<Item = T>,
    key: impl Fn(&T) -> K,
) -> impl Iterator<Item = T> {
    let mut known = HashSet::new();
    items.filter(move |item| known.insert(key(item)))
}

/// Every id once, and no blank ones.
pub fn unique<S: AsRef<str>>(ids: &[S]) -> Vec<String> {
    let ids = ids
        .iter()
        .map(AsRef::as_ref)
        .filter(|id| !is_blank(Some(id)));
    unique_by(ids, |id| *id).map(String::from).collect()
}

pub fn is_known_category(id: &str, own: &[CategoryInfo]) -> bool {
    Category::from_id(id).is_some() || own.iter().any(|c| c.id == id)
}

pub fn is_shown_favorite(user: &AppUserData) -> bool {
    user.favorite && !user.hidden && !user.removed
}

/// The user decided nothing about the app: there is nothing but its keys and its last name.
pub fn is_pristine(user: &AppUserData) -> bool {
    let AppUserData {
        favorite,
        hidden,
        removed,
        name,
        category_id,
        icon_path,
        name_color,
        target,
        arguments,
        working_directory,
        always_admin,
        launch_count,
        last_launched,
        recent_launches,
        keys: _,
        last_known_name: _,
    } = user;
    let texts = [
        name,
        category_id,
        icon_path,
        name_color,
        target,
        arguments,
        working_directory,
    ];
    !(*favorite || *hidden || *removed || *always_admin)
        && texts.iter().all(|t| t.is_none())
        && *launch_count == 0
        && last_launched.is_none()
        && recent_launches.is_empty()
}

/// Collections and the order of the user point at apps too, so the keys of those are worth keeping.
pub fn referenced_ids(data: &LibraryData) -> HashSet<&str> {
    let in_collections = data.collections.iter().flat_map(|c| &c.app_ids);
    data.custom_order
        .iter()
        .chain(in_collections)
        .map(String::as_str)
        .collect()
}

/// A new order that may only be about a part of the list, such as what a filter shows. Ids that it does not mention keep their
/// place, and the others share the places that are left.
pub fn reorder(current: &[String], wanted: &[String]) -> Vec<String> {
    let mentioned: HashSet<_> = wanted.iter().collect();
    let mut next = wanted.iter();
    let mut order: Vec<_> = current
        .iter()
        .map(|id| {
            if mentioned.contains(id) {
                next.next().unwrap_or(id)
            } else {
                id
            }
        })
        .cloned()
        .collect();
    order.extend(next.cloned());
    order
}

/// Makes everything that a file can hold safe to use, without dropping what is merely unusual.
pub fn sanitize(data: LibraryData) -> LibraryData {
    let categories = categories(data.custom_categories);
    let own: HashSet<_> = categories.iter().map(|c| c.id.as_str()).collect();
    let apps: IndexMap<_, _> = data
        .apps
        .into_iter()
        .filter(|(id, _)| !is_blank(Some(id)))
        .map(|(id, user)| (id, app(user, &own)))
        .filter(|(_, user)| !is_pristine(user) || !user.keys.is_empty())
        .collect();

    let is_favorite = |id: &&String| apps.get(*id).is_some_and(is_shown_favorite);
    let ordered = unique(&data.favorite_order);
    let favorites = ordered
        .iter()
        .filter(is_favorite)
        .chain(apps.keys().filter(is_favorite));

    LibraryData {
        schema: LibraryData::CURRENT_SCHEMA,
        favorite_order: unique_by(favorites, |id| *id).cloned().collect(),
        custom_order: unique(&data.custom_order),
        collections: unique_by(
            data.collections
                .into_iter()
                .filter(|c| !is_blank(Some(&c.id))),
            |c| c.id.clone(),
        )
        .map(collection)
        .collect(),
        manual_apps: {
            let usable = |m: &ManualApp| !is_blank(Some(&m.id)) && visible(&m.target).is_some();
            unique_by(data.manual_apps.into_iter().filter(usable), |m| {
                m.id.clone()
            })
            .map(manual_app)
            .collect()
        },
        archived_shortcuts: archived(data.archived_shortcuts),
        custom_categories: categories,
        apps,
    }
}

pub fn archived(mut shortcuts: Vec<ArchivedShortcut>) -> Vec<ArchivedShortcut> {
    shortcuts.retain(|s| !is_blank(Some(&s.original_path)) && !is_blank(Some(&s.archived_path)));
    shortcuts
}

pub fn collection(c: AppCollection) -> AppCollection {
    AppCollection {
        name: visible(&c.name).unwrap_or_else(|| "Collection".into()),
        glyph: visible(&c.glyph).unwrap_or_else(|| COLLECTION_GLYPH.into()),
        color: hex_color(&c.color).unwrap_or_else(|| COLLECTION_COLOR.into()),
        app_ids: unique(&c.app_ids),
        id: c.id,
    }
}

pub fn manual_app(m: ManualApp) -> ManualApp {
    let target = m.target.trim();
    let name = visible(&m.name).unwrap_or_else(|| {
        let file = || {
            visible(file_name_without_extension(
                target.trim_end_matches(['\\', '/']),
            ))
        };
        let file = if looks_like_uri(target) { None } else { file() };
        file.unwrap_or_else(|| target.into())
    });
    ManualApp {
        name,
        target: target.into(),
        arguments: visible_part(m.arguments),
        working_directory: visible_part(m.working_directory),
        ..m
    }
}

fn app(u: AppUserData, own: &HashSet<&str>) -> AppUserData {
    let mut recent = u.recent_launches;
    recent.sort_by_key(|&at| Reverse(at));
    recent.truncate(MOST_RECENT_LAUNCHES);
    AppUserData {
        name: visible_part(u.name),
        category_id: u
            .category_id
            .filter(|id| Category::from_id(id).is_some() || own.contains(id.as_str())),
        icon_path: visible_part(u.icon_path),
        name_color: u.name_color.as_deref().and_then(hex_color),
        target: visible_part(u.target),
        arguments: visible_part(u.arguments),
        working_directory: visible_part(u.working_directory),
        recent_launches: recent,
        keys: unique(&u.keys),
        ..u
    }
}

fn categories(list: Vec<CategoryInfo>) -> Vec<CategoryInfo> {
    let usable = list.into_iter().filter_map(|c| {
        let is_own = !is_blank(Some(&c.id)) && Category::from_id(&c.id).is_none();
        let name = visible(&c.name).filter(|_| is_own)?;
        Some(CategoryInfo {
            name,
            glyph: visible(&c.glyph).unwrap_or_else(|| CATEGORY_GLYPH.into()),
            built_in: false,
            id: c.id,
        })
    });
    unique_by(usable, |c| c.id.clone()).collect()
}
