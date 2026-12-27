//! library.json: what the user decided, and which apps are shown because of it.

#![allow(clippy::unwrap_used)]

mod data;

use data::{TestData, at, beside, entry, eventually, json, texts};
use nara_core::language::Language;
use nara_core::library::{LibraryService, query};
use nara_core::model::*;
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

struct Test {
    library: Arc<LibraryService>,
    changes: Arc<AtomicUsize>,
    data: TestData,
}

impl Test {
    fn new() -> Self {
        let data = TestData::new();
        let library = Arc::new(data.library());
        let changes = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&changes);
        library.on_change(move |_| {
            counted.fetch_add(1, SeqCst);
        });
        Self {
            library,
            changes,
            data,
        }
    }

    fn with_favorites(ids: &[&str]) -> Self {
        let t = Self::new();
        ids.iter().for_each(|id| t.library.set_favorite(id, true));
        t
    }

    fn reopen(&self) -> LibraryService {
        self.library.flush();
        self.data.library()
    }

    /// Since the last time somebody asked.
    fn changes(&self) -> usize {
        self.changes.swap(0, SeqCst)
    }

    fn user(&self, id: &str) -> AppUserData {
        self.library.data().get(id).clone()
    }

    fn favorites(&self) -> Vec<String> {
        self.library.data().favorite_order.clone()
    }
}

fn app_ids(library: &LibraryService) -> Vec<String> {
    let mut ids: Vec<_> = library.data().apps.keys().cloned().collect();
    ids.sort();
    ids
}

// ---- Favourites, hiding, removing ----

#[test]
fn favorites_are_appended_and_survive_a_restart() {
    let t = Test::with_favorites(&["b", "a", "c"]);
    t.library.set_favorite("a", true);
    assert_eq!(t.favorites(), ["b", "a", "c"]);
    assert_eq!(t.changes(), 3);
    let again = t.reopen().data();
    assert_eq!(again.favorite_order, ["b", "a", "c"]);
    assert!(again.get("a").favorite);
}

#[test]
fn a_name_color_survives_a_restart_and_editing_the_details_until_it_is_taken_back() {
    let t = Test::new();
    t.library.set_name_color(&["a", "b"], Some("#e86aa6"));
    t.library.set_edits("a", &AppEdits::default());
    assert_eq!(
        t.reopen().data().get("a").name_color.as_deref(),
        Some("#E86AA6")
    );
    t.library.set_name_color(&["a"], None);
    t.library.set_name_color(&["b"], Some("pink"));
    assert!(t.library.data().apps.is_empty());
}

#[test]
fn removing_a_favorite_and_adding_it_again_puts_it_last() {
    let t = Test::with_favorites(&["a", "b"]);
    t.library.set_favorite("a", false);
    assert!(!t.library.data().apps.contains_key("a"));
    t.library.set_favorite("a", true);
    assert_eq!(t.favorites(), ["b", "a"]);
}

#[test]
fn hiding_or_removing_takes_a_favorite_out_of_the_order_and_undo_puts_it_back_in_place() {
    for set in [LibraryService::set_removed, LibraryService::set_hidden] {
        let t = Test::with_favorites(&["a", "b", "c", "d"]);
        set(&t.library, "b", true);
        set(&t.library, "c", true);
        assert_eq!(t.favorites(), ["a", "d"]);
        assert!(t.user("b").favorite);

        set(&t.library, "b", false);
        set(&t.library, "c", false);
        assert_eq!(t.favorites(), ["a", "b", "c", "d"]);
    }
}

#[test]
fn a_hidden_favorite_returns_after_a_restart() {
    let t = Test::with_favorites(&["a", "b"]);
    t.library.set_hidden("a", true);
    let again = t.reopen();
    assert_eq!(again.data().favorite_order, ["b"]);
    again.set_hidden("a", false);
    assert_eq!(again.data().favorite_order, ["b", "a"]);
}

#[test]
fn an_app_that_is_both_hidden_and_removed_returns_only_when_it_is_neither() {
    let t = Test::with_favorites(&["a"]);
    t.library.set_hidden("a", true);
    t.library.set_removed("a", true);
    t.library.set_hidden("a", false);
    assert!(t.favorites().is_empty());
    t.library.set_removed("a", false);
    assert_eq!(t.favorites(), ["a"]);
}

