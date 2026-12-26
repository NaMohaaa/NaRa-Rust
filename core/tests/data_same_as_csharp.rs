//! The files with the user's choices, read, changed, imported and shown as the C# version did. `compare/csharp` records the questions
//! and answers; `NARA_RECORDED_DATA` names another recording than the one kept here.

#![allow(clippy::unwrap_used)]

mod data;

use data::{TestData, at, beside, entry};
use nara_core::diary::query::{DiarySpan, DiaryTopic};
use nara_core::diary::{self, *};
use nara_core::discovery::{PathProbe, PathState};
use nara_core::language::Language;
use nara_core::library::LibraryService;
use nara_core::library::query;
use nara_core::model::*;
use nara_core::packs;
use nara_core::storage::{Backups, SettingsService};
use nara_core::updates::Version;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn owned(value: &Value) -> Option<String> {
    value.as_str().map(String::from)
}

fn texts(value: &Value) -> Vec<String> {
    Vec::deserialize(value).unwrap()
}

fn write(path: &Path, content: &Value) {
    if let Some(content) = content.as_str() {
        fs::write(path, content).unwrap();
    }
}

/// What is there after the file was read: itself and the copies of it.
fn files_of(path: &Path) -> Vec<String> {
    let name = path.file_name().unwrap().to_str().unwrap();
    let files = fs::read_dir(path.parent().unwrap()).unwrap();
    let mut names: Vec<_> = files
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .filter(|f| f.starts_with(name))
        .collect();
    names.sort();
    names
}

fn answer(rule: &str, q: &Value) -> Value {
    let data = TestData::new();
    let (settings, library) = (data.paths.settings(), data.paths.library());
    match rule {
        "hotkey" => json!(Hotkey::parse(text(q)).map(|h| h.to_string())),
        "version" => json!(Version::parse(text(q)).map(|v| v.to_string())),
        "date" => json!(Moment::parse(text(q))),
        "settings" => {
            write(&settings, &q[0]);
            write(&beside(&settings, ".bak"), &q[1]);
            let value = data.settings().current();
            json!({ "value": *value, "beside": files_of(&settings) })
        }
        "library" => {
            write(&library, &q[0]);
            write(&beside(&library, ".bak"), &q[1]);
            let value = data.library().data();
            json!({ "value": *value, "beside": files_of(&library) })
        }
        "steps" => {
            write(&library, &q[0]);
            let service = data.library();
            let changes = Arc::new(AtomicUsize::new(0));
            let counted = Arc::clone(&changes);
            service.on_change(move |_| {
                counted.fetch_add(1, Ordering::Relaxed);
            });
            q[1].as_array()
                .unwrap()
                .iter()
                .for_each(|step| apply(&service, step));
            json!({ "changes": changes.load(Ordering::Relaxed), "value": named(json!(*service.data())) })
        }
        "import" => {
            write(&settings, &q[0]);
            write(&library, &q[1]);
            let path = data.folder.join("import.json");
            write(&path, &q[2]);
            write(&data.paths.packs(), &q[3]);
            let (settings, library) = (Arc::new(data.settings()), Arc::new(data.library()));
            let mut answer = import(&data, &path, settings, library);
            if q[4] == true {
                answer["review"].take();
            }
            answer
        }
        "appVersion" => {
            let (a, b) = (q[0].as_str(), q[1].as_str());
            json!([versions::show(a), versions::differ(a, b)])
        }
        "pack" => {
            let path = data.folder.join("x.narapack");
            write(&path, q);
            match packs::read(&path, Language::English) {
                Ok(pack) => json!([pack]),
                Err(error) => json!(error.to_string()),
            }
        }
        "packsFile" => {
            write(&data.paths.packs(), &q[0]);
            let value = data.packs().data();
            json!({ "value": value.packs, "beside": files_of(&data.paths.packs()) })
        }
        "diaryFile" => {
            write(&data.paths.diary(), &q[0]);
            let value = PcDiary::new(data.paths.diary()).data();
            json!({ "value": *value, "beside": files_of(&data.paths.diary()) })
        }
        "diary" => diary(q),
        "diaryQuery" => {
            write(&data.paths.diary(), &json!(q["diary"].to_string()));
            let diary = PcDiary::new(data.paths.diary()).data();
            let topics = [
                DiaryTopic::All,
                DiaryTopic::Added,
                DiaryTopic::Updated,
                DiaryTopic::Removed,
                DiaryTopic::Startup,
            ];
            let spans = [
                DiarySpan::Any,
                DiarySpan::Today,
                DiarySpan::ThreeDays,
                DiarySpan::Week,
                DiarySpan::Month,
            ];
            let topic = topics.into_iter().find(|t| q["topic"] == format!("{t:?}"));
            let span = spans.into_iter().find(|s| q["span"] == format!("{s:?}"));
            let today = at(text(&q["today"])).wall().date();
            let found = diary::query::select(
                &diary.entries,
                topic.unwrap(),
                span.unwrap(),
                text(&q["search"]),
                today,
            );
            let place =
                |entry: &DiaryEntry| diary.entries.iter().position(|e| std::ptr::eq(e, entry));
            json!(found.into_iter().map(place).collect::<Vec<_>>())
        }
        "shown" => {
            write(&library, &q[0]);
            let catalog = Catalog::deserialize(&q[1]).unwrap();
            let view = Settings {
                show_helpers: q[2].as_bool().unwrap(),
                show_system_tools: q[3].as_bool().unwrap(),
                ..Settings::default()
            };
            let library = data.library().data();
            shown(&catalog, &library, &view, q[4].as_bool().unwrap())
        }
        _ => panic!("no rule {rule}"),
    }
}

