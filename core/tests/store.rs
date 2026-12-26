//! What NaRa offers to install, and how it is found.

#![allow(clippy::unwrap_used)]

use nara_core::language::Language;
use nara_core::store::*;
use std::collections::HashSet;

fn offers() -> Vec<&'static Offer> {
    SHELF.iter().flat_map(|section| section.offers).collect()
}

fn assert_no_two(texts: impl Iterator<Item = &'static str>) {
    let mut known = HashSet::new();
    let twice: Vec<_> = texts.filter(|t| !known.insert(t.to_lowercase())).collect();
    assert_eq!(twice, [""; 0]);
}

#[test]
fn every_section_has_a_name_of_its_own_and_offers() {
    assert_eq!((SHELF.len(), offers().len()), (8, 53));
    assert!(SHELF.iter().all(|s| !s.offers.is_empty()));
    assert_no_two(SHELF.iter().map(|s| s.name));
}

/// Publisher.Name, as WinGet writes it: 2 to 8 parts without spaces.
#[test]
fn ids_are_well_formed_and_nothing_is_offered_twice() {
    for offer in offers() {
        match offer.store_page {
            Some(page) => {
                let expected = format!("ms-windows-store://pdp/?ProductId={}", offer.id);
                assert_eq!(page, expected);
            }
            None => {
                let parts: Vec<_> = offer.id.split('.').collect();
                assert!((2..=8).contains(&parts.len()), "{}", offer.id);
                let is_plain = |part: &&str| {
                    !part.is_empty() && !part.contains(|c: char| r#"\/:*?"<>| "#.contains(c))
                };
                assert!(parts.iter().all(is_plain), "{}", offer.id);
            }
        }
        assert_eq!(find(&offer.id.to_uppercase()), Some(offer));
    }
    assert_eq!(find("Valve"), None);
    assert_no_two(offers().iter().map(|o| o.id));
    assert_no_two(offers().iter().map(|o| o.name));
    assert_no_two(offers().iter().map(|o| o.text));
}

#[test]
fn texts_are_one_short_line() {
    for offer in offers() {
        assert!(!offer.name.trim().is_empty());
        assert!((5..=45).contains(&offer.text.len()), "{}", offer.text);
        assert_eq!(offer.text.trim().trim_end_matches('.'), offer.text);
    }
}

#[test]
fn a_white_letter_is_readable_on_every_color() {
    // As WCAG defines it.
    let channel = |color: &str, at: usize| {
        let value = u8::from_str_radix(&color[at..at + 2], 16).unwrap();
        let value = f64::from(value) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    for Offer { name, color, .. } in offers() {
        assert!(color.len() == 7 && color.starts_with('#'), "{name}");
        let light =
            0.2126 * channel(color, 1) + 0.7152 * channel(color, 3) + 0.0722 * channel(color, 5);
        let contrast = 1.05 / (light + 0.05);
        assert!(contrast >= 3.0, "{name} {color} {contrast:.2}");
    }
}

#[test]
fn everything_is_translated() {
    let texts = SHELF
        .iter()
        .map(|s| s.name)
        .chain(offers().into_iter().map(|o| o.text));
    for text in texts {
        let arabic = Language::Arabic.text(text);
        assert_ne!(arabic, text);
        // Windows would show such a text from left to right.
        assert!(
            !arabic.starts_with(|c: char| c.is_ascii_alphanumeric()),
            "{arabic}"
        );
    }
}

fn app(id: &str, name: &str) -> StoreApp {
    StoreApp {
        id: id.into(),
        name: name.into(),
        installed: None,
    }
}

#[test]
fn the_name_that_was_typed_comes_first() {
    let found = vec![
        app("A.Tracker", "Discord History Tracker"),
        app("B.Bot", "MyDiscordBot"),
        app("C.Tag", "Chat"),
        app("D.Discord", "Discord"),
        app("E.Word", "Better Discord"),
        app("d.discord", "Discord"),
    ];
    let ids = |most| -> Vec<_> {
        let ordered = order(found.clone(), "discord", most).into_iter();
        ordered.map(|a| a.id).collect()
    };
    let expected = ["D.Discord", "A.Tracker", "E.Word", "B.Bot", "C.Tag"];
    assert_eq!(ids(10), expected);
    assert_eq!(ids(1), expected[..1]);
}

#[test]
fn errors_say_what_happened() {
    for (status, error, installer, expected) in [
        ("InstallError", 0, 1223, "It was cancelled."),
        ("InstallError", 0x8A15010C, 0, "It was cancelled."),
        (
            "InstallError",
            0x8A150105,
            5,
            "There is not enough space on the drive.",
        ),
        (
            "DownloadError",
            0x8A150008,
            0,
            "The download didn't finish. Check your internet connection and try again.",
        ),
        (
            "DownloadError",
            0x8A150011,
            0,
            "The downloaded file is not the one the maker announced, so it was not opened. Try again in a day or two.",
        ),
        (
            "DownloadError",
            0x800700E1,
            0,
            "Windows or your virus scanner blocked the downloaded file, so it was not opened.",
        ),
        (
            "InstallError",
            0x8A150056,
            0,
            "This app can't be installed while NaRa runs as administrator. Start NaRa normally and try again.",
        ),
        (
            "InstallError",
            0x8A150006,
            2,
            "The app's own setup stopped with error 2.",
        ),
        (
            "InternalError",
            0x80004005,
            0,
            "Windows reports error 0x80004005.",
        ),
        ("InternalError", 0, 0, "The installation didn't finish."),
    ] {
        let error = StoreError::explain(status, error, installer);
        assert_eq!(error.text(Language::English), expected);
    }
}

#[test]
fn a_missing_restart_is_no_failure() {
    for (error, installer, expected) in [
        (0, 0, false),
        (0, 3010, true),
        (0x8A150006, 1641, true),
        (0x8A15010B, 0, true),
        (0x8A150006, 1603, false),
    ] {
        assert_eq!(is_restart(error, installer), expected);
    }
}

#[test]
fn words_belong_to_apps_that_are_offered() {
    assert!(WORDS.iter().all(|(id, _)| find(id).is_some()));
    assert_no_two(WORDS.iter().map(|(id, _)| *id));
}

#[test]
fn the_shelf_is_found_by_what_its_apps_do() {
    for (typed, id) in [
        ("browser", "Google.Chrome"),
        ("متصفح", "Mozilla.Firefox"),
        ("واتساب", "9NKSQGP7F2NH"),
        ("whatsapp", "9NKSQGP7F2NH"),
        ("ديسكورد", "Discord.Discord"),
        ("discrod", "Discord.Discord"),
        ("فك الضغط", "7zip.7zip"),
        ("ألعاب", "Valve.Steam"),
        ("password", "Bitwarden.Bitwarden"),
    ] {
        assert!(on_shelf(typed).contains(&id), "{typed}");
    }
}

#[test]
fn letters_from_the_wrong_layout_become_a_name() {
    assert_eq!(for_winget("سفثشة"), "steam");
    assert_eq!(for_winget("steam"), "steam");
    assert!(on_shelf("سفثشة").contains(&"Valve.Steam"));
    assert!(on_shelf("zzqqxx").is_empty());
}
