//! What .NET says about a character, where Rust's own answer is another one.

use std::cmp::Ordering;
use unicode_general_category::{GeneralCategory as Category, get_general_category};

/// .NET looks at UTF-16 units, so a character beyond the first 65,536 is two halves to it, and those are no letters.
fn category(c: char) -> Category {
    if c.len_utf16() == 1 {
        get_general_category(c)
    } else {
        Category::Surrogate
    }
}

/// Narrower than `char::is_alphabetic`, which counts vowel signs and Roman numerals too.
pub fn is_letter(c: char) -> bool {
    use Category::{
        LowercaseLetter, ModifierLetter, OtherLetter, TitlecaseLetter, UppercaseLetter,
    };
    c.is_ascii_alphabetic()
        || (!c.is_ascii()
            && matches!(
                category(c),
                LowercaseLetter | ModifierLetter | OtherLetter | TitlecaseLetter | UppercaseLetter
            ))
}

pub fn is_lower(c: char) -> bool {
    c.is_ascii_lowercase() || (!c.is_ascii() && category(c) == Category::LowercaseLetter)
}

pub fn is_upper(c: char) -> bool {
    c.is_ascii_uppercase() || (!c.is_ascii() && category(c) == Category::UppercaseLetter)
}

pub fn is_digit(c: char) -> bool {
    c.is_ascii_digit() || (!c.is_ascii() && category(c) == Category::DecimalNumber)
}

/// The same digit as an ASCII one. Unicode keeps the ten digits of every script together and in order.
pub fn ascii_digit(c: char) -> char {
    let before = (1..10u32)
        .take_while(|back| char::from_u32(c as u32 - back).is_some_and(is_digit))
        .count();
    char::from(b'0' + before as u8)
}

/// Accents, vowel signs and invisible formatting.
pub fn is_mark_or_format(c: char) -> bool {
    use Category::{EnclosingMark, Format, NonspacingMark, SpacingMark};
    !c.is_ascii()
        && matches!(
            category(c),
            EnclosingMark | Format | NonspacingMark | SpacingMark
        )
}

/// Signs without a width, some of which turn the direction of writing around.
pub fn is_invisible(c: char) -> bool {
    // Marks that only choose how the sign before them looks.
    let is_selector = matches!(
        c,
        '\u{034F}' | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}' | '\u{FE00}'..='\u{FE0F}' | '\u{E0000}'..='\u{E0FFF}'
    );
    is_selector || get_general_category(c) == Category::Format
}

/// Looks like a space, and is one or is not.
pub fn is_empty_sign(c: char) -> bool {
    let is_blank_letter = matches!(
        c,
        '\u{115F}' | '\u{1160}' | '\u{2800}' | '\u{3164}' | '\u{FFA0}'
    );
    is_blank_letter || c.is_whitespace() || c.is_control()
}

/// One character for one, whatever the language of Windows.
pub fn to_lower(c: char) -> char {
    single(c, c.to_lowercase())
}

/// Only for comparing. .NET leaves "ı" and "ſ" alone, because their capitals are the ones of "i" and "s" as well, and it knows the
/// capitals of the Greek letters with iota, which Rust spells with two characters.
fn to_upper(c: char) -> char {
    match c {
        'ı' | 'ſ' => c,
        '\u{1F80}'..='\u{1F87}' | '\u{1F90}'..='\u{1F97}' | '\u{1FA0}'..='\u{1FA7}' => moved(c, 8),
        '\u{1FB3}' | '\u{1FC3}' | '\u{1FF3}' => moved(c, 9),
        _ => single(c, c.to_uppercase()),
    }
}

fn moved(c: char, by: u32) -> char {
    char::from_u32(c as u32 + by).unwrap_or(c)
}

fn single(c: char, mut mapped: impl Iterator<Item = char>) -> char {
    match (mapped.next(), mapped.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

/// By UTF-16 units, as .NET's `Ordinal` does.
pub fn compare(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// By whole characters, as .NET's `OrdinalIgnoreCase` does: here an emoji comes after "ﬁ", in `compare` before it.
pub fn compare_ignoring_case(a: &str, b: &str) -> Ordering {
    a.chars().map(to_upper).cmp(b.chars().map(to_upper))
}

pub fn lower(text: &str) -> String {
    text.chars().map(to_lower).collect()
}

/// Two texts are the same without case when these are equal.
pub fn upper(text: &str) -> String {
    text.chars().map(to_upper).collect()
}

/// .NET counts in UTF-16 units, so every rule about lengths does.
pub fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Its beginning, of at most this length.
pub fn first(text: &str, longest: usize) -> &str {
    let mut length = 0;
    let mut signs = text.char_indices();
    let end = signs.find(|(_, c)| {
        length += c.len_utf16();
        length > longest
    });
    end.map_or(text, |(at, _)| &text[..at])
}

pub fn is_letter_or_digit(c: char) -> bool {
    is_letter(c) || is_digit(c)
}

pub fn is_nonspacing_mark(c: char) -> bool {
    !c.is_ascii() && category(c) == Category::NonspacingMark
}

pub fn same_ignoring_case(a: &str, b: &str) -> bool {
    a.chars().map(to_upper).eq(b.chars().map(to_upper))
}

pub fn starts_ignoring_case(text: &str, start: &str) -> bool {
    let mut rest = text.chars().map(to_upper);
    start.chars().map(to_upper).all(|c| rest.next() == Some(c))
}

/// What comes after `start`, if the text begins with it.
pub fn rest_ignoring_case<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let mut rest = text.chars();
    let is_start = start
        .chars()
        .all(|c| rest.next().map(to_upper) == Some(to_upper(c)));
    is_start.then_some(rest.as_str())
}

pub fn ends_ignoring_case(text: &str, end: &str) -> bool {
    let mut rest = text.chars().rev().map(to_upper);
    end.chars()
        .rev()
        .map(to_upper)
        .all(|c| rest.next() == Some(c))
}

pub fn contains_ignoring_case(text: &str, part: &str) -> bool {
    upper(text).contains(&upper(part))
}

/// Nothing but spaces, or nothing at all.
pub fn is_blank(text: Option<&str>) -> bool {
    text.is_none_or(|t| t.trim().is_empty())
}
