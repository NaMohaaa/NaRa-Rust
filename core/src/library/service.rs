use super::reconcile::reconcile;
use super::rules::{
    self, hex_color, is_known_category, is_pristine, is_shown_favorite, referenced_ids, reorder,
    unique, visible,
};
use crate::chars::{is_blank, same_ignoring_case};
use crate::language::Language;
use crate::log;
use crate::model::{
    AppCollection, AppEdits, AppEntry, AppUserData, ArchivedShortcut, Category, CategoryInfo,
    LibraryData, ManualApp, Moment,
};
use crate::storage::{Document, new_id};
use crate::sync::{Listeners, Shared, lock};
use std::cmp::Reverse;
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// library.json in memory. The data is replaced as a whole with every change, so nobody waits to read it.
pub struct LibraryService {
    file: Document<LibraryData>,
    data: Shared<LibraryData>,
    changing: Mutex<Changing>,
    listeners: Listeners<LibraryData>,
    language: Language,
}

#[derive(Default)]
struct Changing {
    /// What the listeners do not know yet.
    unannounced: VecDeque<Arc<LibraryData>>,
    is_announcing: bool,
    slots: FavoriteSlots,
}

impl LibraryService {
    pub fn open(path: PathBuf, language: Language) -> Self {
        let (file, found) = Document::open(path, LibraryData::CURRENT_SCHEMA, |reader, root| {
            reader.library(root)
        });
        Self {
            file,
            data: Shared::new(found.map(rules::sanitize).unwrap_or_default()),
            changing: Mutex::default(),
            listeners: Listeners::new("library"),
            language,
        }
    }

    pub fn data(&self) -> Arc<LibraryData> {
        self.data.get()
    }

    pub fn language(&self) -> Language {
        self.language
    }

    /// Called once for every change, in their order, before the method that changed something returns. Only when two threads
    /// change something at the same moment, one of them may call for both.
    pub fn on_change(&self, listener: impl Fn(&Arc<LibraryData>) + Send + Sync + 'static) {
        self.listeners.add(listener);
    }

    /// Finds the apps again whose id changed, and notes down the names and keys of those that the user touched.
    pub fn reconcile(&self, entries: &[AppEntry]) {
        self.change(|d| reconcile(d, entries));
    }

    // ---- Apps ----

    pub fn set_favorite(&self, app_id: &str, favorite: bool) {
        self.edit(&[app_id], |u| u.favorite = favorite);
    }

    /// Of those that are favourites. It may be about a part of them.
    pub fn set_favorite_order(&self, app_ids: &[String]) {
        self.change(|d| d.favorite_order = reorder_members(&d.favorite_order, app_ids));
    }

    pub fn set_hidden(&self, app_id: &str, hidden: bool) {
        self.edit(&[app_id], |u| u.hidden = hidden);
    }

    pub fn set_removed(&self, app_id: &str, removed: bool) {
        self.edit(&[app_id], |u| u.removed = removed);
    }

    pub fn set_edits(&self, app_id: &str, edits: &AppEdits) {
        let part = |text: &Option<String>| text.as_deref().and_then(visible);
        self.change_with_slots(|d, slots| {
            let category = edits
                .category_id
                .clone()
                .filter(|id| is_known_category(id, &d.custom_categories));
            edit_apps(d, slots, &[app_id], |u| {
                // Saving the dialog without touching the name that was found must not freeze it.
                u.name = part(&edits.name).filter(|name| Some(name) != u.last_known_name.as_ref());
                u.category_id.clone_from(&category);
                u.icon_path = part(&edits.icon_path);
                u.target = part(&edits.target);
                u.arguments = part(&edits.arguments);
                u.working_directory = part(&edits.working_directory);
                u.always_admin = edits.always_admin;
            });
        });
    }

    /// `None` is the colour of the theme.
    pub fn set_name_color(&self, app_ids: &[&str], color: Option<&str>) {
        let color = color.and_then(hex_color);
        self.edit(app_ids, |u| u.name_color.clone_from(&color));
    }

    /// `None` is the category that NaRa finds itself.
    pub fn set_category(&self, app_ids: &[&str], category_id: Option<&str>) {
        let category = category_id.filter(|id| !is_blank(Some(id)));
        self.change_with_slots(|d, slots| match category {
            Some(id) if !is_known_category(id, &d.custom_categories) => {
                log::warn(format_args!("Ignored unknown category {id}"))
            }
            _ => edit_apps(d, slots, app_ids, |u| {
                u.category_id = category.map(String::from)
            }),
        });
    }

