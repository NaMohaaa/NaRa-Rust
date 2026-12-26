//! The cases of the C# version's `SearchEngineTests`, under the same names.

#![allow(clippy::unwrap_used)]

use nara_core::search::aliases::{AppIdentity, aliases_for};
use nara_core::search::{Document, Hit, Index};

const LIBRARY: [&str; 46] = [
    "Visual Studio Code",
    "Visual Studio 2022",
    "Discord",
    "Dead by Daylight",
    "Dead Space",
    "Call of Duty",
    "Call of Duty: Black Ops 6",
    "Call of Duty: Modern Warfare",
    "Spotify",
    "Steam",
    "System Information",
    "Snipping Tool",
    "Sticky Notes",
    "SteelSeries GG",
    "Streamlabs Desktop",
    "Google Chrome",
    "Microsoft Edge",
    "Firefox",
    "Adobe Photoshop 2025",
    "DaVinciResolve",
    "7-Zip File Manager",
    "PotPlayer 64 bit",
    "obs64",
    "Battle.net",
    "Notepad",
    "Notepad++",
    "OneNote",
    "Word",
    "WordPad",
    "Excel",
    "File Explorer",
    "Tom Clancy's Rainbow Six Siege",
    "WhatsApp",
    "NVIDIA App",
    "NVIDIA Broadcast",
    "GitHub Desktop",
    "Malwarebytes",
    "Task Manager",
    "Team Fortress 2",
    "Autodesk Fusion",
    "Settings",
    "Pokémon TCG Live",
    "القرآن الكريم",
    "مُذكّرة أحمد",
    "الآلة الحاسبة",
    "مكتبة",
];

fn named(name: &str) -> Document {
    Document {
        id: name.into(),
        name: name.into(),
        ..Document::default()
    }
}

fn index(names: &[&str]) -> Index {
    Index::new(names.iter().map(|n| named(n)))
}

fn ids<'a>(index: &'a Index, query: &str) -> Vec<&'a str> {
    index
        .search(query, 60)
        .into_iter()
        .map(|hit| hit.id)
        .collect()
}

fn sorted<'a>(index: &'a Index, query: &str) -> Vec<&'a str> {
    let mut ids = ids(index, query);
    ids.sort_unstable();
    ids
}

/// The name with matched parts in brackets.
fn marked(hit: &Hit) -> String {
    let mut text: Vec<u16> = hit.id.encode_utf16().collect();
    for part in hit.name_matches.iter().rev() {
        text.insert(part.start + part.length, u16::from(b']'));
        text.insert(part.start, u16::from(b'['));
    }
    String::from_utf16(&text).unwrap()
}

#[track_caller]
fn finds_first(index: &Index, cases: &[(&str, &str)]) {
    for (query, expected) in cases {
        assert_eq!(ids(index, query).first(), Some(expected), "for {query:?}");
    }
}

#[test]
fn finds_the_right_app_first() {
    finds_first(
        &index(&LIBRARY),
        &[
            ("discord", "Discord"),
            ("DISC", "Discord"),
            ("vsc", "Visual Studio Code"),
            ("dbd", "Dead by Daylight"),
            ("mw", "Call of Duty: Modern Warfare"),
            ("bo6", "Call of Duty: Black Ops 6"),
            ("vs", "Visual Studio 2022"),
            ("tf2", "Team Fortress 2"),
            ("code", "Visual Studio Code"),
            ("vscode", "Visual Studio Code"),
            ("studio code", "Visual Studio Code"),
            ("code visual", "Visual Studio Code"),
            ("gchrome", "Google Chrome"),
            ("davinci resolve", "DaVinciResolve"),
            ("resolve", "DaVinciResolve"),
            ("dvr", "DaVinciResolve"),
            ("7zip", "7-Zip File Manager"),
            ("7 zip", "7-Zip File Manager"),
            ("7-zip", "7-Zip File Manager"),
            ("zip", "7-Zip File Manager"),
            ("obs", "obs64"),
            ("pot player", "PotPlayer 64 bit"),
            ("potplayer", "PotPlayer 64 bit"),
            ("battlenet", "Battle.net"),
            ("battle.net", "Battle.net"),
            ("clancys", "Tom Clancy's Rainbow Six Siege"),
            ("clancy's", "Tom Clancy's Rainbow Six Siege"),
            ("pokemon", "Pokémon TCG Live"),
            ("POKÉMON", "Pokémon TCG Live"),
            ("notepad++", "Notepad++"),
            ("notepad", "Notepad"),
            ("wa", "WhatsApp"),
        ],
    );
}