#[test]
fn reordering_favorites_keeps_the_ones_the_view_did_not_mention() {
    let t = Test::with_favorites(&["a", "gone", "b", "c"]);
    t.library
        .set_favorite_order(&texts(&["c", "a", "a", "stranger", "b"]));
    assert_eq!(t.favorites(), ["c", "gone", "a", "b"]);
    assert!(!t.user("stranger").favorite);
}

// ---- Data rules ----

#[test]
fn untouched_apps_have_the_default() {
    let t = Test::new();
    assert_eq!(t.user("nobody"), AppUserData::default());
    t.library.set_hidden("a", true);
    t.library.set_hidden("a", false);
    assert!(t.library.data().apps.is_empty());
}

#[test]
fn doing_nothing_tells_nothing() {
    let t = Test::new();
    let l = &t.library;
    l.set_favorite("a", false);
    l.set_hidden("a", false);
    l.set_edits("a", &AppEdits::default());
    l.set_category(&["a"], None);
    l.set_custom_order(&[]);
    l.clear_history();
    l.delete_collection("col_x");
    l.delete_category("cat_x");
    l.remove_manual("man_x");
    l.add_to_collection("col_x", &texts(&["a"]));
    l.set_archived_shortcuts(vec![]);
    l.reconcile(&[entry("a", "A", &["exe:a"])]);
    assert_eq!(t.changes(), 0);
}

#[test]
fn edits_are_trimmed_and_blanks_mean_what_was_found() {
    let t = Test::new();
    let text = |t: &str| Some(t.to_string());
    t.library.set_edits(
        "a",
        &AppEdits {
            name: text("  My App "),
            category_id: text("games"),
            icon_path: text(" "),
            target: text(""),
            arguments: None,
            working_directory: text(r" C:\x "),
            always_admin: true,
        },
    );
    let expected = AppUserData {
        name: text("My App"),
        category_id: text("games"),
        working_directory: text(r"C:\x"),
        always_admin: true,
        ..AppUserData::default()
    };
    assert_eq!(t.user("a"), expected);
    t.library.set_edits(
        "a",
        &AppEdits {
            name: text(" \u{200B} "),
            category_id: text(""),
            icon_path: text(""),
            target: text(""),
            arguments: text(""),
            working_directory: text(""),
            always_admin: false,
        },
    );
    assert!(t.library.data().apps.is_empty());
}

#[test]
fn saving_the_name_that_was_found_does_not_freeze_it() {
    let t = Test::with_favorites(&["a"]);
    t.library
        .reconcile(&[entry("a", "Blender 5.0", &["exe:a"])]);
    let edits = AppEdits {
        name: Some("Blender 5.0 ".into()),
        ..AppEdits::default()
    };
    t.library.set_edits("a", &edits);
    assert_eq!(t.user("a").name, None);
}

#[test]
fn launches_are_counted_newest_first_and_capped() {
    let t = Test::new();
    let hour = |i: i64| {
        at(&format!(
            "2026-01-{:02}T{:02}:00:00+00:00",
            2 + i / 24,
            i % 24
        ))
    };
    (0..70).for_each(|i| t.library.record_launch("a", hour(i)));
    t.library
        .record_launch("a", at("2026-01-01T19:00:00+00:00")); // a clock that was set back
    let user = t.user("a");
    assert_eq!(user.launch_count, 71);
    assert_eq!(user.last_launched, Some(hour(69)));
    assert_eq!(user.recent_launches.len(), 60);
    assert_eq!(
        (user.recent_launches[0], user.recent_launches[59]),
        (hour(69), hour(10))
    );
}

#[test]
fn clearing_the_history_keeps_decisions_and_drops_the_rest() {
    let t = Test::new();
    t.library.record_launch("a", Moment::now());
    t.library.set_favorite("b", true);
    t.library.record_launch("b", Moment::now());
    t.library.clear_history();
    assert_eq!(app_ids(&t.library), ["b"]);
    let b = t.user("b");
    assert_eq!(
        (b.launch_count, b.last_launched, b.favorite),
        (0, None, true)
    );
}

#[test]
fn custom_order_of_a_filtered_view_leaves_the_others_in_place() {
    let t = Test::new();
    for (given, expected) in [
        (
            vec!["a", "b", "b", "c", "d", "e"],
            vec!["a", "b", "c", "d", "e"],
        ),
        (vec!["d", "b"], vec!["a", "d", "c", "b", "e"]),
        (
            vec!["new", "a", "d", "c", "b", "e"],
            vec!["new", "a", "d", "c", "b", "e"],
        ),
        (vec![], vec![]),
    ] {
        t.library.set_custom_order(&texts(&given));
        assert_eq!(t.library.data().custom_order, expected);
    }
}

