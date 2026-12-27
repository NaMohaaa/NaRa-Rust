//! What the pages of the library show, worked out from the apps, the choices of the user and the settings. Knows no window.

use nara_core::chars::same_ignoring_case;
use nara_core::discovery::{NameKey, file_name_without_extension, versions_conflict};
use nara_core::language::{ClockTime, Language, Value};
use nara_core::library::query::{self, NameOrder, ResolvedApp};
use nara_core::model::{Catalog, Category, CategoryInfo, EntryKind, LibraryData, Moment, Settings};
use nara_core::search::{
    Document,
    aliases::{AppIdentity, aliases_for},
};
use nara_core::uninstalling::is_offered;
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

/// Steps of 100 nanoseconds.
const MINUTE: i128 = 600_000_000;
const NEW_FOR_DAYS: i128 = 7;
/// Apps that the very first scan found are not new, they were simply there.
const FIRST_SCAN_MINUTES: i128 = 5;
/// So many starts, counted by `query::usage`, make an app as important as it gets.
const MUCH_USED: f64 = 8.0;

/// An app the way the page draws it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: String,
    pub name: String,
    /// What Windows calls it, when the user has given it another name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
    /// "Blackmagic Design · Creative": the line under a name in lists.
    pub about: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub category: String,
    pub favorite: bool,
    pub hidden: bool,
    pub is_new: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used: Option<String>,
    /// Changes when the picture may look different.
    pub icon: String,
    /// The user has chosen a category, instead of the one NaRa found.
    pub is_moved: bool,
    pub can_burn: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub glyph: String,
    pub color: Option<String>,
    pub count: usize,
    #[serde(rename = "builtIn")]
    pub built_in: bool,
}

/// Everything about the library that the window needs, as one answer. A page is a list of places in `apps`.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub apps: Vec<Card>,
    pub pages: BTreeMap<String, Vec<usize>>,
    pub collections: Vec<Row>,
    pub categories: Vec<Row>,
    pub status: String,
    pub is_scanning: bool,
    pub removed: usize,
}

/// What the view is made from.
#[derive(Clone, Copy)]
pub struct Ingredients<'a> {
    pub catalog: &'a Catalog,
    pub library: &'a LibraryData,
    pub categories: &'a [CategoryInfo],
    pub settings: &'a Settings,
    pub language: Language,
    pub now: Moment,
    pub names: NameOrder<'a>,
    pub clock: ClockTime<'a>,
    pub is_scanning: bool,
}

impl<'a> Ingredients<'a> {
    /// Every app that can be found, also hidden ones and the tools of Windows.
    fn resolve(&self) -> Vec<ResolvedApp<'a>> {
        let everything = Settings {
            show_system_tools: true,
            ..self.settings.clone()
        };
        query::resolve(self.catalog, self.library, &everything, true)
    }

    fn is_visible(&self, app: &ResolvedApp) -> bool {
        !app.user.hidden
            && (app.entry.kind != EntryKind::SystemTool
                || self.settings.show_system_tools
                || app.user.favorite)
    }

    fn category_name(&self, app: &ResolvedApp) -> &'a str {
        let name = |id: &str| self.categories.iter().find(|c| c.id == id);
        name(app.category_id())
            .or_else(|| name(Category::Other.id()))
            .map_or("", |c| c.name.as_str())
    }
}

/// Never started, no helper, and found in the last days, but not by the first scan.
fn is_new(app: &ResolvedApp, first: Moment, now: Moment) -> bool {
    let seen = app.entry.first_seen;
    app.user.launch_count == 0
        && !app.entry.kind.is_helper()
        && seen.ticks_since(first) > FIRST_SCAN_MINUTES * MINUTE
        && now.ticks_since(seen) < NEW_FOR_DAYS * 24 * 60 * MINUTE
}

/// A sign that the icon has to be asked for again.
fn icon_version(app: &ResolvedApp, generation: u32) -> String {
    let entry = app.entry;
    nara_core::discovery::Digest::default()
        .text(app.user.icon_path.as_deref())
        .text(entry.icon_path.as_deref())
        .number(entry.icon_index.into())
        .text(entry.target_path.as_deref())
        .text(entry.version.as_deref())
        .number(generation.into())
        .finish()
}

