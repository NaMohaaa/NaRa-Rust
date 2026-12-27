use super::commands;
use crate::host::{NAME, VERSION};
use crate::view::{Card, Shown, suggestions};
use crate::windows::{self, Frame};
use crate::{actions, scanning};
use nara_core::language::{ARABIC_TABLE, Language, Value};
use nara_core::lock;
use nara_core::model::{AppEdits, SortMode, Source};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

/// What a page needs to draw itself for the first time.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Boot {
    version: String,
    is_arabic: bool,
    /// The texts of the page in Arabic. English needs none.
    texts: Option<&'static str>,
    is_first_run: bool,
    library: Shown,
    settings: super::settings::Shown,
    update: super::updates::Shown,
    uninstall: Option<crate::uninstalling::Step>,
    page: Json,
    missed: Vec<(&'static str, Json)>,
}

/// The settings of an app, as they are in the dialog "Edit details".
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    can_run_as_admin: bool,
    can_open_location: bool,
    name: Option<String>,
    original_name: String,
    category: Option<String>,
    automatic_category: String,
    has_own_icon: bool,
    target: Option<String>,
    original_target: String,
    arguments: Option<String>,
    original_arguments: Option<String>,
    folder: Option<String>,
    original_folder: Option<String>,
    always_admin: bool,
    facts: Vec<String>,
    color: Option<String>,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Icon {
    Keep,
    Original,
    /// The one from the last `pick_icon`.
    Picked,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edits {
    name: String,
    category: Option<String>,
    icon: Icon,
    target: String,
    arguments: String,
    folder: String,
    always_admin: bool,
}

#[derive(Serialize)]
pub struct Hit {
    id: String,
    /// Which parts of the name fit, as begin and length in units of UTF-16.
    parts: Vec<(usize, usize)>,
}

#[derive(Serialize)]
pub struct Quick {
    caption: String,
    apps: Vec<(Card, Vec<(usize, usize)>)>,
}

#[derive(Serialize)]
pub struct Target {
    path: String,
    exists: bool,
    /// What to call it, unless the user knows better.
    name: String,
}

const MOST_SUGGESTIONS: usize = 7;
const MOST_QUICK: usize = 30;
const MOST_RESULTS: usize = 40;

fn clean(text: &str) -> String {
    let text = text.trim().trim_matches('"');
    nara_windows::system::expand(text).unwrap_or_else(|| text.to_owned())
}

fn some(text: &str) -> Option<&str> {
    Some(text.trim()).filter(|text| !text.is_empty())
}

fn parts(hit: &nara_core::search::Hit) -> Vec<(usize, usize)> {
    hit.name_matches
        .iter()
        .map(|range| (range.start, range.length))
        .collect()
}

fn texts(language: Language) -> Option<&'static str> {
    (language == Language::Arabic).then_some(ARABIC_TABLE)
}