#[test]
fn forgives_typing_errors() {
    finds_first(
        &index(&LIBRARY),
        &[
            ("discrod", "Discord"),
            ("photshop", "Adobe Photoshop 2025"),
            ("phtoshop", "Adobe Photoshop 2025"),
            ("photohsop", "Adobe Photoshop 2025"),
            ("spotfy", "Spotify"),
            ("spottify", "Spotify"),
            ("chorme", "Google Chrome"),
            ("fierfox", "Firefox"),
            ("stean", "Steam"),
            ("exel", "Excel"),
            ("wrod", "Word"),
            ("siscord", "Discord"),
            ("nvida", "NVIDIA App"),
            ("malwarebits", "Malwarebytes"),
            ("davinci resovle", "DaVinciResolve"),
            ("visaul stuido", "Visual Studio 2022"),
        ],
    );
}

#[test]
fn finds_nothing() {
    let index = index(&LIBRARY);
    for query in [
        "xyzzy",
        "qqqq",
        "discord chrome",
        "dscrd steam",
        "...",
        "",
        "   ",
    ] {
        assert!(ids(&index, query).is_empty(), "for {query:?}");
    }
}

#[test]
fn better_kinds_of_matches_always_come_first() {
    // One document per kind, in the documented order. The worse ones get the full boost, which must not help them.
    let document = |id: &str, name: &str, boost| Document {
        id: id.into(),
        boost,
        ..named(name)
    };
    let documents = [
        document("exact", "Abcd", 0.0),
        document("prefix", "Abcdef Tool", 0.0),
        document("acronym", "Alpha Bravo Charlie Delta", 0.2),
        document("word", "Tool Abcdef", 0.3),
        document("inside", "Toolabcd", 0.5),
        Document {
            keywords: vec!["abcd".into()],
            ..document("keyword", "Keyword", 1.0)
        },
        Document {
            publisher: Some("Abcd Inc".into()),
            ..document("publisher", "Publisher", 0.7)
        },
        document("scattered", "Axbcyd", 1.0),
        document("typo", "Abce", 1.0),
    ];
    let index = Index::new(documents.iter().rev().cloned());
    assert_eq!(
        ids(&index, "abcd"),
        [
            "exact",
            "prefix",
            "acronym",
            "word",
            "inside",
            "keyword",
            "publisher"
        ]
    );
    assert_eq!(
        ids(&Index::new(documents[7..].to_vec()), "abcd"),
        ["scattered"]
    );
    assert_eq!(ids(&Index::new(documents[8..].to_vec()), "abcd"), ["typo"]);
}

#[test]
fn boost_decides_between_similar_matches_only() {
    let boosted = |(name, boost)| Document {
        boost,
        ..named(name)
    };
    let index = Index::new(
        [
            ("Studio One", 0.0),
            ("Studio Two", 0.4),
            ("OBS Studio", 1.0),
        ]
        .map(boosted),
    );
    assert_eq!(
        ids(&index, "studio"),
        ["Studio Two", "Studio One", "OBS Studio"]
    );
}

#[test]
fn initials_work_with_and_without_the_parts_of_words() {
    let index = index(&["DaVinci Resolve", "Silent Hill 2", "PowerPoint"]);
    for (query, expected) in [
        ("dr", "DaVinci Resolve"),
        ("dvr", "DaVinci Resolve"),
        ("sh", "Silent Hill 2"),
        ("sh2", "Silent Hill 2"),
        ("pp", "PowerPoint"),
    ] {
        assert_eq!(ids(&index, query), [expected], "for {query:?}");
    }
}

#[test]
fn steam_finds_steam_and_no_noise() {
    assert_eq!(ids(&index(&LIBRARY), "steam"), ["Steam"]);
}

