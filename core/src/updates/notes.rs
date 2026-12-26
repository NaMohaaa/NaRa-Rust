//! Turns the text of a GitHub release into plain text for the update window. Parts that only help people who download by hand are
//! left out: everything below a heading in `LEFT_OUT`, up to the next heading of the same or a higher level.

use crate::chars;
use crate::pattern::Pattern;
use std::borrow::Cow;

const LONGEST_SOURCE: usize = 40_000;
const LONGEST_TEXT: usize = 4_000;

const LEFT_OUT: [&str; 3] = ["Install", "Is it the real file?", "SHA-256"];

pub fn to_text(markdown: &str) -> String {
    let source = with_plain_line_ends(chars::first(markdown, LONGEST_SOURCE));
    let source = COMMENT.replace(&source, "");

    let mut text = String::new();
    let mut length = 0;
    let mut left_out_level = 0;
    let mut is_code = false;
    let mut has_gap = false;
    for raw in source.split('\n') {
        if raw.trim_start().starts_with("```") {
            is_code = !is_code;
            continue;
        }
        let line = chars::first(raw, LONGEST_TEXT).trim_end();
        let line = if is_code {
            line.to_owned()
        } else if let Some([signs, title]) = HEADING.groups(line) {
            let level = signs.len();
            let title = inline(title.trim_end_matches(['#', ' ']));
            if left_out_level > 0 && level > left_out_level {
                continue;
            }
            let is_left_out = LEFT_OUT
                .iter()
                .any(|t| chars::same_ignoring_case(t, &title));
            left_out_level = if is_left_out { level } else { 0 };
            has_gap = true;
            title
        } else if RULE.is_match(line) {
            String::new()
        } else if let Some([indent, item]) = LIST_ITEM.groups(line) {
            format!("{indent}• {}", inline(item))
        } else {
            inline(line)
        };
        if left_out_level > 0 {
            continue;
        }

        if line.is_empty() {
            has_gap = true;
            continue;
        }
        if !text.is_empty() {
            let gap = if has_gap { "\n\n" } else { "\n" };
            text.push_str(gap);
            length += gap.len();
        }
        has_gap = false;
        let room = LONGEST_TEXT.saturating_sub(length);
        let part = chars::first(&line, room);
        text.push_str(part);
        if part.len() < line.len() {
            text.push('…');
            return text;
        }
        length += chars::length(&line);
    }
    text
}

/// What .NET counts as the end of a line.
fn with_plain_line_ends(text: &str) -> String {
    let is_end = |c| matches!(c, '\r' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}');
    text.replace("\r\n", "\n").replace(is_end, "\n")
}

/// What stands between backticks is meant literally, stars and all.
fn inline(line: &str) -> String {
    let parts = line.split('`').enumerate().map(|(at, part)| {
        if at % 2 == 1 {
            return Cow::Borrowed(part);
        }
        let part = IMAGE.replace(part, "");
        let part = LINK.replace(&part, "$1");
        let part = EMPHASIS.replace(&part, "$2");
        Cow::Owned(decode(&TAG.replace(&part, "")))
    });
    let text: String = parts.collect();
    let is_shown = |c: &char| !c.is_control() || *c == '\t';
    let text: String = text.chars().filter(is_shown).collect();
    text.trim_end().to_owned()
}

/// "&amp;", "&#38;" and "&#x26;". .NET knows all 253 names of HTML 4; here are those that somebody writes.
fn decode(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let sign = after
            .find([';', '&'])
            .filter(|&end| after[end..].starts_with(';'))
            .and_then(|end| Some((entity(&after[..end])?, end)));
        rest = if let Some((sign, end)) = sign {
            decoded.push(sign);
            &after[end + 1..]
        } else {
            decoded.push('&');
            after
        };
    }
    decoded.push_str(rest);
    decoded
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let hex = number.strip_prefix(['x', 'X']);
        let digits = hex.unwrap_or(number);
        let radix = if hex.is_some() { 16 } else { 10 };
        let is_number = !digits.is_empty() && digits.chars().all(|c| c.is_digit(radix));
        let number = is_number.then(|| u32::from_str_radix(digits, radix).ok())??;
        return char::from_u32(number);
    }
    NAMED
        .iter()
        .find(|(n, _)| *n == name)
        .map(|&(_, sign)| sign)
}

const NAMED: [(&str, char); 26] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("nbsp", '\u{A0}'),
    ("copy", '©'),
    ("reg", '®'),
    ("trade", '™'),
    ("hellip", '…'),
    ("mdash", '—'),
    ("ndash", '–'),
    ("lsquo", '‘'),
    ("rsquo", '’'),
    ("ldquo", '“'),
    ("rdquo", '”'),
    ("laquo", '«'),
    ("raquo", '»'),
    ("bull", '•'),
    ("middot", '·'),
    ("times", '×'),
    ("larr", '←'),
    ("rarr", '→'),
    ("deg", '°'),
    ("lrm", '\u{200E}'),
    ("rlm", '\u{200F}'),
];

static HEADING: Pattern = Pattern::case_sensitive(&[r"^ {0,3}(#{1,6})\s+(.*)$"]);
static LIST_ITEM: Pattern = Pattern::case_sensitive(&[r"^(\s*)[-*+]\s+(?:\[[ xX]\]\s+)?(.*)$"]);
static RULE: Pattern = Pattern::case_sensitive(&[r"^\s*([-*_])(\s*\1){2,}\s*$"]);
static COMMENT: Pattern = Pattern::case_sensitive(&[r"(?s)<!--.*?(-->|\z)"]);
static TAG: Pattern = Pattern::case_sensitive(&[r"</?[a-zA-Z][^<>]*>"]);
static IMAGE: Pattern = Pattern::case_sensitive(&[r"!\[[^\[\]]*\]\([^()]*\)"]);
static LINK: Pattern = Pattern::case_sensitive(&[r"\[([^\[\]]+)\]\([^()]*\)"]);
static EMPHASIS: Pattern =
    Pattern::case_sensitive(&[r"(?<![\w*])(\*{1,3}|_{1,3})(?=[^\s*_])(.+?)(?<=\S)\1(?![\w*])"]);

#[cfg(test)]
mod tests {
    #[test]
    fn all_patterns_compile() {
        use super::*;
        let all = [
            &HEADING, &LIST_ITEM, &RULE, &COMMENT, &TAG, &IMAGE, &LINK, &EMPHASIS,
        ];
        assert!(all.iter().all(|p| p.compiles()));
    }
}
