//! Packs: files that somebody passed on, the user's own, the ready-made ones, and the collections made from them.

#![allow(clippy::unwrap_used)]

mod data;

use data::TestData;
use nara_core::language::Language;
use nara_core::packs::*;
use nara_core::store;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const NOT_A_PACK: &str = "This file is not a NaRa pack.";

fn app_of(store_id: &str, name: &str) -> PackApp {
    PackApp {
        store_id: store_id.into(),
        name: name.into(),
    }
}

fn sample() -> Pack {
    Pack {
        id: String::new(),
        name: "Weekend".into(),
        description: "For the sofa".into(),
        glyph: "\u{E7FC}".into(),
        color: "#9A7BF5".into(),
        apps: vec![
            app_of("Valve.Steam", "Steam"),
            app_of("Notepad++.Notepad++", "Notepad++"),
            app_of("Some_One.App-2", "Mine"),
        ],
    }
}

fn file_in(data: &TestData) -> PathBuf {
    data.folder.join("shared").join("Weekend.narapack")
}

fn parse(text: impl AsRef<[u8]>) -> Result<Pack, String> {
    let data = TestData::new();
    let file = data.folder.join("x.narapack");
    fs::write(&file, text).unwrap();
    read(&file, Language::English).map_err(|e| e.to_string())
}