    /// An empty one forgets the order of the user. Otherwise it may be about a part of the apps.
    pub fn set_custom_order(&self, app_ids: &[String]) {
        let wanted = unique(app_ids);
        self.change(|d| {
            d.custom_order = if wanted.is_empty() {
                Vec::new()
            } else {
                reorder(&d.custom_order, &wanted)
            };
        });
    }

    pub fn record_launch(&self, app_id: &str, when: Moment) {
        self.edit(&[app_id], |u| {
            // The C# version reads no larger number.
            u.launch_count = (u.launch_count + 1).min(i32::MAX as u32);
            u.last_launched = u.last_launched.filter(|&last| last > when).or(Some(when));
            u.recent_launches.push(when);
            u.recent_launches.sort_by_key(|&at| Reverse(at));
            u.recent_launches.truncate(rules::MOST_RECENT_LAUNCHES);
        });
    }

    pub fn clear_history(&self) {
        self.change_with_slots(|d, slots| {
            let all: Vec<_> = d.apps.keys().cloned().collect();
            edit_apps(d, slots, &all, |u| {
                u.launch_count = 0;
                u.last_launched = None;
                u.recent_launches.clear();
            });
        });
    }

    // ---- Collections ----

    /// What is missing or cannot be used gets the default.
    pub fn create_collection(
        &self,
        name: &str,
        glyph: Option<&str>,
        color: Option<&str>,
    ) -> AppCollection {
        let created = rules::collection(AppCollection {
            id: format!("col_{}", new_id()),
            name: visible(name).unwrap_or_else(|| self.language.text("New collection").into()),
            glyph: glyph.unwrap_or_default().into(),
            color: color.unwrap_or_default().into(),
            app_ids: Vec::new(),
        });
        self.change(|d| d.collections.push(created.clone()));
        created
    }

    /// What is blank or cannot be used stays as it was.
    pub fn update_collection(&self, id: &str, name: &str, glyph: &str, color: &str) {
        self.edit_collection(id, |c| {
            replace(&mut c.name, visible(name));
            replace(&mut c.glyph, visible(glyph));
            replace(&mut c.color, hex_color(color));
        });
    }

    pub fn delete_collection(&self, id: &str) {
        self.change(|d| d.collections.retain(|c| c.id != id));
    }

    pub fn move_collection(&self, id: &str, new_index: usize) {
        self.change(|d| {
            if let Some(from) = d.collections.iter().position(|c| c.id == id) {
                let moved = d.collections.remove(from);
                d.collections
                    .insert(new_index.min(d.collections.len()), moved);
            }
        });
    }

    pub fn add_to_collection(&self, id: &str, app_ids: &[String]) {
        self.edit_collection(id, |c| {
            let known: HashSet<_> = c.app_ids.iter().cloned().collect();
            c.app_ids
                .extend(unique(app_ids).into_iter().filter(|id| !known.contains(id)));
        });
    }

    pub fn remove_from_collection(&self, id: &str, app_ids: &[String]) {
        let gone: HashSet<_> = app_ids.iter().collect();
        self.edit_collection(id, |c| c.app_ids.retain(|id| !gone.contains(id)));
    }

    pub fn set_collection_order(&self, id: &str, app_ids: &[String]) {
        self.edit_collection(id, |c| c.app_ids = reorder_members(&c.app_ids, app_ids));
    }

    // ---- Categories ----

    /// The ones of NaRa, then those of the user.
    pub fn categories(&self) -> Vec<CategoryInfo> {
        self.all_categories(&self.data())
    }

    /// The one that has this name already, if there is one.
    pub fn create_category(&self, name: &str, glyph: Option<&str>) -> CategoryInfo {
        let wanted = visible(name).unwrap_or_else(|| self.language.text("New category").into());
        self.change(|d| {
            self.find_category(d, &wanted).unwrap_or_else(|| {
                let created = CategoryInfo {
                    id: format!("cat_{}", new_id()),
                    name: wanted,
                    glyph: glyph
                        .and_then(visible)
                        .unwrap_or_else(|| rules::CATEGORY_GLYPH.into()),
                    built_in: false,
                };
                d.custom_categories.push(created.clone());
                created
            })
        })
    }

    /// One of the user's own. What is blank stays as it was, and so does the name if another category has it.
    pub fn rename_category(&self, id: &str, name: &str, glyph: &str) {
        self.change(|d| {
            let name = visible(name).filter(|name| {
                let is_free = self
                    .find_category(d, name)
                    .is_none_or(|other| other.id == id);
                if !is_free {
                    log::warn(format_args!("There already is a category named {name}"));
                }
                is_free
            });
            if let Some(category) = d.custom_categories.iter_mut().find(|c| c.id == id) {
                replace(&mut category.name, name);
                replace(&mut category.glyph, visible(glyph));
            }
        });
    }