#[test]
fn two_letters_do_not_list_every_name_that_contains_them() {
    assert_eq!(
        sorted(&index(&LIBRARY), "no"),
        ["Notepad", "Notepad++", "OneNote", "Sticky Notes"]
    );
    assert_eq!(ids(&index(&["Excel", "Word"]), "ce"), ["Excel"]);
}

#[test]
fn every_word_has_to_match_somewhere() {
    let document =
        |id: &str, name: &str, publisher: &str, category: &str, keywords: &[&str]| Document {
            id: id.into(),
            publisher: Some(publisher.into()),
            category: Some(category.into()),
            keywords: keywords.iter().map(|k| (*k).into()).collect(),
            ..named(name)
        };
    let index = Index::new([
        document(
            "word",
            "Word",
            "Microsoft Corporation",
            "Productivity",
            &["winword", "document"],
        ),
        document(
            "wordpad",
            "WordPad",
            "Microsoft Corporation",
            "Productivity",
            &[],
        ),
        document(
            "edge",
            "Microsoft Edge",
            "Microsoft Corporation",
            "Internet",
            &["browser"],
        ),
        document(
            "chrome",
            "Google Chrome",
            "Google LLC",
            "Internet",
            &["browser"],
        ),
    ]);
    assert_eq!(ids(&index, "microsoft word"), ["word", "wordpad"]);
    assert_eq!(ids(&index, "browser microsoft"), ["edge"]);
    assert_eq!(sorted(&index, "browser"), ["chrome", "edge"]);
    assert_eq!(sorted(&index, "internet"), ["chrome", "edge"]);
    assert_eq!(ids(&index, "winword"), ["word"]);
    assert!(ids(&index, "chrome productivity").is_empty());
    assert!(index.search("winword", 60)[0].name_matches.is_empty());
}

#[test]
fn a_word_of_its_own_beats_the_same_word_inside_another() {
    assert_eq!(
        ids(&index(&["RGBFusion", "Autodesk Fusion"]), "fusion"),
        ["Autodesk Fusion", "RGBFusion"]
    );
}

#[test]
fn arabic_spelling_variants_match() {
    finds_first(
        &index(&LIBRARY),
        &[
            ("القران", "القرآن الكريم"),
            ("كريم", "القرآن الكريم"),
            ("مذكره", "مُذكّرة أحمد"),
            ("احمد", "مُذكّرة أحمد"),
            ("الاله الحاسبه", "الآلة الحاسبة"),
            ("مكـــتبة", "مكتبة"),
            ("مكتبه", "مكتبة"),
        ],
    );
}

#[test]
fn latin_names_are_found_with_the_arabic_layout_on() {
    finds_first(
        &index(&LIBRARY),
        &[
            ("ؤاقخةث", "Google Chrome"),
            ("سفثشة", "Steam"),
            ("يهسؤخقي", "Discord"),
            ("لاشففمث", "Battle.net"),     // the B key
            ("لاشففمثزىثف", "Battle.net"), // . is on the ز key
            ("لهفاعلا", "GitHub Desktop"), // G, then B
            ("رسؤ", "Visual Studio Code"),
            ("يهسؤقخي", "Discord"), // wrong layout and a typo
        ],
    );
}

#[test]
fn lam_alef_is_also_read_as_g_and_h() {
    assert_eq!(
        ids(&index(&["NightLight", "Nib"]), "ىهلافمهلاف"),
        ["NightLight"]
    );
}

#[test]
fn arabic_names_are_found_with_the_latin_layout_on() {
    finds_first(
        &index(&LIBRARY),
        &[("hgrvNk", "القرآن الكريم"), ("l;jfm", "مكتبة")],
    ); // Shift+N is آ
}

#[test]
fn the_literal_reading_wins_when_both_match() {
    let both = index(&["سفثشة", "Steam", "Steam Link"]);
    let hits = both.search("سفثشة", 60);
    assert_eq!(
        hits.iter().map(|h| h.id).collect::<Vec<_>>(),
        ["سفثشة", "Steam", "Steam Link"]
    );
    assert!(hits[0].score > hits[1].score && hits[1].score > hits[2].score);
    // A Latin query that finds something is never reinterpreted.
    assert_eq!(ids(&index(&["Lib", "مهلا"]), "lib"), ["Lib"]);
    assert_eq!(ids(&index(&["Other", "مهلا"]), "lib"), ["مهلا"]);
}