// ---- Collections ----

#[test]
fn collections_can_be_created_changed_moved_and_deleted() {
    let t = Test::new();
    let l = &t.library;
    let look = |c: &AppCollection| (c.name.clone(), c.glyph.clone(), c.color.clone());
    let looks = |name: &str, glyph: &str, color: &str| (name.into(), glyph.into(), color.into());
    let a = l.create_collection("  Work ", Some("\u{E001}"), Some("#ff0000"));
    let b = l.create_collection("Work", None, None);
    let c = l.create_collection("   ", None, None);
    assert!(a.id.starts_with("col_") && a.id.len() == 16 && a.id != b.id);
    assert_eq!(look(&a), looks("Work", "\u{E001}", "#FF0000"));
    assert_eq!(look(&b), looks("Work", "\u{E8B7}", "#7C8CFF"));
    assert_eq!(c.name, "New collection");

    l.update_collection(&a.id, " ", "\u{E002}", "nonsense");
    assert_eq!(
        look(&l.data().collections[0]),
        looks("Work", "\u{E002}", "#FF0000")
    );

    let ids = |l: &LibraryService| {
        l.data()
            .collections
            .iter()
            .map(|c| c.id.clone())
            .collect::<Vec<_>>()
    };
    l.move_collection(&a.id, 99);
    assert_eq!(ids(l), [&*b.id, &c.id, &a.id]);
    l.move_collection(&a.id, 0);
    assert_eq!(ids(l), [&*a.id, &b.id, &c.id]);

    l.delete_collection(&b.id);
    assert_eq!(ids(&t.reopen()), [a.id, c.id]);
}

#[test]
fn collection_members_are_unique_and_can_be_reordered_partially() {
    let t = Test::new();
    let id = t.library.create_collection("Tools", None, None).id;
    let members = || t.library.data().collections[0].app_ids.clone();
    t.library.add_to_collection(&id, &texts(&["a", "b", "a"]));
    t.library.add_to_collection(&id, &texts(&["b", "c", " "]));
    assert_eq!(members(), ["a", "b", "c"]);
    t.library
        .set_collection_order(&id, &texts(&["c", "stranger", "a"]));
    assert_eq!(members(), ["c", "b", "a"]);
    t.library
        .remove_from_collection(&id, &texts(&["b", "nobody"]));
    assert_eq!(members(), ["c", "a"]);
}

// ---- Categories ----

#[test]
fn category_names_are_unique_ignoring_case() {
    let t = Test::new();
    let mine = t.library.create_category(" 3D Printing ", None);
    assert!(mine.id.starts_with("cat_") && !mine.built_in);
    assert_eq!(t.library.create_category("3d PRINTING", None), mine);
    assert_eq!(t.library.create_category("games", None).id, "games");
    assert_eq!(t.changes(), 1);
    assert_eq!(t.library.categories().len(), Category::ALL.len() + 1);
    assert_eq!(t.library.categories().last(), Some(&mine));
    assert_eq!(t.reopen().categories().last(), Some(&mine));
}

#[test]
fn a_category_of_nara_goes_by_its_name_in_every_language() {
    let t = Test::new();
    let arabic = LibraryService::open(t.data.folder.join("other.json"), Language::Arabic);
    let games = Language::Arabic.text("Games");
    assert_ne!(games, "Games");
    assert_eq!(arabic.categories()[0].name, games);
    for library in [&arabic, &*t.library] {
        assert_eq!(library.create_category("GAMES", None).id, "games");
        assert_eq!(library.create_category(games, None).id, "games");
    }
    assert_eq!(
        arabic.create_collection("", None, None).name,
        Language::Arabic.text("New collection")
    );
}

#[test]
fn renaming_a_category_cannot_create_a_duplicate_or_touch_a_built_in_one() {
    let t = Test::new();
    let l = &t.library;
    let a = l.create_category("A", None);
    let b = l.create_category("B", None);
    let nth = |back: usize| l.categories().into_iter().nth_back(back).unwrap();
    l.rename_category(&b.id, "a", "\u{E001}");
    assert_eq!((nth(0).name, nth(0).glyph), ("B".into(), "\u{E001}".into()));
    l.rename_category(&a.id, "a", &a.glyph);
    assert_eq!(nth(1).name, "a");
    l.rename_category("games", "Spiele", "x");
    assert_eq!(l.categories()[0].name, "Games");
}