    /// Its apps go back to the category that NaRa finds. The ones of NaRa cannot be deleted.
    pub fn delete_category(&self, id: &str) {
        self.change_with_slots(|d, slots| {
            let count = d.custom_categories.len();
            d.custom_categories.retain(|c| c.id != id);
            if d.custom_categories.len() < count {
                let is_in_it = |user: &AppUserData| user.category_id.as_deref() == Some(id);
                let apps: Vec<_> = d
                    .apps
                    .iter()
                    .filter(|(_, user)| is_in_it(user))
                    .map(|(id, _)| id.clone())
                    .collect();
                edit_apps(d, slots, &apps, |u| u.category_id = None);
            }
        });
    }

    /// One of NaRa goes by its name in every language, or there would be two of them after the language was changed.
    fn find_category(&self, d: &LibraryData, name: &str) -> Option<CategoryInfo> {
        let is_built_in = |id: &str| {
            Category::from_id(id).is_some_and(|c| {
                let names = [Language::English, Language::Arabic].map(|l| l.text(c.name()));
                names.iter().any(|n| same_ignoring_case(n, name))
            })
        };
        let mut all = self.all_categories(d).into_iter();
        all.find(|c| same_ignoring_case(&c.name, name) || is_built_in(&c.id))
    }

    fn all_categories(&self, d: &LibraryData) -> Vec<CategoryInfo> {
        let built_in = Category::ALL.map(|c| CategoryInfo {
            name: self.language.text(c.name()).into(),
            ..c.into()
        });
        built_in
            .into_iter()
            .chain(d.custom_categories.iter().cloned())
            .collect()
    }

    // ---- Apps that the user added, and shortcuts ----

    /// `None` when there is nothing to start. A blank name becomes the one of the file.
    pub fn add_manual(
        &self,
        name: &str,
        target: &str,
        arguments: Option<&str>,
        working_directory: Option<&str>,
    ) -> Option<ManualApp> {
        if is_blank(Some(target)) {
            return None;
        }
        let app = rules::manual_app(ManualApp {
            id: format!("man_{}", new_id()),
            name: name.into(),
            target: target.into(),
            arguments: arguments.map(String::from),
            working_directory: working_directory.map(String::from),
            added_at: Moment::now(),
        });
        self.change(|d| d.manual_apps.push(app.clone()));
        Some(app)
    }

    /// Changes it, or brings it back if it was removed: this is how "Undo" works. Without a target nothing happens.
    pub fn update_manual(&self, mut app: ManualApp) {
        if is_blank(Some(&app.target)) {
            return;
        }
        self.change(
            |d| match d.manual_apps.iter_mut().find(|m| m.id == app.id) {
                Some(old) => {
                    if visible(&app.name).is_none() {
                        app.name.clone_from(&old.name);
                    }
                    *old = rules::manual_app(app);
                }
                None => d.manual_apps.push(rules::manual_app(app)),
            },
        );
    }

    /// Its id is never used again, so everything that belongs to it goes as well.
    pub fn remove_manual(&self, id: &str) {
        self.change(|d| {
            let count = d.manual_apps.len();
            d.manual_apps.retain(|m| m.id != id);
            if d.manual_apps.len() < count {
                d.apps.shift_remove(id);
                let in_collections = d.collections.iter_mut().map(|c| &mut c.app_ids);
                for ids in in_collections.chain([&mut d.favorite_order, &mut d.custom_order]) {
                    ids.retain(|i| i != id);
                }
            }
        });
    }

    pub fn set_archived_shortcuts(&self, shortcuts: Vec<ArchivedShortcut>) {
        self.change(|d| d.archived_shortcuts = rules::archived(shortcuts));
    }

    // ---- The whole file ----

    /// Everybody is told, even if it is the same data.
    pub fn replace(&self, data: LibraryData) {
        let data = rules::sanitize(data);
        self.commit(&mut lock(&self.changing), data);
        self.announce();
    }

    pub fn flush(&self) {
        self.file.flush();
    }

    /// Writes what is not on the disk yet, and from now on everything at once.
    pub fn close(&self) {
        self.file.close();
    }

    // ---- How it changes ----

    /// Nothing is saved or announced when `change` changes nothing.
    fn change<R>(&self, change: impl FnOnce(&mut LibraryData) -> R) -> R {
        self.change_with_slots(|d, _| change(d))
    }

