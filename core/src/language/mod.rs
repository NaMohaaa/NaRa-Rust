//! The language of the interface. The English text in the code is the key, so that the code stays readable and a text without a
//! translation still says something. What goes into the log is English.

mod dates;

pub use dates::ClockTime;

use crate::chars;
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;
use time::Date;

/// Chosen once, before the first text is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    Arabic,
}

/// Something that is put into a text.
#[derive(Clone, Copy, Debug)]
pub enum Value<'a> {
    Text(&'a str),
    Number(i64),
}

#[derive(Deserialize)]
struct Table {
    texts: HashMap<String, String>,
    /// Under the English plural: the forms for 1, 2, 3 to 10, 11 to 99 and for whole hundreds.
    counts: HashMap<String, [String; 5]>,
}

/// Only read when somebody asks for Arabic. A test makes sure that it can be read.
static ARABIC: LazyLock<Option<Table>> = LazyLock::new(|| serde_json::from_str(ARABIC_TABLE).ok());

/// For the page, which has texts of its own.
pub const ARABIC_TABLE: &str = include_str!("arabic.json");

/// As they are called in the Gulf and in Egypt.
const ARABIC_MONTHS: [&str; 12] = [
    "يناير",
    "فبراير",
    "مارس",
    "أبريل",
    "مايو",
    "يونيو",
    "يوليو",
    "أغسطس",
    "سبتمبر",
    "أكتوبر",
    "نوفمبر",
    "ديسمبر",
];

// First strong isolate … pop: what is between them keeps its own direction and does not disturb the rest of the sentence.
const ISOLATE: char = '\u{2068}';
const END_ISOLATE: char = '\u{2069}';
// Invisible letters. Windows takes the direction of a text from its first letter, and its text engine does not isolate a dot or a
// bracket at the edge of a name ("Discord Inc.") unless there is a letter on both sides of it.
pub const RIGHT_TO_LEFT: char = '\u{200F}';
pub const LEFT_TO_RIGHT: char = '\u{200E}';

impl Language {
    pub fn text(self, english: &str) -> &str {
        match self {
            Self::English => english,
            Self::Arabic => ARABIC
                .as_ref()
                .and_then(|table| table.texts.get(english))
                .map_or(english, String::as_str),
        }
    }

    /// With {0}, {1} … for the values.
    pub fn fill(self, english: &str, values: &[Value]) -> String {
        match self {
            Self::English => fill(english, values, Cow::Borrowed),
            Self::Arabic => fill_arabic(self.text(english), values),
        }
    }

    /// "25 December", for a date in a sentence.
    pub fn day_and_month(self, date: Date) -> String {
        let month = match self {
            Self::English => date.month().to_string(),
            Self::Arabic => ARABIC_MONTHS[usize::from(u8::from(date.month())) - 1].to_owned(),
        };
        format!("{} {month}", date.day())
    }

    /// A text about a number of things, which is always {0}: `count(3, "{0} app", "{0} apps", &[])`.
    pub fn count(self, count: i64, one: &str, many: &str, more: &[Value]) -> String {
        let values = [&[Value::Number(count)], more].concat();
        match self {
            Self::English => self.fill(if count == 1 { one } else { many }, &values),
            Self::Arabic => {
                let forms = ARABIC.as_ref().and_then(|table| table.counts.get(many));
                fill_arabic(forms.map_or(many, |forms| &forms[plural(count)]), &values)
            }
        }
    }
}

/// The plural rules of Unicode for Arabic.
fn plural(count: i64) -> usize {
    match count {
        1 => 0,
        2 => 1,
        _ => match count % 100 {
            3..=10 => 2,
            11.. => 3,
            _ => 4,
        },
    }
}

fn fill_arabic(text: &str, values: &[Value]) -> String {
    let filled = fill(text, values, |name| {
        let is_foreign = name
            .chars()
            .find(|&c| chars::is_letter(c))
            .is_some_and(|c| !('\u{590}'..='\u{8FF}').contains(&c));
        let edge = if is_foreign {
            LEFT_TO_RIGHT.to_string()
        } else {
            String::new()
        };
        Cow::Owned(format!("{ISOLATE}{edge}{name}{edge}{END_ISOLATE}"))
    });
    if filled.starts_with(|c: char| c == ISOLATE || c.is_ascii_digit()) {
        format!("{RIGHT_TO_LEFT}{filled}")
    } else {
        filled
    }
}