/// A PC as one of the recorded scans found it.
struct RecordedPc<'a>(&'a Value);

impl RecordedPc<'_> {
    fn is_among(&self, list: &str, path: &str) -> bool {
        self.0[list].as_array().unwrap().iter().any(|p| p == path)
    }
}

impl PathProbe for RecordedPc<'_> {
    fn check(&self, path: &str) -> PathState {
        if self.is_among("away", path) {
            PathState::Away
        } else if self.is_among("missing", path) {
            PathState::Missing
        } else {
            PathState::Exists
        }
    }
}

impl ThisPc for RecordedPc<'_> {
    fn created_at(&self, path: &str) -> Option<Moment> {
        Some(at(self.0["created"].get(path)?.as_str()?))
    }

    fn describe(&self, program: &str) -> Option<String> {
        (!program.contains("tool")).then(|| format!("About {program}"))
    }

    fn disk_of(&self, path: &str) -> Option<String> {
        owned(&self.0["disk"]).filter(|_| path.starts_with('E'))
    }
}

/// One scan after the other, each compared with what the ones before it left.
fn diary(q: &Value) -> Value {
    let pool: Vec<AppEntry> = Vec::deserialize(&q["Pool"]).unwrap();
    let mut data = DiaryData::default();
    let mut steps = Vec::new();
    for scan in q["scans"].as_array().unwrap() {
        let apps = scan["apps"].as_array().unwrap().iter();
        let apps: Vec<_> = apps
            .map(|at| pool[at.as_u64().unwrap() as usize].clone())
            .collect();
        let program = |p: &Value| StartupProgram {
            key: text(&p[0]).into(),
            name: text(&p[1]).into(),
            path: owned(&p[2]),
            arguments: owned(&p[3]),
            is_allowed: p[4] == true,
        };
        let startup = scan["startup"].as_array();
        let startup = startup.map(|list| list.iter().map(program).collect::<Vec<_>>());
        let sources = |name: &str| Sources::deserialize(&scan[name]).unwrap();
        let own = scan["own"].as_array().unwrap();
        let folders = texts(&scan["folders"]);
        let found = DiaryScan {
            now: at(text(&scan["now"])),
            apps: &apps,
            enabled: sources("enabled"),
            sources: sources("enabled").without(sources("failing")),
            folders: &folders,
            reader: text(&scan["reader"]),
            startup: startup.as_deref(),
            pc: &RecordedPc(scan),
            watching_since: scan["watching"].as_str().map(at),
        };
        data = compare(&data, &found, &|name, kind| {
            own.contains(&json!([name, format!("{kind:?}")]))
        });
        steps.push(json!([
            is_waiting(&data),
            data.entries.len(),
            data.apps.len()
        ]));
    }
    json!({ "Steps": steps, "value": data })
}