    fn change_with_slots<R>(
        &self,
        change: impl FnOnce(&mut LibraryData, &mut FavoriteSlots) -> R,
    ) -> R {
        let result = {
            let mut changing = lock(&self.changing);
            let before = self.data.get();
            let mut after = LibraryData::clone(&before);
            let result = change(&mut after, &mut changing.slots);
            if after == *before {
                return result;
            }
            self.commit(&mut changing, after);
            result
        };
        self.announce();
        result
    }

    fn commit(&self, changing: &mut Changing, data: LibraryData) {
        let data = Arc::new(data);
        self.data.set(Arc::clone(&data));
        self.file.save(Arc::clone(&data));
        changing.unannounced.push_back(data);
    }

    /// Listeners may change something themselves or wait for another thread. One thread at a time empties the queue: that keeps
    /// the order, and nobody waits for the listeners of somebody else.
    fn announce(&self) {
        loop {
            let data = {
                let mut changing = lock(&self.changing);
                if changing.is_announcing {
                    return;
                }
                let Some(data) = changing.unannounced.pop_front() else {
                    return;
                };
                changing.is_announcing = true;
                data
            };
            self.listeners.tell(|| Arc::clone(&data));
            lock(&self.changing).is_announcing = false;
        }
    }

    fn edit(&self, app_ids: &[&str], change: impl Fn(&mut AppUserData)) {
        self.change_with_slots(|d, slots| edit_apps(d, slots, app_ids, change));
    }

    fn edit_collection(&self, id: &str, change: impl FnOnce(&mut AppCollection)) {
        self.change(|d| {
            if let Some(collection) = d.collections.iter_mut().find(|c| c.id == id) {
                change(collection);
            }
        });
    }
}

fn replace(old: &mut String, new: Option<String>) {
    if let Some(new) = new {
        *old = new;
    }
}

/// The new order of a list, which can neither add anything to it nor take anything away.
fn reorder_members(current: &[String], wanted: &[String]) -> Vec<String> {
    let members: HashSet<_> = current.iter().collect();
    let mut wanted = unique(wanted);
    wanted.retain(|id| members.contains(id));
    reorder(current, &wanted)
}

/// Keeps the order of the favourites equal to those that are neither hidden nor removed.
fn edit_apps<S: AsRef<str>>(
    d: &mut LibraryData,
    slots: &mut FavoriteSlots,
    ids: &[S],
    change: impl Fn(&mut AppUserData),
) {
    let referenced: HashSet<String> = referenced_ids(d).into_iter().map(String::from).collect();
    let mut gone = HashSet::new();
    for id in unique(ids) {
        let before = d.get(&id).clone();
        let mut after = before.clone();
        change(&mut after);
        if after == before {
            continue;
        }

        let (was_shown, is_shown) = (is_shown_favorite(&before), is_shown_favorite(&after));
        let favorites = &mut d.favorite_order;
        if was_shown && !is_shown {
            slots.remember(favorites, &id, after.favorite);
            favorites.retain(|f| *f != id);
        } else if is_shown && !was_shown && !favorites.contains(&id) {
            let slot = if before.favorite {
                slots.find(favorites, &id)
            } else {
                None
            };
            favorites.insert(slot.unwrap_or(favorites.len()), id.clone());
        }

        // The keys of an app in a collection are still needed to find it again.
        if is_pristine(&after) && (after.keys.is_empty() || !referenced.contains(&id)) {
            gone.insert(id);
        } else {
            d.apps.insert(id, after);
        }
    }
    // One by one, each of them would move all that follow.
    if !gone.is_empty() {
        d.apps.retain(|id, _| !gone.contains(id));
    }
}

/// Where favourites were before they were hidden, so that "Undo" puts them back in their place. Not worth writing to the disk:
/// after a restart they come back at the end.
#[derive(Default)]
struct FavoriteSlots(Vec<String>);

impl FavoriteSlots {
    /// Hiding several apps after each other must remember one order with all of them. A new order in between starts again.
    fn remember(&mut self, favorites: &[String], id: &str, is_still_favorite: bool) {
        let mut known = favorites.iter().peekable();
        for slot in &self.0 {
            known.next_if(|favorite| *favorite == slot);
        }
        if known.peek().is_some() {
            self.0 = favorites.to_vec();
        }
        if !is_still_favorite {
            self.0.retain(|slot| slot != id);
        }
    }

    /// Before the first of those that followed it and are still there.
    fn find(&self, favorites: &[String], id: &str) -> Option<usize> {
        let mut slots = self.0.iter();
        slots.find(|slot| *slot == id)?;
        slots.find_map(|follower| favorites.iter().position(|f| f == follower))
    }
}