#[test]
fn deleting_a_category_sends_its_apps_back_to_automatic() {
    let t = Test::new();
    let l = &t.library;
    let mine = l.create_category("Mine", None);
    l.set_category(&["a", "b", "c"], Some(&mine.id));
    l.set_favorite("b", true);
    l.set_category(&["c"], Some("media"));
    t.changes();
    l.delete_category(&mine.id);
    assert_eq!(t.changes(), 1);
    assert_eq!(app_ids(l), ["b", "c"]);
    assert_eq!(t.user("b").category_id, None);
    assert_eq!(t.user("c").category_id.as_deref(), Some("media"));
    l.delete_category("games");
    assert_eq!(l.categories(), Category::ALL.map(CategoryInfo::from));
    l.set_category(&["a"], Some(&mine.id)); // it is no longer there
    assert_eq!(t.user("a").category_id, None);
}

// ---- Apps that the user added, and shortcuts ----

#[test]
fn manual_apps_get_a_usable_name_and_leave_nothing_behind() {
    let t = Test::new();
    let l = &t.library;
    let a = l
        .add_manual("  ", r" C:\Tools\My Tool.exe ", Some(" "), None)
        .unwrap();
    assert!(a.id.starts_with("man_"));
    assert_eq!(
        (&*a.name, &*a.target, &a.arguments),
        ("My Tool", r"C:\Tools\My Tool.exe", &None)
    );
    assert_eq!(
        l.add_manual("", "steam://rungameid/10", None, None)
            .unwrap()
            .name,
        "steam://rungameid/10"
    );
    assert_eq!(l.add_manual("", r"D:\", None, None).unwrap().name, r"D:\");
    assert_eq!(l.add_manual("x", " ", None, None), None);

    l.update_manual(ManualApp {
        name: " ".into(),
        arguments: Some("-fast".into()),
        ..a.clone()
    });
    let changed = l.data().manual_apps[0].clone();
    assert_eq!(
        (&*changed.name, changed.arguments.as_deref()),
        ("My Tool", Some("-fast"))
    );

    l.set_favorite(&a.id, true);
    l.set_custom_order(&texts(&[&a.id, "b"]));
    let collection = l.create_collection("C", None, None);
    l.add_to_collection(&collection.id, &texts(&[&a.id, "b"]));
    l.remove_manual(&a.id);
    let d = l.data();
    assert_eq!(d.manual_apps.len(), 2);
    assert!(d.apps.is_empty() && d.favorite_order.is_empty());
    assert_eq!(d.custom_order, ["b"]);
    assert_eq!(d.collections[0].app_ids, ["b"]);
}

#[test]
fn a_removed_manual_app_can_be_added_back_as_it_was() {
    let t = Test::new();
    let a = t
        .library
        .add_manual("Tool", r"C:\Tools\tool.exe", Some("-x"), None)
        .unwrap();
    t.library.remove_manual(&a.id);
    assert!(t.library.data().manual_apps.is_empty());
    t.library.update_manual(a.clone());
    assert_eq!(t.library.data().manual_apps, std::slice::from_ref(&a));
    assert_eq!(t.reopen().data().manual_apps, [a]);
}

#[test]
fn archived_shortcuts_are_stored() {
    let t = Test::new();
    let shortcut = ArchivedShortcut {
        original_path: r"C:\D\a.lnk".into(),
        archived_path: r"C:\X\a.lnk".into(),
        moved_at: at("1970-01-01T00:00:00+00:00"),
    };
    t.library.set_archived_shortcuts(vec![shortcut.clone()]);
    assert_eq!(t.reopen().data().archived_shortcuts, [shortcut]);
}

// ---- Finding apps again ----

#[test]
fn reconcile_moves_everything_to_the_new_id_of_the_same_app() {
    let t = Test::new();
    let l = &t.library;
    let c = l.create_collection("C", None, None);
    ["x", "old", "y"]
        .iter()
        .for_each(|id| l.set_favorite(id, true));
    let edits = AppEdits {
        name: Some("Renamed".into()),
        ..AppEdits::default()
    };
    l.set_edits("old", &edits);
    l.set_custom_order(&texts(&["x", "old", "y"]));
    l.add_to_collection(&c.id, &texts(&["old", "x"]));
    let (x, y) = (entry("x", "X", &["exe:x"]), entry("y", "Y", &["exe:y"]));
    l.reconcile(&[
        x.clone(),
        entry("old", "App", &["exe:app", "lnk:app"]),
        y.clone(),
    ]);
    t.changes();

    l.reconcile(&[x, entry("new", "App 2", &["aumid:app", "EXE:APP"]), y]);

    assert_eq!(t.changes(), 1);
    let new = t.user("new");
    assert_eq!(
        (new.name.as_deref(), new.last_known_name.as_deref()),
        (Some("Renamed"), Some("App 2"))
    );
    assert_eq!(new.keys, ["aumid:app", "EXE:APP"]);
    assert_eq!(t.user("old"), AppUserData::default());
    assert_eq!(t.favorites(), ["x", "new", "y"]);
    assert_eq!(l.data().custom_order, ["x", "new", "y"]);
    assert_eq!(l.data().collections[0].app_ids, ["new", "x"]);
}

#[test]
fn reconcile_is_quiet_when_nothing_changed() {
    let t = Test::with_favorites(&["a"]);
    let entries = [entry("a", "A", &["exe:a"]), entry("b", "B", &["exe:b"])];
    t.library.reconcile(&entries);
    t.changes();
    t.library.reconcile(&entries);
    assert_eq!(t.changes(), 0);
    assert_eq!(app_ids(&t.library), ["a"]);
}

#[test]
fn uninstalled_apps_keep_their_data_until_they_return() {
    let t = Test::with_favorites(&["a"]);
    let a = [entry("a", "App A", &["exe:a"])];
    t.library.reconcile(&a);
    t.library.reconcile(&[]);
    t.library.reconcile(&[entry("b", "B", &["exe:b"])]);
    assert_eq!(t.favorites(), ["a"]);
    assert_eq!(t.user("a").last_known_name.as_deref(), Some("App A"));
    let again = t.reopen();
    again.reconcile(&a);
    assert!(again.data().get("a").favorite);
}

#[test]
fn reconcile_does_not_overwrite_an_app_that_has_its_own_data() {
    let t = Test::with_favorites(&["old"]);
    t.library.reconcile(&[entry("old", "Old", &["exe:a"])]);
    t.library.set_hidden("new", true);
    t.library.reconcile(&[entry("new", "New", &["exe:a"])]);
    assert!(t.user("old").favorite);
    assert_eq!(
        (t.user("new").favorite, t.user("new").hidden),
        (false, true)
    );
}

#[test]
fn two_leftovers_with_the_same_key_are_handed_out_once_each() {
    let t = Test::with_favorites(&["old1"]);
    t.library.record_launch("old2", Moment::now());
    t.library.reconcile(&[
        entry("old1", "A", &["exe:a"]),
        entry("old2", "A", &["exe:a", "lnk:a"]),
    ]);
    t.library
        .reconcile(&[entry("n1", "A", &["exe:a"]), entry("n2", "A", &["exe:a"])]);
    assert_eq!(t.user("n1").launch_count, 1); // the one that was used last goes first
    assert_eq!(app_ids(&t.library), ["n1", "old1"]);
    assert!(t.user("old1").favorite); // still there
}

#[test]
fn membership_follows_an_app_that_is_only_in_a_collection() {
    let t = Test::new();
    let id = t.library.create_collection("C", None, None).id;
    t.library.add_to_collection(&id, &texts(&["old"]));
    t.library.reconcile(&[entry("old", "App", &["exe:a"])]);
    t.library.reconcile(&[entry("new", "App", &["exe:a"])]);
    assert_eq!(t.library.data().collections[0].app_ids, ["new"]);
    t.library.remove_from_collection(&id, &texts(&["new"]));
    t.library.reconcile(&[entry("new", "App", &["exe:a"])]);
    assert!(t.library.data().apps.is_empty());
}

// ---- Loading and replacing ----

#[test]
fn odd_files_are_tolerated() {
    let data = TestData::new();
    let text = r#"{
        "schema": 1,
        "apps": {
          "a": { "favorite": true, "launchCount": -3, "name": "  ", "categoryId": "cat_gone", "recentLaunches": null, "keys": ["k", "k", null] },
          "b": { "favorite": true, "hidden": true },
          "c": null, "": { "hidden": true }, "d": {}, "e": { "favorite": true }
        },
        "favoriteOrder": ["zombie", "a", "a", "b", null],
        "customOrder": null,
        "collections": [ { "id": "col_1", "name": "", "color": "blue", "appIds": ["a", "a", "not-installed"] }, { "id": "col_1", "name": "Twin" }, null ],
        "customCategories": [ { "id": "cat_1", "name": "Mine", "glyph": null, "builtIn": true }, { "id": "games", "name": "Fake", "glyph": "x", "builtIn": true } ],
        "manualApps": [ { "id": "man_1", "name": null, "target": "C:\\T\\Tool.exe" }, { "id": "man_2", "name": "No target", "target": "" } ],
        "archivedShortcuts": null
    }"#;
    fs::write(data.paths.library(), text).unwrap();
    let library = data.library();
    let d = library.data();
    assert_eq!(app_ids(&library), ["a", "b", "e"]);
    let expected = AppUserData {
        favorite: true,
        keys: texts(&["k"]),
        ..AppUserData::default()
    };
    assert_eq!(d.apps["a"], expected);
    assert_eq!(d.favorite_order, ["a", "e"]);
    assert!(d.custom_order.is_empty() && d.archived_shortcuts.is_empty());
    let [collection] = &d.collections[..] else {
        panic!("{:?}", d.collections)
    };
    assert_eq!(collection.app_ids, ["a", "not-installed"]);
    assert_eq!(
        (&*collection.name, &*collection.color),
        ("Collection", "#7C8CFF")
    );
    let [category] = &d.custom_categories[..] else {
        panic!("{:?}", d.custom_categories)
    };
    assert_eq!((&*category.id, category.built_in), ("cat_1", false));
    let [manual] = &d.manual_apps[..] else {
        panic!("{:?}", d.manual_apps)
    };
    assert_eq!(manual.name, "Tool");
}

#[test]
fn one_unreadable_value_does_not_cost_the_library() {
    let data = TestData::new();
    let text = r#"{
        "schema": 1,
        "apps": { "C:\\my app's.exe": { "favorite": true, "launchCount": "many" }, "b.c": { "hidden": "maybe", "alwaysAdmin": true }, "ok": { "favorite": true, "launchCount": 4 } },
        "collections": [ { "name": "No id" }, { "id": "col_2", "name": "Fine", "appIds": ["ok", 5] } ]
    }"#;
    fs::write(data.paths.library(), text).unwrap();
    let d = data.library().data();
    assert!(d.get(r"C:\my app's.exe").favorite);
    assert_eq!(
        (d.get("b.c").hidden, d.get("b.c").always_admin),
        (false, true)
    );
    assert_eq!(d.get("ok").launch_count, 4);
    assert_eq!(d.collections.len(), 1);
    assert_eq!(
        (&*d.collections[0].id, &d.collections[0].app_ids[..]),
        ("col_2", &texts(&["ok"])[..])
    );
}