/// Which day it is depends on the time zone, so this only means something in the one of the recording.
fn is_from_here(q: &Value) -> bool {
    let offset = |month| {
        let date = time::Date::from_calendar_date(2026, month, 1).unwrap();
        let there = at(&format!("{date}T00:00:00Z"));
        let wall = Moment::local(date.midnight());
        (there - wall).whole_minutes()
    };
    let zone = [time::Month::January, time::Month::July].map(offset);
    q["zone"]
        .as_array()
        .is_none_or(|z| z.iter().map(|m| m.as_f64().unwrap() as i64).eq(zone))
}

fn import(
    data: &TestData,
    path: &Path,
    settings: Arc<SettingsService>,
    library: Arc<LibraryService>,
) -> Value {
    let packs = Arc::new(data.packs());
    let backups = Backups::new(
        &data.paths,
        Arc::clone(&settings),
        Arc::clone(&library),
        Arc::clone(&packs),
    );
    let import = backups.review(path, &[]);
    let review = import.as_ref().ok().map(|import| {
        let found = import
            .commands()
            .iter()
            .map(|c| json!([c.app_id, c.name, c.command, c.as_admin]));
        found.collect::<Vec<_>>()
    });
    let error = import.map(|import| backups.import(import).unwrap());
    let error = error.err().map(|e| e.to_string());
    json!({ "error": error, "review": review, "settings": *settings.current(), "library": *library.data(), "packs": packs.data().packs })
}

fn shown(catalog: &Catalog, library: &LibraryData, view: &Settings, with_hidden: bool) -> Value {
    let now = at("2026-12-26T12:00:00+00:00");
    let apps = query::resolve(catalog, library, view, with_hidden);
    let modes = [
        SortMode::Custom,
        SortMode::Name,
        SortMode::MostUsed,
        SortMode::RecentlyUsed,
        SortMode::RecentlyInstalled,
    ];
    let orders = modes.map(|mode| {
        let mut sorted = apps.clone();
        // Windows sorts signs, other alphabets and capitals its own way, which the Windows part will ask for.
        let names = |a: &str, b: &str| windows_order(a).cmp(&windows_order(b));
        query::sort(&mut sorted, mode, &library.custom_order, now, &names);
        sorted.iter().map(|a| a.id()).collect::<Vec<_>>()
    });
    let details = apps.iter().map(|a| {
        let usage = query::usage(a.user, now);
        // C# writes 0 and not 0.0.
        let usage = if usage == usage.trunc() {
            json!(usage as i64)
        } else {
            json!(usage)
        };
        json!([
            a.id(),
            a.name(),
            a.category_id(),
            a.is_manual(),
            a.launch(),
            usage
        ])
    });
    json!({ "orders": orders, "details": details.collect::<Vec<_>>() })
}

/// The few names in the recordings that are not made of small letters, in the order that Windows gives them.
fn windows_order(name: &str) -> (u8, String) {
    let group = match name.chars().find(|c| c.is_alphanumeric()) {
        None => 0,
        Some(c) if c.is_ascii_digit() => 1,
        Some(c) if !c.is_ascii() => 3,
        Some(_) => 2,
    };
    let visible = name
        .chars()
        .filter(|c| !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202E}'));
    (
        group,
        visible
            .collect::<String>()
            .to_lowercase()
            .replace('ö', "o")
            .replace('ß', "ss"),
    )
}

