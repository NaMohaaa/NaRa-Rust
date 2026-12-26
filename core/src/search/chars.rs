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

/// One character for one, whatever the language of Windows.
pub fn to_lower(c: char) -> char {
    single(c, c.to_lowercase())
}

fn to_upper(c: char) -> char {
    single(c, c.to_uppercase())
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