#[test]
fn a_truncated_library_comes_back_from_the_backup() {
    let t = Test::new();
    let file = t.data.paths.library();
    for id in ["a", "b"] {
        t.library.set_favorite(id, true);
        t.library.flush();
    }
    let text = fs::read(&file).unwrap();
    fs::write(&file, &text[..text.len() / 2]).unwrap();
    {
        let again = t.data.library();
        assert_eq!(again.data().favorite_order, ["a"]); // one save older, but not empty
        again.set_favorite("c", true);
    }
    // The good one must not have been replaced by the broken file.
    assert_eq!(
        json(&beside(&file, ".bak"))["favoriteOrder"],
        serde_json::json!(["a"])
    );
    assert_eq!(json(&file)["favoriteOrder"], serde_json::json!(["a", "c"]));
}

#[test]
fn two_damaged_files_mean_an_empty_library_and_the_evidence_is_kept() {
    let data = TestData::new();
    let file = data.paths.library();
    fs::write(&file, "{ \"apps\": {").unwrap();
    fs::write(beside(&file, ".bak"), "nonsense").unwrap();
    assert!(data.library().data().apps.is_empty());
    assert!(beside(&file, ".damaged").exists());
}

#[test]
fn a_newer_library_is_kept_aside() {
    let data = TestData::new();
    let file = data.paths.library();
    let newer = r#"{ "schema": 3, "apps": { "a": { "favorite": true, "mood": "happy" } }, "galaxies": [] }"#;
    fs::write(&file, newer).unwrap();
    {
        let library = data.library();
        assert!(library.data().get("a").favorite);
        library.set_favorite("b", true);
    }
    assert_eq!(fs::read_to_string(beside(&file, ".v3")).unwrap(), newer);
    assert_eq!(json(&file)["schema"], 1);
}