/// New ids are random and new apps have the time of day: both sides call them by their order.
fn named(mut library: Value) -> Value {
    for app in library["manualApps"].as_array_mut().unwrap() {
        app.as_object_mut().unwrap().remove("addedAt");
    }
    let is_new = |id: &str| {
        let number = ["col_", "cat_", "man_"]
            .iter()
            .find_map(|start| id.strip_prefix(start));
        number.is_some_and(|n| n.len() == 12)
    };
    let parts = ["collections", "customCategories", "manualApps"];
    let items = parts
        .iter()
        .flat_map(|part| library[part].as_array().unwrap());
    let known: Vec<_> = items
        .map(|item| text(&item["id"]).to_string())
        .filter(|id| is_new(id))
        .collect();
    let mut written = library.to_string();
    for (i, id) in known.iter().enumerate() {
        written = written.replace(id, &format!("new {i}"));
    }
    serde_json::from_str(&written).unwrap()
}

fn apply(l: &LibraryService, step: &Value) {
    let d = l.data();
    let number = |at: usize| step[at].as_u64().unwrap() as usize;
    let nth = |ids: Vec<String>, at: usize| {
        ids.get(number(at) % ids.len().max(1))
            .cloned()
            .unwrap_or("none".into())
    };
    let collection = || nth(d.collections.iter().map(|c| c.id.clone()).collect(), 1);
    let category = |at| nth(l.categories().into_iter().map(|c| c.id).collect(), at);
    let one = |at: usize| text(&step[at]);
    let maybe = |at: usize| step[at].as_str();
    let is = |at: usize| step[at].as_bool().unwrap();
    let ids = |at: usize| texts(&step[at]);
    let some = ids_of(&step[1]);
    match one(0) {
        "favorite" => l.set_favorite(one(1), is(2)),
        "favoriteOrder" => l.set_favorite_order(&ids(1)),
        "hidden" => l.set_hidden(one(1), is(2)),
        "removed" => l.set_removed(one(1), is(2)),
        "edits" => {
            let edits = AppEdits {
                name: owned(&step[2]),
                category_id: owned(&step[3]),
                icon_path: owned(&step[4]),
                target: owned(&step[5]),
                arguments: owned(&step[6]),
                working_directory: owned(&step[7]),
                always_admin: is(8),
            };
            l.set_edits(one(1), &edits);
        }
        "nameColor" => l.set_name_color(&some, maybe(2)),
        "category" => l.set_category(&some, Some(&category(2))),
        "customOrder" => l.set_custom_order(&ids(1)),
        "launch" => l.record_launch(one(1), at(one(2))),
        "clearHistory" => l.clear_history(),
        "createCollection" => drop(l.create_collection(one(1), maybe(2), maybe(3))),
        "updateCollection" => l.update_collection(&collection(), one(2), one(3), one(4)),
        "deleteCollection" => l.delete_collection(&collection()),
        "moveCollection" => l.move_collection(&collection(), number(2)),
        "add" => l.add_to_collection(&collection(), &ids(2)),
        "take" => l.remove_from_collection(&collection(), &ids(2)),
        "collectionOrder" => l.set_collection_order(&collection(), &ids(2)),
        "createCategory" => drop(l.create_category(one(1), maybe(2))),
        "renameCategory" => l.rename_category(&category(1), one(2), one(3)),
        "deleteCategory" => l.delete_category(&category(1)),
        "addManual" => drop(l.add_manual(one(1), one(2), maybe(3), maybe(4))),
        "updateManual" => {
            if let Some(app) = d.manual_apps.get(number(1) % d.manual_apps.len().max(1)) {
                l.update_manual(ManualApp {
                    name: one(2).into(),
                    target: one(3).into(),
                    arguments: owned(&step[4]),
                    ..app.clone()
                });
            }
        }
        "removeManual" => l.remove_manual(&nth(
            d.manual_apps.iter().map(|m| m.id.clone()).collect(),
            1,
        )),
        "reconcile" => {
            let entries = step[1].as_array().unwrap().iter();
            let entries: Vec<_> = entries
                .map(|e| entry(text(&e[0]), text(&e[1]), &ids_of(&e[2])))
                .collect();
            l.reconcile(&entries);
        }
        other => panic!("no step {other}"),
    }
}