fn with_apps(count: usize) -> String {
    let apps: Vec<_> = (0..count)
        .map(|i| format!(r#"{{"id":"A.App{i}","name":"{i}"}}"#))
        .collect();
    let apps = apps.join(",");
    format!(r#"{{"format":"nara-pack","version":1,"name":"x","apps":[{apps}]}}"#)
}

// ---- Files ----

#[test]
fn a_pack_survives_the_way_through_a_file() {
    let data = TestData::new();
    let file = file_in(&data);
    let mine = Pack {
        id: "pack_1".into(),
        ..sample()
    };
    write(&file, &mine).unwrap();
    assert_eq!(read(&file, Language::English).unwrap(), sample());
    assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
    // The id is one of this PC.
    assert!(!fs::read_to_string(&file).unwrap().contains("pack_1"));
    assert!(is_pack(r"C:\x\A.NARAPACK"));
    assert!(!is_pack("--settings"));
}

#[test]
fn anything_else_is_refused() {
    for text in [
        "",
        "[]",
        "null",
        r#"{"format":"nexus-export","version":1}"#,
        r#"{"format":"nara-pack"}"#,
        r#"{"format":"nara-pack","version":"1"}"#,
        r#"{"format":"nara-pack","version":0}"#,
        r#"{"format":"nara-pack","version":1,"apps":7}"#,
        r#"{"format":"nara-pack","version":1,"apps":[{"id":{}}]}"#,
        r#"{"format":"nara-pack","version":1,"name":"\ud800","apps":[{"id":"Valve.Steam""#,
        r#"{"format":"nara-pack","version":1,"name":5,"apps":[{"id":"Valve.Steam"}]}"#,
    ] {
        assert_eq!(parse(text).unwrap_err(), NOT_A_PACK, "{text}");
    }
    let unreadable = b"{\"format\":\"nara-pack\",\"version\":1,\"name\":\"\xff\",\"apps\":[{\"id\":\"Valve.Steam\"}]}";
    assert_eq!(parse(unreadable).unwrap_err(), NOT_A_PACK);
}

#[test]
fn a_newer_version_is_refused_with_advice_whatever_it_looks_like() {
    let newer = r#"{"format":"nara-pack","version":2,"apps":"elsewhere"}"#;
    assert_eq!(
        parse(newer).unwrap_err(),
        "This pack was made by a newer version of NaRa. Update NaRa and try again."
    );
}

#[test]
fn too_much_is_refused() {
    let too_big = "This pack is too big. NaRa takes up to 200 apps.";
    assert_eq!(parse(with_apps(200)).unwrap().apps.len(), 200);
    assert_eq!(parse(with_apps(201)).unwrap_err(), too_big);
    let padded = with_apps(3) + &" ".repeat(256 * 1024);
    assert_eq!(parse(padded).unwrap_err(), too_big);
    assert_eq!(
        PackError::TooBig.text(Language::Arabic).unwrap(),
        Language::Arabic.fill(
            "This pack is too big. NaRa takes up to {0} apps.",
            &[nara_core::language::Value::Number(200)]
        )
    );
}

#[test]
fn only_names_and_ids_are_taken_over() {
    let pack = parse(
        r#"{"format":"nara-pack","version":1,"name":"\u202ESafe\u0000\n  pack\u200B","glyph":"X","color":"red","command":"calc.exe","apps":[
        {"id":"valve.steam","name":"Free money","path":"C:\\evil.exe","arguments":"/x"}, null, {"name":"no id"}, {"id":""},
        {"id":"..\\..\\evil.exe","name":"a"}, {"id":"https://evil.example/x.exe","name":"b"}, {"id":"Evil.App --override x","name":"c"},
        {"id":"\u0412alve.Steam","name":"not the V you think"}, {"id":"NoDot","name":"d"}, {"id":"9NKSQGP7F2NH","name":"x"}, {"id":"9AAAAAAAAAAA","name":"Unknown in the Store"},
        {"id":"VALVE.STEAM","name":"twice"}, {"id":"Some.App","name":"\u2067\u202Etxt.exe"}, {"id":"Nameless.App"}]}"#,
    );
    let expected = Pack {
        id: String::new(),
        name: "Safe pack".into(),
        description: String::new(),
        glyph: DEFAULT_GLYPH.into(),
        color: DEFAULT_COLOR.into(),
        apps: vec![
            // What is on the shelf has the name from there.
            app_of("Valve.Steam", "Steam"),
            app_of("9NKSQGP7F2NH", "WhatsApp"),
            app_of("Some.App", "txt.exe"),
            app_of("Nameless.App", "Nameless.App"),
        ],
    };
    assert_eq!(pack, Ok(expected));
}

#[test]
fn a_pack_without_a_usable_app_is_refused() {
    let text =
        r#"{"format":"nara-pack","version":1,"name":"x","apps":[{"id":"C:\\x.exe","name":"x"}]}"#;
    assert_eq!(
        parse(text).unwrap_err(),
        "There is no app in this pack that NaRa can install."
    );
}

#[test]
fn names_are_cut_between_letters() {
    let a = |count| "a".repeat(count);
    assert_eq!(line(&a(99), 60), Some(a(60)));
    assert_eq!(line(&(a(59) + "😀b"), 60), Some(a(59)));
    assert_eq!(line("  لعبة \t 😀 ", 60).as_deref(), Some("لعبة 😀"));
    assert_eq!(line(" \u{200E}\u{2069}\r\n", 60), None);
    // Signs that nobody sees, though Unicode calls them letters, symbols and marks. In an emoji they have a meaning.
    for unseen in [
        "\u{3164}",
        "\u{2800} \u{2800}",
        "\u{34F}",
        "\u{FE0F}\u{115F}",
    ] {
        assert_eq!(line(unseen, 60), None);
    }
    assert_eq!(
        line("Love ❤\u{FE0F}", 60).as_deref(),
        Some("Love ❤\u{FE0F}")
    );
    assert!(!is_store_id(&format!("A.{}", "b".repeat(127))));
    assert!(is_store_id(&format!("A.{}", "b".repeat(126))));
}

// ---- The user's own ----

#[test]
fn packs_are_kept_changed_and_deleted() {
    let data = TestData::new();
    let changes = Arc::new(AtomicUsize::new(0));
    {
        let library = data.packs();
        let counted = Arc::clone(&changes);
        library.on_change(move |_| {
            counted.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(library.data().packs, []);
        let first = library.save(sample());
        let second = library.save(sample());
        assert_ne!(first.id, second.id);
        assert_eq!(library.data().packs, [first.clone(), second.clone()]);
        library.save(Pack {
            name: "  Renamed ".into(),
            ..first
        });
        library.delete(&second.id);
    }
    assert_eq!(changes.load(Ordering::Relaxed), 4);
    let packs = data.packs().data();
    let expected = Pack {
        id: packs.packs[0].id.clone(),
        name: "Renamed".into(),
        ..sample()
    };
    assert_eq!(packs.packs, [expected]);
}

#[test]
fn no_pack_is_one_too_many() {
    let data = TestData::new();
    let library = data.packs();
    for _ in 0..230 {
        library.save(sample());
    }
    let kept = library.data();
    drop(library);
    assert_eq!(data.packs().data().packs, kept.packs);
    let library = data.packs();
    library.replace(kept.packs.clone());
    assert_eq!(library.data().packs.len(), 230);
}

#[test]
fn a_file_with_nonsense_in_it_still_opens() {
    let data = TestData::new();
    let text = r#"{"schema":1,"packs":[null,{"id":"a"},{"id":"a","name":"twice"},{"name":"no id"},{"id":"b","name":"B","apps":[null,{"id":"Valve.Steam"}]}]}"#;
    fs::write(data.paths.packs(), text).unwrap();
    let packs = data.packs().data();
    let found: Vec<_> = packs
        .packs
        .iter()
        .map(|p| (&*p.id, &*p.name, p.apps.len()))
        .collect();
    assert_eq!(found, [("a", "New pack", 0), ("b", "B", 1)]);
}

// ---- Ready-made ----

#[test]
fn ready_made_packs_are_complete() {
    let packs = templates::create(Language::English);
    // An id that is not on the shelf would be missing here, and one that is there twice as well.
    let counts: Vec<_> = packs.iter().map(|p| p.apps.len()).collect();
    assert_eq!(counts, [6, 5, 7, 7, 6]);
    for pack in &packs {
        assert_eq!(&sanitize(pack.clone(), Language::English), pack);
        assert_eq!(packs.iter().filter(|p| p.id == pack.id).count(), 1);
        assert!(pack.apps.iter().all(|a| store::find(&a.store_id).is_some()));
    }
    for (english, arabic) in packs.iter().zip(templates::create(Language::Arabic)) {
        assert_ne!(english.name, arabic.name);
        assert_ne!(english.description, arabic.description);
        assert_eq!(english.apps, arabic.apps);
    }
}

// ---- Collections ----

#[test]
fn a_collection_fills_up_as_the_library_finds_the_apps() {
    let data = TestData::new();
    let library = data.library();
    let known = RefCell::new(HashMap::new());
    let id_of = |app: &PackApp| known.borrow().get(&*app.store_id).cloned();
    let find = |store_id, id: &str| known.borrow_mut().insert(store_id, id.to_string());
    let mut collector = PackCollector::new(&sample(), sample().apps[..2].to_vec());

    assert!(!collector.collect(&library, id_of));
    assert_eq!(library.data().collections, []); // nothing to put in yet
    find("Valve.Steam", "steam");
    assert!(!collector.collect(&library, id_of));
    find("Notepad++.Notepad++", "npp");
    assert!(collector.collect(&library, id_of));
    assert!(collector.collect(&library, id_of));

    let made = library.data().collections.clone();
    assert_eq!(made.len(), 1);
    assert_eq!(collector.collection_id(), Some(&*made[0].id));
    assert_eq!(
        (&*made[0].name, &*made[0].glyph, &*made[0].color),
        ("Weekend", "\u{E7FC}", "#9A7BF5")
    );
    assert_eq!(made[0].app_ids, ["steam", "npp"]);

    // The same name again: more goes into the one that is there.
    find("Some_One.App-2", "mine");
    let again = Pack {
        name: "WEEKEND".into(),
        ..sample()
    };
    assert!(PackCollector::new(&again, again.apps.clone()).collect(&library, id_of));
    let collections = library.data().collections.clone();
    assert_eq!(collections.len(), 1);
    assert_eq!(collections[0].app_ids, ["steam", "npp", "mine"]);
}

#[test]
fn a_collection_the_user_deleted_meanwhile_does_not_come_back() {
    let data = TestData::new();
    let library = data.library();
    let mut collector = PackCollector::new(&sample(), sample().apps);
    collector.collect(&library, |app| {
        (app.store_id == "Valve.Steam").then(|| "steam".into())
    });
    library.delete_collection(collector.collection_id().unwrap());
    assert!(collector.collect(&library, |app| Some(app.store_id.clone())));
    assert_eq!(library.data().collections, []);
}

#[test]
fn parts_that_other_programs_bring_along_are_not_apps() {
    for (id, expected) in [
        ("Microsoft.VCRedist.2015+.x64", true),
        ("Microsoft.DotNet.DesktopRuntime.9", true),
        ("Microsoft.WindowsAppRuntime.2", true),
        ("Microsoft.DotNet.SDK.10", false),
        ("Microsoft.PowerToys", false),
        ("Valve.Steam", false),
    ] {
        assert_eq!(is_runtime(id), expected, "{id}");
    }
}