#[test]
fn replace_swaps_everything_and_cleans_it() {
    let t = Test::with_favorites(&["mine"]);
    t.changes();
    let favorite = AppUserData {
        favorite: true,
        ..AppUserData::default()
    };
    t.library.replace(LibraryData {
        apps: [("x".to_string(), favorite)].into_iter().collect(),
        favorite_order: texts(&["x", "x", "y"]),
        custom_categories: vec![CategoryInfo {
            id: "cat_9".into(),
            name: "Nine".into(),
            glyph: "g".into(),
            built_in: false,
        }],
        ..LibraryData::default()
    });
    assert_eq!(t.changes(), 1);
    assert_eq!(t.favorites(), ["x"]);
    assert!(!t.user("mine").favorite);
    assert_eq!(t.library.categories().last().unwrap().id, "cat_9");
}

// ---- Threads ----

#[test]
fn parallel_changes_lose_nothing_and_are_told_in_order() {
    const THREADS: usize = 8;
    const EACH: usize = 60;
    let data = TestData::new();
    let library = data.library();
    let told = Arc::new(Mutex::new(Vec::new()));
    let is_inside = Arc::new(AtomicBool::new(false));
    let has_overlapped = Arc::new(AtomicBool::new(false));
    {
        let (told, is_inside, has_overlapped) = (
            Arc::clone(&told),
            Arc::clone(&is_inside),
            Arc::clone(&has_overlapped),
        );
        library.on_change(move |d| {
            if is_inside.swap(true, SeqCst) {
                has_overlapped.store(true, SeqCst);
            }
            told.lock().unwrap().push(Arc::clone(d));
            is_inside.store(false, SeqCst);
        });
    }

    let collection = library.create_collection("All", None, None).id;
    thread::scope(|threads| {
        for t in 0..THREADS {
            let (library, collection) = (&library, &collection);
            threads.spawn(move || {
                for i in 0..EACH {
                    let id = format!("t{t}-{i}");
                    library.set_favorite(&id, true);
                    library.record_launch("shared", Moment::now());
                    library.add_to_collection(collection, &[id]);
                }
            });
        }
    });

    let all = THREADS * EACH;
    let size = |d: &LibraryData| {
        (
            d.favorite_order.len(),
            d.collections[0].app_ids.len(),
            d.get("shared").launch_count as usize,
        )
    };
    assert_eq!(size(&library.data()), (all, all, all));
    assert!(eventually(|| told.lock().unwrap().len() == all * 3 + 1));
    assert!(!has_overlapped.load(SeqCst));
    let told = told.lock().unwrap();
    assert!(Arc::ptr_eq(&library.data(), told.last().unwrap()));
    let counts = told.iter().map(|d| size(d)).map(|(a, b, c)| a + b + c);
    assert!(counts.eq(0..=all * 3));

    library.flush();
    assert_eq!(data.library().data().favorite_order.len(), all);
}