fn ids_of(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// Every question with the answer of C# and ours. Most of the time goes into waiting for the disk, so several threads share them.
fn answers(recorded: &str) -> Vec<(String, Value, Value, Value)> {
    let lines: Vec<_> = recorded.lines().collect();
    let answer_all = |lines: &[&str]| {
        let answers = lines.iter().filter_map(|line| {
            let (rule, question, expected): (String, Value, Value) =
                serde_json::from_str(line).unwrap();
            let found = is_from_here(&question).then(|| answer(&rule, &question))?;
            Some((rule, question, expected, found))
        });
        answers.collect::<Vec<_>>()
    };
    thread::scope(|threads| {
        let parts = lines.chunks(lines.len().div_ceil(6).max(1));
        let running: Vec<_> = parts
            .map(|part| threads.spawn(move || answer_all(part)))
            .collect();
        running
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    })
}

#[test]
fn choices_of_the_user_come_out_like_in_the_csharp_version() {
    let kept_here = format!("{}/tests/recorded/data.jsonl", env!("CARGO_MANIFEST_DIR"));
    let recorded =
        fs::read_to_string(std::env::var("NARA_RECORDED_DATA").unwrap_or(kept_here)).unwrap();
    let mut asked: BTreeMap<String, (usize, usize, HashSet<String>)> = BTreeMap::new();
    let mut examples = Vec::new();
    for (rule, question, expected, found) in answers(&recorded) {
        let (count, different, answers) = asked.entry(rule.clone()).or_default();
        *count += 1;
        answers.insert(expected.to_string());
        if !same(&expected, &found) {
            *different += 1;
            if *different <= 6 {
                let mut parts = Vec::new();
                differences(&expected, &found, "", &mut parts);
                examples.push(format!("{rule} {question}\n    {}", parts.join("\n    ")));
            }
        }
    }
    for (rule, (count, different, answers)) in &asked {
        println!(
            "{rule}: {count} compared, {} different answers, {different} wrong",
            answers.len()
        );
    }
    assert!(
        [2, 12, 14].contains(&asked.len())
            && asked.values().all(|(_, _, answers)| answers.len() > 4),
        "the recording holds too little"
    );
    assert!(examples.is_empty(), "{}", examples.join("\n"));
}

/// Equal, but the last digit of a fraction may differ: the two languages do not round a power in the same way.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(name, a)| b.get(name).is_some_and(|b| same(a, b)))
        }
        (Value::Number(x), Value::Number(y)) if x.is_f64() && y.is_f64() => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            (x - y).abs() <= x.abs() * 1e-14
        }
        _ => a == b,
    }
}

fn differences(expected: &Value, found: &Value, place: &str, to: &mut Vec<String>) {
    match (expected, found) {
        _ if same(expected, found) => {}
        (Value::Object(a), Value::Object(b)) => {
            let names: HashSet<_> = a.keys().chain(b.keys()).collect();
            let get = |of: &serde_json::Map<String, Value>, name: &String| {
                of.get(name).cloned().unwrap_or("(none)".into())
            };
            names.iter().for_each(|name| {
                differences(&get(a, name), &get(b, name), &format!("{place}.{name}"), to)
            });
        }
        _ => to.push(format!(
            "{place}\n      C#:   {expected}\n      Rust: {found}"
        )),
    }
}
