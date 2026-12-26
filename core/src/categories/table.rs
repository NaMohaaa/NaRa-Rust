use crate::chars;
use crate::model::Category;
use crate::search::fold::FoldedText;
use std::collections::HashMap;

/// Words in the longest phrase that a rule may have.
const LONGEST_PHRASE: usize = 6;

/// Words that follow a name without being part of it.
const SUFFIXES: [&str; 21] = [
    "x64", "x86", "64", "32", "bit", "64bit", "32bit", "version", "new", "classic", "user",
    "system", "preview", "beta", "app", "desktop", "for", "windows", "free", "portable",
    "shortcut",
];

type Phrases = HashMap<String, Category>;

/// What is known about apps, as plain text (`rules.txt`) so that it can be extended without touching the code. The kinds of rules
/// are tried in this order; names are compared without case, accents and punctuation:
///
/// - `id`: beginning of the package family name, AppUserModelID or launch URI
/// - `exe`: file name of the program without ".exe"; a trailing * matches any ending
/// - `is`: the whole name of the app, ignoring versions and words like "(64-bit)" at the end and "Microsoft" at the start
/// - `has`: whole words in a row anywhere in the name; the longest one wins
/// - `in`: name of a folder on the way to the program; a trailing * matches any ending
/// - `by`: whole words in a row in the publisher
/// - `about`: weak hints, whole words in a row in the name or the description
#[derive(Default)]
pub struct RuleTable {
    ids: Prefixes,
    programs: Prefixes,
    whole_names: Phrases,
    phrases: Phrases,
    folders: Prefixes,
    publishers: Phrases,
    hints: Phrases,
    /// Lines that cannot be used and rules that repeat or contradict another one. There are none; a test makes sure.
    pub mistakes: Vec<String>,
}

impl RuleTable {
    pub fn new(text: &str) -> Self {
        let mut table = Self::default();
        let mut category = None;
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if let Some(id) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                category = Category::from_id(id);
            } else if let (Some(category), Some((kind, values))) = (category, line.split_once(':'))
            {
                for value in values.split(", ").map(str::trim).filter(|v| !v.is_empty()) {
                    if !table.add(kind, value, category) {
                        table
                            .mistakes
                            .push(format!("{} {kind}: {value}", category.id()));
                    }
                }
            } else {
                table.mistakes.push(line.to_owned());
            }
        }
        table
    }

    fn add(&mut self, kind: &str, value: &str, category: Category) -> bool {
        let phrases = match kind {
            "id" => return self.ids.add(&format!("{value}*"), category),
            "exe" => return self.programs.add(value, category),
            "in" => return self.folders.add(value, category),
            "is" => &mut self.whole_names,
            "has" => &mut self.phrases,
            "by" => &mut self.publishers,
            "about" => &mut self.hints,
            _ => return false,
        };
        let words = FoldedText::new(value).words();
        let is_usable = !words.is_empty() && words.split(' ').count() <= LONGEST_PHRASE;
        is_usable && phrases.insert(words, category).is_none()
    }

    pub fn by_id<'a>(&self, ids: impl Iterator<Item = &'a str>) -> Option<Category> {
        let mut best: Option<(Category, usize)> = None;
        for hit in ids.filter_map(|id| self.ids.find(id)) {
            if best.is_none_or(|(_, length)| hit.1 > length) {
                best = Some(hit);
            }
        }
        best.map(|(category, _)| category)
    }

    pub fn by_program(&self, path: &str) -> Option<Category> {
        self.programs
            .find(program_name(path))
            .map(|(category, _)| category)
    }

    pub fn by_whole_name(&self, name: &str) -> Option<Category> {
        let mut rest = name;
        while !rest.is_empty() {
            let without_maker = || self.whole_names.get(rest.strip_prefix("microsoft ")?);
            if let Some(&category) = self.whole_names.get(rest).or_else(without_maker) {
                return Some(category);
            }
            let (before, last) = rest.rsplit_once(' ')?;
            if !SUFFIXES.contains(&last) && !is_version(last) {
                return None;
            }
            rest = before;
        }
        None
    }

    pub fn by_name_phrase(&self, name: &str) -> Option<Category> {
        find_phrase(&self.phrases, name)
    }

    pub fn by_publisher(&self, publisher: &str) -> Option<Category> {
        find_phrase(&self.publishers, publisher)
    }

    pub fn by_hint(&self, text: &str) -> Option<Category> {
        find_phrase(&self.hints, text)
    }

    /// The innermost folder with a rule decides.
    pub fn by_folder(&self, path: &str) -> Option<Category> {
        let mut folders: Vec<&str> = path
            .trim_matches(['"', ' '])
            .split(['\\', '/'])
            .filter(|f| !f.is_empty())
            .collect();
        let is_file =
            folders.last().is_some_and(|last| has_extension(last)) && !path.ends_with(['\\', '/']);
        if is_file {
            // The program itself. Files directly in C:\Windows belong to it, but not everything below it does.
            folders.pop();
            if folders.len() == 2 && chars::same_ignoring_case(folders[1], "Windows") {
                return Some(Category::Windows);
            }
        }
        // Nobody becomes a developer by having an account called "git".
        let is_account = |i: usize| i > 0 && chars::same_ignoring_case(folders[i - 1], "Users");
        let inner_first = (0..folders.len()).rev().filter(|&i| !is_account(i));
        inner_first
            .into_iter()
            .find_map(|i| self.folders.find(folders[i]))
            .map(|(category, _)| category)
    }
}

