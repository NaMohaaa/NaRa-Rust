use fancy_regex::Regex;
use std::borrow::Cow;
use std::ops::Range;
use std::sync::OnceLock;

/// A text pattern of the C# version, compiled when it is first needed.
///
/// What .NET sees differently was left as it is, as next to no app name depends on it. Here "ſ" is an "s" when case does not matter.
/// Vowel signs that some Indian scripts write beside a letter, Roman numerals such as "Ⅱ" and letters beyond the first 65,536
/// characters belong to a word. And a search that needs more than a million steps finds nothing, which takes a text of 60,000
/// characters or more.
pub struct Pattern {
    parts: &'static [&'static str],
    ignores_case: bool,
    compiled: OnceLock<Option<Regex>>,
}

impl Pattern {
    /// Ignores case. The parts are joined.
    pub const fn new(parts: &'static [&'static str]) -> Self {
        Self {
            parts,
            ignores_case: true,
            compiled: OnceLock::new(),
        }
    }

    pub const fn case_sensitive(parts: &'static [&'static str]) -> Self {
        Self {
            parts,
            ignores_case: false,
            compiled: OnceLock::new(),
        }
    }

    /// A pattern that does not compile matches nothing; tests make sure that there is none.
    fn regex(&self) -> Option<&Regex> {
        let compile = || {
            let case = if self.ignores_case { "(?i)" } else { "" };
            Regex::new(&format!("{case}{}", self.parts.concat())).ok()
        };
        self.compiled.get_or_init(compile).as_ref()
    }

    pub fn is_match(&self, text: &str) -> bool {
        self.regex()
            .is_some_and(|r| r.is_match(text).unwrap_or(false))
    }

    pub fn find<'t>(&self, text: &'t str) -> Option<&'t str> {
        Some(self.regex()?.find(text).ok()??.as_str())
    }

    pub fn first_place(&self, text: &str) -> Option<Range<usize>> {
        Some(self.regex()?.find(text).ok()??.range())
    }

    pub fn find_all<'t>(&self, text: &'t str) -> Vec<&'t str> {
        self.regex().map_or(Vec::new(), |r| {
            r.find_iter(text)
                .map_while(Result::ok)
                .map(|m| m.as_str())
                .collect()
        })
    }

    /// The first group of the first match.
    pub fn group<'t>(&self, text: &'t str) -> Option<&'t str> {
        let captures = self.regex()?.captures(text).ok()??;
        Some(captures.get(1)?.as_str())
    }

    /// All groups of the first match. One that took no part is empty.
    pub fn groups<'t, const N: usize>(&self, text: &'t str) -> Option<[&'t str; N]> {
        let captures = self.regex()?.captures(text).ok()??;
        Some(std::array::from_fn(|at| {
            captures.get(at + 1).map_or("", |group| group.as_str())
        }))
    }

    /// Where the matches are.
    pub fn places(&self, text: &str) -> Vec<Range<usize>> {
        self.regex().map_or(Vec::new(), |r| {
            r.find_iter(text)
                .map_while(Result::ok)
                .map(|m| m.range())
                .collect()
        })
    }

    pub fn replace<'t>(&self, text: &'t str, with: &str) -> Cow<'t, str> {
        self.replace_some(text, 0, with)
    }

    pub fn replace_first<'t>(&self, text: &'t str, with: &str) -> Cow<'t, str> {
        self.replace_some(text, 1, with)
    }

    /// At most so many, or all of them when that is 0.
    fn replace_some<'t>(&self, text: &'t str, most: usize, with: &str) -> Cow<'t, str> {
        self.regex().map_or(Cow::Borrowed(text), |r| {
            r.try_replacen(text, most, with)
                .unwrap_or(Cow::Borrowed(text))
        })
    }

    /// For tests: a pattern with a mistake in it matches nothing.
    pub fn compiles(&self) -> bool {
        self.regex().is_some()
    }
}
