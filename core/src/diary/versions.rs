//! Version numbers as programs write them: "v2.1", "2, 1, 0, 0", "1.1.0+c711620".

use crate::chars;

const LONGEST_SHOWN: usize = 40;

/// False when both mean the same version in another notation, and when one of them says nothing.
pub fn differ(a: Option<&str>, b: Option<&str>) -> bool {
    let (a, b) = (numbers(a), numbers(b));
    !a.is_empty() && !b.is_empty() && a != b
}

/// For people: without quotes, a "v" in front and the id of the build. `None` if that says nothing, like "0.0.0.0".
pub fn show(version: Option<&str>) -> Option<String> {
    let text = main(version).trim_matches([' ', '"', '\'']);
    let number = text.strip_prefix(['v', 'V']);
    let text = number
        .filter(|n| n.starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or(text);
    if text.chars().all(|c| matches!(c, '0' | '.')) {
        return None;
    }
    let shown = chars::first(text, LONGEST_SHOWN);
    Some(if shown.len() < text.len() {
        format!("{shown}…")
    } else {
        shown.into()
    })
}

/// "2.1.0.0" is 2.1.
fn numbers(version: Option<&str>) -> Vec<&str> {
    let mut numbers: Vec<_> = main(version)
        .split(|c: char| !c.is_ascii_digit())
        .filter(|number| !number.is_empty())
        .map(|number| number.trim_start_matches('0'))
        .collect();
    while numbers.len() > 1 && numbers.last().is_some_and(|n| n.is_empty()) {
        numbers.pop();
    }
    numbers
}

/// What follows a plus sign names the build, not the version.
fn main(version: Option<&str>) -> &str {
    let version = version.unwrap_or_default();
    version.split_once('+').map_or(version, |(main, _)| main)
}