/// File name without folder and ".exe"; other extensions stay, as they are not programs.
pub fn program_name(path: &str) -> &str {
    let file = path.rfind(['\\', '/']).map_or(path, |cut| &path[cut + 1..]);
    let file = file.trim_matches(['"', ' ']);
    if chars::ends_ignoring_case(file, ".exe") {
        &file[..file.len() - 4]
    } else {
        file
    }
}

/// Something after the last dot.
fn has_extension(file: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(_, extension)| !extension.is_empty())
}

fn is_version(word: &str) -> bool {
    let digits = word.strip_prefix('v').unwrap_or(word);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Most words first, then most letters: "claude code" beats "claude".
fn find_phrase(rules: &Phrases, words: &str) -> Option<Category> {
    let starts = std::iter::once(0).chain(words.match_indices(' ').map(|(space, _)| space + 1));
    let mut best = None;
    let mut best_size = (0, 0);
    for start in starts {
        let rest = &words[start..];
        let ends = rest
            .match_indices(' ')
            .map(|(space, _)| space)
            .chain([rest.len()]);
        for (count, end) in (1..=LONGEST_PHRASE).zip(ends) {
            let phrase = &rest[..end];
            let size = (count, chars::length(phrase));
            if size > best_size
                && let Some(&category) = rules.get(phrase)
            {
                best = Some(category);
                best_size = size;
            }
        }
    }
    best
}

/// Exact texts plus texts ending in *, longest match first. Ignores case.
#[derive(Default)]
struct Prefixes {
    exact: Phrases,
    open: Phrases,
    /// In bytes.
    longest: usize,
}

impl Prefixes {
    fn add(&mut self, value: &str, category: Category) -> bool {
        let Some(start) = value.strip_suffix('*') else {
            return self.exact.insert(chars::upper(value), category).is_none();
        };
        let start = chars::upper(start);
        self.longest = self.longest.max(start.len());
        self.open.insert(start, category).is_none()
    }

    /// With the length of what matches.
    fn find(&self, text: &str) -> Option<(Category, usize)> {
        let text = chars::upper(text);
        if let Some(&category) = self.exact.get(&text) {
            return Some((category, chars::length(&text)));
        }
        let ends = text
            .char_indices()
            .map(|(at, c)| at + c.len_utf8())
            .filter(|&end| end <= self.longest);
        let starts: Vec<&str> = ends.map(|end| &text[..end]).collect();
        starts.into_iter().rev().find_map(|start| {
            self.open
                .get(start)
                .map(|&category| (category, chars::length(start)))
        })
    }
}