pub fn show(from: &Ingredients, generations: &HashMap<String, u32>) -> Shown {
    let Ingredients {
        library,
        settings,
        language,
        now,
        ..
    } = *from;
    let resolved = from.resolve();
    let first = from
        .catalog
        .entries
        .iter()
        .map(|e| e.first_seen)
        .min()
        .unwrap_or_default();

    let place: HashMap<&str, usize> = resolved
        .iter()
        .enumerate()
        .map(|(at, app)| (app.id(), at))
        .collect();
    let at = |app: &ResolvedApp| place[app.id()];
    let places = |apps: Vec<ResolvedApp>| apps.iter().map(at).collect::<Vec<_>>();
    let sorted = |mut apps: Vec<ResolvedApp<'_>>| {
        query::sort(
            &mut apps,
            settings.sort,
            &library.custom_order,
            now,
            from.names,
        );
        apps.iter().map(at).collect::<Vec<_>>()
    };

    let visible: Vec<ResolvedApp> = resolved
        .iter()
        .copied()
        .filter(|a| from.is_visible(a))
        .collect();
    // Also Windows tools that the user keeps out of the grids: whoever opened one wants to find it here.
    let findable: Vec<ResolvedApp> = resolved
        .iter()
        .copied()
        .filter(|a| !a.user.hidden)
        .collect();
    let choose = |test: &dyn Fn(&ResolvedApp) -> bool| {
        visible
            .iter()
            .copied()
            .filter(|a| test(a))
            .collect::<Vec<_>>()
    };

    let mut pages = BTreeMap::new();
    let mut page = |key: &str, apps: Vec<usize>| {
        pages.insert(key.to_owned(), apps);
    };
    // Home is the curated face: Windows' own tools live under All apps and in their category.
    page(
        "home",
        sorted(choose(&|a| {
            a.entry.kind != EntryKind::SystemTool || a.user.favorite
        })),
    );
    page("all", sorted(visible.clone()));

    let mut favorites = choose(&|a| a.user.favorite);
    favorites.sort_by(|a, b| (from.names)(a.name(), b.name()));
    query::sort_in_order(&mut favorites, &library.favorite_order);
    page("favorites", places(favorites));

    let mut recent = findable.clone();
    recent.retain(|a| a.user.last_launched.is_some());
    recent.sort_by_key(|a| Reverse(a.user.last_launched));
    page("recent", places(recent));

    let mut frequent = findable.clone();
    frequent.retain(|a| a.user.launch_count > 0);
    frequent.sort_by_key(|a| Reverse(a.user.launch_count));
    frequent.sort_by(|a, b| query::usage(b.user, now).total_cmp(&query::usage(a.user, now)));
    page("frequent", places(frequent));

    let mut new = choose(&|a| is_new(a, first, now));
    new.sort_by_key(|a| Reverse(a.entry.first_seen));
    page("new", places(new));
    page(
        "hidden",
        sorted(resolved.iter().copied().filter(|a| a.user.hidden).collect()),
    );

    let mut uninstall: Vec<ResolvedApp> = resolved
        .iter()
        .copied()
        .filter(|a| is_offered(a.entry))
        .collect();
    uninstall.sort_by(|a, b| (from.names)(a.name(), b.name()));
    page("uninstall", places(uninstall));

    let mut categories = Vec::new();
    for category in from.categories {
        let inside = sorted(choose(&|a| a.category_id() == category.id));
        // Those of the user are shown even when they are empty, or a new one would be nowhere to be found.
        if !category.built_in || !inside.is_empty() {
            categories.push(Row {
                id: category.id.clone(),
                name: category.name.clone(),
                glyph: category.glyph.clone(),
                color: None,
                count: inside.len(),
                built_in: category.built_in,
            });
        }
        pages.insert(format!("category:{}", category.id), inside);
    }

    let mut collections = Vec::new();
    for collection in &library.collections {
        let inside: Vec<usize> = collection
            .app_ids
            .iter()
            .filter_map(|id| place.get(id.as_str()).copied())
            .filter(|&at| !resolved[at].user.hidden)
            .collect();
        collections.push(Row {
            id: collection.id.clone(),
            name: collection.name.clone(),
            glyph: collection.glyph.clone(),
            color: Some(collection.color.clone()),
            count: inside.len(),
            built_in: false,
        });
        pages.insert(format!("collection:{}", collection.id), inside);
    }

    let card = |app: &ResolvedApp| {
        let category = from.category_name(app);
        let maker = app.entry.publisher.as_deref();
        let maker = maker.filter(|m| !m.is_empty() && !same_ignoring_case(m, app.name()));
        Card {
            id: app.id().into(),
            name: app.name().into(),
            original: (app.name() != app.entry.name).then(|| app.entry.name.clone()),
            about: maker.map_or_else(
                || category.to_owned(),
                |maker| language.fill("{0} · {1}", &[Value::Text(maker), Value::Text(category)]),
            ),
            description: app
                .entry
                .description
                .clone()
                .filter(|d| !d.is_empty() && !same_ignoring_case(d, app.name())),
            category: app.category_id().into(),
            favorite: app.user.favorite,
            hidden: app.user.hidden,
            is_new: is_new(app, first, now),
            color: app.user.name_color.clone(),
            used: app
                .user
                .last_launched
                .map(|then| language.relative_time(then, now, from.clock)),
            icon: icon_version(app, generations.get(app.id()).copied().unwrap_or_default()),
            is_moved: app
                .user
                .category_id
                .as_deref()
                .is_some_and(|id| !id.is_empty()),
            can_burn: is_offered(app.entry),
        }
    };
    Shown {
        apps: resolved.iter().map(card).collect(),
        pages,
        collections,
        categories,
        status: status(from, visible.len()),
        is_scanning: from.is_scanning,
        removed: library.apps.values().filter(|a| a.removed).count(),
    }
}