#[test]
fn a_listener_may_change_the_library_again() {
    let t = Test::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let same = Arc::downgrade(&t.library);
    t.library.on_change(move |d| {
        if d.apps.len() < 4 {
            same.upgrade()
                .unwrap()
                .set_favorite(&format!("n{}", d.apps.len()), true);
        }
    });
    let noted = Arc::clone(&seen);
    t.library
        .on_change(move |d| noted.lock().unwrap().push(d.apps.len()));
    t.library
        .on_change(|_| panic!("a broken listener, as it should"));
    t.library.set_favorite("first", true);
    assert_eq!(*seen.lock().unwrap(), [1, 2, 3, 4]);
}

#[test]
fn saving_while_changing_never_leaves_a_broken_file() {
    let data = TestData::new();
    let library = data.library();
    let is_done = AtomicBool::new(false);
    thread::scope(|threads| {
        threads.spawn(|| {
            while !is_done.load(SeqCst) {
                library.flush();
            }
        });
        (0..300).for_each(|i| library.set_favorite(&format!("a{i}"), true));
        is_done.store(true, SeqCst);
    });
    library.flush();
    assert_eq!(data.library().data().favorite_order.len(), 300);
}

// ---- What is shown ----

#[test]
fn only_nara_itself_is_left_out() {
    for (target, publisher, expected) in [
        (
            Some(r"C:\Users\x\AppData\Local\Programs\NaRa\NaRa.exe"),
            "NaMoha",
            true,
        ),
        (Some(r"D:\Tools\nexus.exe"), "namoha", true),
        (
            Some(r"C:\Users\x\AppData\Local\Programs\NEXUS\NEXUS.exe"),
            "NaMoha",
            true,
        ),
        (Some(r"C:\Games\Nexus.exe"), "Some Studio", false),
        (
            Some(r"C:\Program Files\Nexus Mods\Vortex\Vortex.exe"),
            "NaMoha",
            false,
        ),
        (None, "NaRa", false),
    ] {
        let entry = AppEntry {
            target_path: target.map(String::from),
            publisher: Some(publisher.into()),
            ..entry("a", "Nexus", &[])
        };
        assert_eq!(query::is_nara(&entry), expected, "{target:?}");
    }
}