commands! {
    fn boot(host) -> Boot {
        // Before the rest: a lock taken within an expression is held until the end of it.
        let page = lock(&host.state).page.clone();
        let missed = host.page_is_ready();
        Boot {
            version: VERSION.to_string(),
            is_arabic: host.language == Language::Arabic,
            texts: texts(host.language),
            is_first_run: host.is_first_run,
            library: host.shown(),
            settings: super::settings::shown(host),
            update: super::updates::shown(host),
            uninstall: host.burning.current(),
            page,
            missed,
        }
    }

    fn ready(host) { windows::main_is_ready(host); }

    fn quick_ready(host) { windows::quick_is_ready(host); }

    fn quick_boot(host) -> (Option<&'static str>, super::settings::Shown) {
        (texts(host.language), super::settings::shown(host))
    }

    fn quick_close(host) { windows::hide_quick(host); }

    /// Where the user is in the window, for the next time it is made.
    fn remember(host, page: Json) { lock(&host.state).page = page; }

    fn frame(host, action: Frame) { windows::frame(host, action); }

    fn library(host) -> Shown { host.shown() }

    fn search(host, text: String) -> Vec<Hit> {
        let index = host.index();
        let hits = index.search(&text, MOST_RESULTS);
        hits.iter().map(|hit| Hit { id: hit.id.to_owned(), parts: parts(hit) }).collect()
    }

    fn quick_find(host, text: String) -> Quick {
        let mut shown = host.shown();
        let language = host.language;
        let take = |shown: &mut Shown, at: usize| shown.apps[at].clone();
        if text.trim().is_empty() {
            let chosen = suggestions(&shown, MOST_SUGGESTIONS);
            let apps: Vec<_> = chosen.into_iter().map(|at| (take(&mut shown, at), vec![])).collect();
            let caption = if apps.is_empty() { "Finding your apps…" } else { "Suggestions" };
            return Quick { caption: language.text(caption).into(), apps };
        }
        let index = host.index();
        let hits = index.search(&text, MOST_QUICK);
        let apps: Vec<_> = hits.iter().filter_map(|hit| {
            let at = shown.apps.iter().position(|app| app.id == hit.id)?;
            Some((take(&mut shown, at), parts(hit)))
        }).collect();
        let caption = if apps.is_empty() {
            language.fill("Nothing matches “{0}”", &[Value::Text(text.trim())])
        } else {
            language.count(i64::try_from(apps.len()).unwrap_or(0), "{0} result", "{0} results", &[])
        };
        Quick { caption, apps }
    }

    // ---- With one app ----

    fn launch(host, id: String, as_admin: bool) { actions::launch(host, &id, as_admin); }

    fn quick_launch(host, id: String, as_admin: bool) {
        windows::hide_quick(host);
        actions::launch(host, &id, as_admin);
    }

    fn open_location(host, id: String) { actions::open_location(host, &id); }

    fn make_shortcut(host, id: String) { actions::make_shortcut(host, &id); }

    fn details(host, id: String) -> Option<Details> {
        let language = host.language;
        let categories = host.library.categories();
        let entry = host.entry(&id)?;
        // These two look at files, so not while the library is being asked.
        let can_run_as_admin = host.launcher.can_run_as_admin(&entry);
        let can_open_location = host.launcher.can_open_location(&entry);
        host.with_app(&id, |app| {
            let (entry, user) = (app.entry, app.user);
            let automatic = categories.iter().find(|c| c.id == entry.auto_category.id());
            let mut facts = Vec::new();
            let mut fact = |label: &str, value: Option<String>| {
                if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
                    facts.push(language.fill("{0}: {1}", &[Value::Text(language.text(label)), Value::Text(&value)]));
                }
            };
            fact("Publisher", entry.publisher.clone());
            fact("Version", entry.version.clone());
            fact("Location", entry.target_path.clone().or_else(|| entry.install_location.clone()));
            let sources = Source::ALL.iter().filter(|&&source| entry.sources.has(source));
            let sources: Vec<_> = sources.map(|&source| language.text(scanning::title_of(source))).collect();
            fact("Found in", Some(sources.join(language.text(", "))));
            let times = i64::from(user.launch_count);
            fact("Opened from NaRa", (times > 0).then(|| language.count(times, "once", "{0} times", &[])));
            Details {
                can_run_as_admin,
                can_open_location,
                name: user.name.clone(),
                original_name: entry.name.clone(),
                category: user.category_id.clone(),
                automatic_category: automatic.map_or_else(|| language.text("Other").into(), |c| c.name.clone()),
                has_own_icon: user.icon_path.is_some(),
                target: user.target.clone(),
                original_target: entry.target_path.clone().unwrap_or_else(|| entry.launch.target.clone()),
                arguments: user.arguments.clone(),
                original_arguments: entry.arguments.clone(),
                folder: user.working_directory.clone(),
                original_folder: entry.working_directory.clone(),
                always_admin: user.always_admin,
                facts,
                color: user.name_color.clone(),
            }
        })
    }

    fn edit_app(host, id: String, edits: Edits) {
        let icon_path = match edits.icon {
            Icon::Original => None,
            Icon::Picked => lock(&host.state).picked_icon.as_ref().map(|(path, _)| path.clone()),
            Icon::Keep => host.with_app(&id, |app| app.user.icon_path.clone()).flatten(),
        };
        host.library.set_edits(&id, &AppEdits {
            name: Some(edits.name),
            category_id: edits.category,
            icon_path,
            target: Some(edits.target.trim().trim_matches('"').into()),
            arguments: Some(edits.arguments),
            working_directory: Some(edits.folder.trim().trim_matches('"').into()),
            always_admin: edits.always_admin,
        });
    }

    fn check_target(host, text: String) -> Target {
        let _ = host;
        let path = clean(&text);
        let is_link = nara_core::model::looks_like_uri(&path);
        let name = if is_link { "" } else { nara_core::discovery::file_name_without_extension(&path) };
        Target { exists: is_link || std::path::Path::new(&path).is_file(), name: name.into(), path }
    }

    fn add_app(host, name: String, target: String, arguments: String, folder: String) {
        let folder = clean(&folder);
        actions::add_manual(host, name.trim(), &clean(&target), some(&arguments), some(&folder));
    }

    // ---- With several ----

    fn set_favorite(host, ids: Vec<String>, on: bool) {
        for id in &ids {
            host.library.set_favorite(id, on);
        }
    }

    fn set_hidden(host, ids: Vec<String>, hidden: bool) { actions::set_hidden(host, &ids, hidden); }

    fn remove_apps(host, ids: Vec<String>) { actions::remove(host, &ids); }

    fn restore_app(host, id: String) { host.library.set_removed(&id, false); }

    fn set_color(host, ids: Vec<String>, color: Option<String>) {
        let ids: Vec<_> = ids.iter().map(String::as_str).collect();
        host.library.set_name_color(&ids, color.as_deref());
    }

    /// `says` is for moves with the mouse, which end out of sight.
    fn set_category(host, ids: Vec<String>, category: Option<String>, says: bool) {
        let refs: Vec<_> = ids.iter().map(String::as_str).collect();
        host.library.set_category(&refs, category.as_deref());
        let categories = host.library.categories();
        let name = categories.iter().find(|c| Some(&c.id) == category.as_ref()).map(|c| c.name.clone());
        if let Some(name) = name.filter(|_| says) {
            say_where(host, &ids, &name);
        }
    }

    /// The order the user gave the apps of a page.
    fn set_order(host, page: String, ids: Vec<String>) {
        match page.split_once(':') {
            Some(("collection", id)) => host.library.set_collection_order(id, &ids),
            _ if page == "favorites" => host.library.set_favorite_order(&ids),
            _ => {
                let (before, sort) = (host.library.data().custom_order.clone(), host.settings.current().sort);
                host.library.set_custom_order(&ids);
                if sort == SortMode::Custom {
                    return;
                }
                host.settings.update(|s| s.sort = SortMode::Custom);
                let text = host.language.text("Now using your own order.");
                host.offer(crate::notices::Kind::Info, text, host.language.text("Undo"), move |host| {
                    // First without any: an earlier order says nothing about apps that it did not have, and they would keep their place.
                    host.library.set_custom_order(&[]);
                    host.library.set_custom_order(&before);
                    host.settings.update(|s| s.sort = sort);
                });
            }
        }
    }

    // ---- Collections and categories ----

    /// Returns its id.
    fn save_collection(host, id: Option<String>, name: String, glyph: String, color: String, apps: Vec<String>) -> String {
        if let Some(id) = id {
            host.library.update_collection(&id, &name, &glyph, &color);
            return id;
        }
        let made = host.library.create_collection(&name, some(&glyph), some(&color));
        if !apps.is_empty() {
            host.library.add_to_collection(&made.id, &apps);
        }
        made.id
    }

    fn delete_collection(host, id: String) { host.library.delete_collection(&id); }

    fn move_collection(host, id: String, down: bool) {
        let library = host.library.data();
        if let Some(at) = library.collections.iter().position(|c| c.id == id) {
            host.library.move_collection(&id, if down { at + 1 } else { at.saturating_sub(1) });
        }
    }

    fn set_in_collection(host, id: String, ids: Vec<String>, on: bool, says: bool) {
        if on {
            host.library.add_to_collection(&id, &ids);
        } else {
            host.library.remove_from_collection(&id, &ids);
        }
        let library = host.library.data();
        if let Some(collection) = library.collections.iter().find(|c| c.id == id && says) {
            say_where(host, &ids, &collection.name);
        }
    }

    fn say_favorites(host, ids: Vec<String>) { say_where(host, &ids, host.language.text("Favorites")); }

    fn save_category(host, id: Option<String>, name: String, glyph: Option<String>, apps: Vec<String>) -> String {
        if let Some(id) = id {
            host.library.rename_category(&id, &name, glyph.as_deref().unwrap_or_default());
            return id;
        }
        let made = host.library.create_category(&name, glyph.as_deref());
        if !apps.is_empty() {
            let apps: Vec<_> = apps.iter().map(String::as_str).collect();
            host.library.set_category(&apps, Some(&made.id));
        }
        made.id
    }

    fn delete_category(host, id: String) { host.library.delete_category(&id); }

    /// In which collections all of these apps are.
    fn collections_of(host, ids: Vec<String>) -> Vec<String> {
        let library = host.library.data();
        let has_all = |apps: &[String]| ids.iter().all(|id| apps.contains(id));
        library.collections.iter().filter(|c| has_all(&c.app_ids)).map(|c| c.id.clone()).collect()
    }

    // ---- The rest ----

    fn rescan(host) { scanning::rescan(host, true); }

    fn notice_action(host, id: u64) { host.act_on_notice(id); }

    fn open_link(host, address: String) { actions::open_link(host, &address); }

    fn quit(host) { host.ask_to_quit(false); }

    /// After the question whether apps may stay half installed.
    fn quit_anyway(host, starts_again: bool) { host.quit(starts_again); }

    fn restart(host) { host.ask_to_quit(true); }

    fn about(host) -> String {
        let _ = host;
        format!("{NAME} {VERSION}")
    }
}

fn say_where(host: &std::sync::Arc<crate::host::Host>, ids: &[String], place: &str) {
    let language = host.language;
    let text = match ids {
        [] => return,
        [one] => scanning::pair(host, "{0} is now in {1}.", &host.name_of(one), place),
        _ => {
            let count = i64::try_from(ids.len()).unwrap_or(i64::MAX);
            let text = "{0} apps are now in {1}.";
            language.count(count, text, text, &[Value::Text(place)])
        }
    };
    host.succeed(text);
}