fn status(from: &Ingredients, visible: usize) -> String {
    let language = from.language;
    let last = from.catalog.last_scan;
    if from.is_scanning {
        let text = if visible == 0 {
            language.text("Finding your apps…")
        } else {
            language.text("Checking for changes…")
        };
        return text.to_owned();
    }
    if last == Moment::default() {
        return language.text("Not scanned yet").to_owned();
    }
    let checked = language
        .relative_time(last, from.now, from.clock)
        .to_lowercase();
    let count = i64::try_from(visible).unwrap_or(i64::MAX);
    language.count(
        count,
        "{0} apps · Checked {1}",
        "{0} apps · Checked {1}",
        &[Value::Text(&checked)],
    )
}

/// What can be searched. Hidden apps are left out; whoever hid them does not want to see them.
pub fn documents(from: &Ingredients) -> Vec<Document> {
    let mut collections: HashMap<&str, Vec<&str>> = HashMap::new();
    for collection in &from.library.collections {
        for id in &collection.app_ids {
            collections.entry(id).or_default().push(&collection.name);
        }
    }
    let document = |app: &ResolvedApp| {
        let entry = app.entry;
        let mut keywords = Vec::new();
        keywords.extend(
            entry
                .target_path
                .as_deref()
                .map(|p| file_name_without_extension(p).to_owned()),
        );
        if app.name() != entry.name {
            keywords.push(entry.name.clone());
        }
        let identity = AppIdentity {
            name: &entry.name,
            target_path: entry.target_path.as_deref(),
            arguments: entry.arguments.as_deref(),
            aumid: entry.aumid.as_deref(),
            package_family_name: entry.package_family_name.as_deref(),
        };
        keywords.extend(aliases_for(&identity).iter().map(|&a| a.to_owned()));
        // "games" still finds games when the category has an Arabic name.
        if from.language != Language::English {
            keywords.extend(Category::from_id(app.category_id()).map(|c| c.name().to_owned()));
        }
        let names = collections.get(app.id()).into_iter().flatten();
        keywords.extend(names.map(|&name| name.to_owned()));
        let usage = (query::usage(app.user, from.now) / MUCH_USED).min(1.0);
        Document {
            id: app.id().into(),
            name: app.name().into(),
            publisher: entry.publisher.clone(),
            category: Some(from.category_name(app).to_owned()),
            keywords,
            boost: usage * 0.8 + if app.user.favorite { 0.2 } else { 0.0 },
        }
    };
    from.resolve()
        .iter()
        .filter(|a| !a.user.hidden)
        .map(document)
        .collect()
}

/// What quick search offers before anything is typed: habits first, then favourites, then what is new.
pub fn suggestions(shown: &Shown, most: usize) -> Vec<usize> {
    let mut chosen = Vec::with_capacity(most);
    for key in ["frequent", "favorites", "new", "home"] {
        for &at in shown.pages.get(key).into_iter().flatten() {
            if chosen.len() == most {
                return chosen;
            }
            if !chosen.contains(&at) {
                chosen.push(at);
            }
        }
    }
    chosen
}

/// Finds apps by the name that somebody else gives them, such as WinGet.
#[derive(Debug, Default)]
pub struct Names(HashMap<String, Vec<(Option<String>, String)>>);

impl Names {
    pub fn of(catalog: &Catalog) -> Self {
        let mut names: HashMap<String, Vec<_>> = HashMap::new();
        for entry in catalog
            .entries
            .iter()
            .filter(|e| !query::is_nara(e) && !e.kind.is_helper())
        {
            let key = NameKey::of(&entry.name);
            names
                .entry(key.base)
                .or_default()
                .push((key.version, entry.id.clone()));
        }
        Self(names)
    }

    /// Whatever its version.
    pub fn find(&self, name: &str) -> Option<&str> {
        let same = self.0.get(&NameKey::of(name).base)?;
        same.first().map(|(_, id)| id.as_str())
    }

    /// Python 3.10 is not Python 3.15. A name without a version stands for all of them, so `also` can give another opinion.
    pub fn find_version(&self, name: &str, also: Option<&str>) -> Option<&str> {
        let key = NameKey::of(name);
        let fits = |version: &Option<String>| {
            !versions_conflict(key.version.as_deref(), version.as_deref())
                && !versions_conflict(also, version.as_deref())
        };
        let same = self.0.get(&key.base)?;
        same.iter()
            .find(|(version, _)| fits(version))
            .map(|(_, id)| id.as_str())
    }
}