#[test]
fn both_names_are_its_own() {
    use nara_core::own_name::is_program;
    assert!(is_program(r"C:\Programs\NaRa\NaRa.exe") && is_program("nexus.EXE"));
    assert!(is_program(r"C:\Programs\NaRa Rust\NaRa Rust.exe") && is_program("nara-rust.exe"));
    assert!(!is_program("NEXUS.dll") && !is_program("NexusMods.exe") && !is_program(""));
}

#[test]
fn filters_leave_favorites_alone() {
    let of_kind = |id: &str, kind| AppEntry {
        kind,
        ..entry(id, id, &[])
    };
    let catalog = Catalog {
        entries: vec![
            of_kind("app", EntryKind::App),
            of_kind("tool", EntryKind::SystemTool),
            of_kind("help", EntryKind::Document),
            of_kind("loved help", EntryKind::Document),
            of_kind("hidden", EntryKind::App),
            of_kind("removed", EntryKind::App),
        ],
        ..Catalog::default()
    };
    let t = Test::with_favorites(&["loved help"]);
    t.library.set_hidden("hidden", true);
    t.library.set_removed("removed", true);
    let library = t.library.data();
    let shown = |settings: &Settings, with_hidden| {
        let apps = query::resolve(&catalog, &library, settings, with_hidden);
        apps.iter().map(|a| a.id()).collect::<Vec<_>>()
    };
    let settings = Settings::default();
    assert_eq!(shown(&settings, false), ["app", "tool", "loved help"]);
    assert_eq!(
        shown(&settings, true),
        ["app", "tool", "loved help", "hidden"]
    );
    let other = Settings {
        show_helpers: true,
        show_system_tools: false,
        ..settings
    };
    assert_eq!(shown(&other, false), ["app", "help", "loved help"]);
}

#[test]
fn a_huge_library_does_not_freeze_the_program() {
    let data = TestData::new();
    let library = data.library();
    let count = 30_000;
    let category = |i| CategoryInfo {
        id: format!("cat_{i}"),
        name: format!("c{i}"),
        glyph: "x".into(),
        built_in: false,
    };
    let user = |i| AppUserData {
        launch_count: 1,
        category_id: Some(format!("cat_{}", count - 1 - i)),
        ..AppUserData::default()
    };
    let ids: Vec<_> = (0..count).map(|i| i.to_string()).collect();
    let started = Instant::now();
    library.replace(LibraryData {
        custom_categories: (0..count).map(category).collect(),
        apps: ids.iter().cloned().zip((0..count).map(user)).collect(),
        ..LibraryData::default()
    });
    let collection = library.create_collection("All", None, None).id;
    library.add_to_collection(&collection, &ids);
    library.set_collection_order(&collection, &ids.iter().rev().cloned().collect::<Vec<_>>());
    library.remove_from_collection(&collection, &ids[1..]);
    library.clear_history();
    assert_eq!(library.data().apps.len(), count);
    assert_eq!(library.data().collections[0].app_ids, ["0"]);
    // Comparing each with each took minutes.
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
}