#[test]
fn arabic_words_are_not_read_as_another_layout() {
    // Read as Latin keys, this one falls apart into single letters.
    assert!(ids(&index(&LIBRARY), "كروم").is_empty());
    // These use keys with punctuation: "r,rg", "jd; j,;", "td]d,", ",js".
    let index = index(&[
        "RGBFusion",
        "Rockstar Games Launcher",
        "vJoy Device List",
        "Click to Do",
        "Node.js",
        "TikTok",
    ]);
    for word in ["قوقل", "تيك توك", "فيديو", "وتس"] {
        assert!(ids(&index, word).is_empty(), "for {word:?}");
    }
}

#[test]
fn names_are_found_with_the_layout_of_another_alphabet_on() {
    finds_first(
        &index(&["Google Chrome", "Телеграм", "Відео", "Steam"]),
        &[
            ("сркщьу", "Google Chrome"), // Russian
            ("ψηρομε", "Google Chrome"), // Greek
            ("בירםצק", "Google Chrome"), // Hebrew
            ("ntktuhfv", "Телеграм"),
            ("dsl", "Відео"), // Ukrainian: і is on the s key
        ],
    );
}

#[test]
fn another_layout_is_not_guessed_when_the_text_itself_matches() {
    assert_eq!(ids(&index(&["Ntktuhfv", "Телеграм"]), "теле"), ["Телеграм"]);
}

#[test]
fn two_signs_are_a_word_wherever_they_stand() {
    assert_eq!(
        sorted(
            &index(&["QQ音乐", "网易云音乐", "音乐标签", "微信"]),
            "音乐"
        ),
        ["QQ音乐", "网易云音乐", "音乐标签"]
    );
    assert_eq!(
        sorted(&index(&["お絵描き", "絵本", "Word"]), "絵"),
        ["お絵描き", "絵本"]
    );
}

#[test]
fn both_japanese_alphabets_match() {
    for query in ["めも", "ﾒﾓ", "メモ"] {
        assert_eq!(
            ids(&index(&["メモ帳", "Word"]), query),
            ["メモ帳"],
            "for {query:?}"
        );
    }
}

#[test]
fn well_known_apps_answer_to_other_names() {
    const CHROME: &str = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    let apps = [
        AppIdentity {
            name: "Google Chrome",
            target_path: Some(CHROME),
            ..Default::default()
        },
        AppIdentity {
            name: "My Web Page",
            target_path: Some(CHROME),
            arguments: Some("--app-id=abc"),
            ..Default::default()
        },
        AppIdentity {
            name: "WhatsApp",
            package_family_name: Some("5319275A.WhatsAppDesktop_cv1g1gvanyjgm"),
            ..Default::default()
        },
        AppIdentity {
            name: "Settings",
            package_family_name: Some("windows.immersivecontrolpanel_cw5n1h2txyewy"),
            ..Default::default()
        },
        AppIdentity {
            name: "File Explorer",
            ..Default::default()
        },
    ];
    let keywords = |app: &AppIdentity| aliases_for(app).iter().map(|k| (*k).into()).collect();
    let index = Index::new(apps.iter().map(|app| Document {
        keywords: keywords(app),
        ..named(app.name)
    }));
    for (query, expected) in [
        ("متصفح", "Google Chrome"),
        ("browser", "Google Chrome"),
        ("واتس", "WhatsApp"),
        ("الاعدادات", "Settings"),
        ("this pc", "File Explorer"),
    ] {
        assert_eq!(ids(&index, query), [expected], "for {query:?}");
    }
}

#[test]
fn explorer_answers_to_its_english_name_on_every_windows() {
    let app = AppIdentity {
        name: "エクスプローラー",
        aumid: Some("Microsoft.Windows.Explorer"),
        ..Default::default()
    };
    assert!(aliases_for(&app).contains(&"file explorer"));
}

