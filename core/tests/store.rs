//! What NaRa offers to install.

#![allow(clippy::unwrap_used)]

use nara_core::language::Language;
use nara_core::store::{Offer, SHELF, find};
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