fn fill<'a>(text: &str, values: &[Value<'a>], name: impl Fn(&'a str) -> Cow<'a, str>) -> String {
    let mut filled = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let value = after
            .find('}')
            .and_then(|end| Some((values.get(after[..end].parse::<usize>().ok()?)?, end)));
        filled.push_str(&rest[..open]);
        rest = match value {
            Some((Value::Text(text), end)) => {
                filled.push_str(&name(text));
                &after[end + 1..]
            }
            Some((Value::Number(number), end)) => {
                filled.push_str(&number.to_string());
                &after[end + 1..]
            }
            None => {
                filled.push('{');
                after
            }
        };
    }
    filled.push_str(rest);
    filled
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Category;
    use crate::pattern::Pattern;
    use crate::storage::ImportError;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    static PLACEHOLDER: Pattern = Pattern::case_sensitive(&[r"\{\d\}"]);
    static ARABIC_LETTER: Pattern = Pattern::case_sensitive(&[r"[\u0600-\u06FF]"]);

    fn values(text: &str) -> BTreeSet<&str> {
        PLACEHOLDER.find_all(text).into_iter().collect()
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn translations_are_arabic_and_use_the_same_values() {
        let table = ARABIC.as_ref().unwrap();
        assert!(table.texts.len() > 500);
        for (english, arabic) in &table.texts {
            assert_eq!(values(english), values(arabic));
        }
        for (english, forms) in &table.counts {
            assert!(forms.iter().all(|f| ARABIC_LETTER.is_match(f)));
            assert!(forms[2..].iter().all(|f| values(f) == values(english)));
            // "One app" needs no digit.
            let others = |text| {
                values(text)
                    .into_iter()
                    .filter(|v| *v != "{0}")
                    .collect::<Vec<_>>()
            };
            assert!(forms[..2].iter().all(|f| others(f) == others(english)));
        }
    }

    /// Or somebody who uses NaRa in Arabic would read an English sentence.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn every_text_in_the_sources_is_translated() {
        static USED: Pattern = Pattern::case_sensitive(&[r#"\.(text|fill)\(\s*"([^"\\]|\\.)+""#]);
        let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        let mut texts: BTreeSet<String> = Category::ALL.iter().map(|c| c.name().into()).collect();
        let errors = [
            ImportError::NotAnExport,
            ImportError::Damaged,
            ImportError::TooNew,
        ];
        texts.extend(errors.iter().map(|e| e.text().unwrap().into()));
        while let Some(folder) = folders.pop() {
            for file in fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()) {
                if file.is_dir() {
                    folders.push(file);
                } else if !file.ends_with("language/mod.rs")
                    && file.extension().is_some_and(|e| e == "rs")
                {
                    let source = fs::read_to_string(file).unwrap();
                    let found = USED
                        .find_all(&source)
                        .into_iter()
                        .map(String::from)
                        .collect::<Vec<_>>();
                    let inner = |f: &String| f[f.find('"').unwrap() + 1..f.len() - 1].to_owned();
                    texts.extend(found.iter().map(|f| inner(f).replace("\\\"", "\"")));
                }
            }
        }
        assert!(texts.len() > 15, "{texts:?}");
        let table = ARABIC.as_ref().unwrap();
        let missing: Vec<_> = texts
            .iter()
            .filter(|t| !table.texts.contains_key(*t))
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn arabic_plurals() {
        let cases = [
            (1, 0),
            (2, 1),
            (3, 2),
            (10, 2),
            (11, 3),
            (99, 3),
            (0, 4),
            (100, 4),
            (102, 4),
            (103, 2),
            (111, 3),
            (1000, 4),
        ];
        for (count, form) in cases {
            assert_eq!(plural(count), form, "{count}");
        }
    }

    #[test]
    fn names_keep_their_direction_inside_a_sentence() {
        let paint = [Value::Text("Paint.NET (x64)")];
        assert_eq!(
            fill_arabic("تمت إضافة {0}.", &paint),
            "تمت إضافة \u{2068}\u{200E}Paint.NET (x64)\u{200E}\u{2069}."
        );
        // Windows would show a text that starts with a name or a number from left to right.
        assert_eq!(
            fill_arabic("{0} جاهز", &[Value::Text("Paint")]),
            "\u{200F}\u{2068}\u{200E}Paint\u{200E}\u{2069} جاهز"
        );
        assert_eq!(
            fill_arabic("تمت إضافة {0}.", &[Value::Text("حاسبة 2")]),
            "تمت إضافة \u{2068}حاسبة 2\u{2069}."
        );
        assert_eq!(
            fill_arabic("{0} تطبيقًا", &[Value::Number(12)]),
            "\u{200F}12 تطبيقًا"
        );
    }

    #[test]
    fn english_stays_as_it_is_written() {
        let english = Language::English;
        assert_eq!(english.text("Settings"), "Settings");
        assert_eq!(english.count(1, "{0} app", "{0} apps", &[]), "1 app");
        assert_eq!(english.count(0, "{0} app", "{0} apps", &[]), "0 apps");
        assert_eq!(
            english.count(
                3,
                "{0} of {1} moved",
                "{0} of {1} moved",
                &[Value::Number(4)]
            ),
            "3 of 4 moved"
        );
    }
}