#[test]
fn matches_point_into_the_original_name() {
    for (query, name, expected) in [
        ("vis code", "Visual Studio Code", "[Vis]ual Studio [Code]"),
        ("vsc", "Visual Studio Code", "[V]isual [S]tudio [C]ode"),
        ("vscode", "Visual Studio Code", "[V]isual [S]tudio [Code]"),
        ("pokemon", "Pokémon TCG Live", "[Pokémon] TCG Live"),
        ("pokemon", "Poke\u{301}mon", "[Poke\u{301}mon]"),
        ("clancys", "Tom Clancy's Game", "Tom [Clancy's] Game"),
        ("battle net", "Battle.net", "[Battle].[net]"),
        ("تفاح", "أحب التُّفَّاح جداً", "أحب ال[تُّفَّاح] جداً"),
        ("القران", "القرآن الكريم", "[القرآن] الكريم"),
        ("strasse", "Große Straße", "Große [Straße]"),
        ("aeon", "Æon Flux", "[Æon] Flux"),
        ("spotfy", "Spotify", "[Spot]i[fy]"),
        ("discrod", "Discord", "[Discord]"),
        ("rocket", "🚀 Rocket League", "🚀 [Rocket] League"),
        ("tool tools", "Tools", "[Tools]"),
        ("ؤاقخةث", "Google Chrome", "Google [Chrome]"),
        (
            "bo6",
            "Call of Duty: Black Ops 6",
            "Call of Duty: [B]lack [O]ps [6]",
        ),
        ("ad", "Übung (Äd)", "Übung ([Äd])"),
    ] {
        let index = index(&[name]);
        let hits = index.search(query, 60);
        assert_eq!(
            hits.iter().map(marked).collect::<Vec<_>>(),
            [expected],
            "for {query:?}"
        );
    }
}

#[test]
fn equal_scores_are_ordered_by_name_whatever_the_input_order() {
    assert_eq!(
        ids(&index(&["Tool C", "Tool A", "Tool B"]), "tool"),
        ["Tool A", "Tool B", "Tool C"]
    );
    assert_eq!(
        ids(&index(&["Tool B", "Tool C", "Tool A"]), "tool"),
        ["Tool A", "Tool B", "Tool C"]
    );
}

/// Found by comparing with the C# version.
#[test]
fn names_with_emoji_are_ordered_by_character() {
    let same = |name: &str| Document {
        id: name.into(),
        keywords: vec!["tool".into()],
        ..named(name)
    };
    assert_eq!(
        ids(&Index::new(["🚀", "ﬁne"].map(same)), "tool"),
        ["ﬁne", "🚀"]
    );
}

#[test]
fn the_limit_is_respected() {
    let index = Index::new((0..200).map(|i| named(&format!("Tool {i:03}"))));
    assert_eq!(index.search("tool", 60).len(), 60);
    assert_eq!(
        index
            .search("tool", 2)
            .iter()
            .map(|h| h.id)
            .collect::<Vec<_>>(),
        ["Tool 000", "Tool 001"]
    );
    assert!(index.search("tool", 0).is_empty());
}

#[test]
fn strange_documents_and_queries_are_survived() {
    assert!(Index::default().search("a", 60).is_empty());
    let long = format!("{} b", "a".repeat(500));
    let index = Index::new([
        Document {
            id: "1".into(),
            publisher: Some(String::new()),
            category: Some(String::new()),
            boost: f64::NAN,
            ..named("")
        },
        Document {
            id: "2".into(),
            keywords: vec![String::new(), "rocket".into()],
            boost: 5.0,
            ..named("🚀🚀")
        },
        Document {
            id: "3".into(),
            boost: -1.0,
            ..named(&long)
        },
    ]);
    assert_eq!(ids(&index, "rocket"), ["2"]);
    assert_eq!(ids(&index, &"a".repeat(5000)), ["3"]);
    for query in [
        "لا ".repeat(60),
        format!("{} {}", "x".repeat(40), "y".repeat(40)),
        "🚀".repeat(150),
    ] {
        assert!(ids(&index, &query).is_empty());
    }
}

/// In place of the C# test that rebuilds during a search: an index never changes, so threads can only see a whole one.
#[test]
fn an_index_can_be_shared_between_threads() {
    let index = index(&LIBRARY);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| assert_eq!(ids(&index, "steam"), ["Steam"]));
        }
    });
}
