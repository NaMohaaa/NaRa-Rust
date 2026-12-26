//! Finds one word in one document.

use super::document::{FieldText, IndexedDocument, WINDOW};
use super::fold::{FoldedText, Mark};
use super::query::SearchToken;
use std::ops::Range;

const MAX_FUZZY_LENGTH: usize = 32;
const MOST_TYPOS: usize = 2;

/// How a word was found, best last. Levels are 100 apart and everything else adds less than that, see `total`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// One or two wrong letters, or letters in order with large gaps.
    Typo = 100,
    /// The letters in order with small gaps, too tight a fit to be chance: "phtshp".
    Scattered = 200,
    InsideField = 300,
    Field = 400,
    InsideName = 500,
    Initials = 600,
    WordStart = 700,
    Acronym = 800,
    NamePrefix = 900,
    ExactName = 1000,
}

impl Level {
    /// From here on a match is something the user plausibly meant, and guesses are no longer needed.
    pub const CONVINCING: Self = Self::Field;

    pub const fn score(self) -> f64 {
        self as u16 as f64
    }
}

/// Where a word was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In a keyword, the publisher or the category, not in the name.
    Field,
    /// In one piece, at these positions of the folded name.
    Run {
        start: usize,
        length: usize,
    },
    Acronym,
    Initials,
    Scattered,
}

/// `quality` (0..1) compares matches of the same level.
#[derive(Clone, Copy, Debug)]
pub struct TokenMatch {
    pub level: Level,
    pub quality: f64,
    pub place: Place,
}

impl TokenMatch {
    fn beats(&self, other: Option<&Self>) -> bool {
        other.is_none_or(|o| {
            self.level > o.level || (self.level == o.level && self.quality > o.quality)
        })
    }
}

/// The better of the two, the first one when they are equal.
fn better(best: Option<TokenMatch>, found: TokenMatch) -> Option<TokenMatch> {
    if found.beats(best.as_ref()) {
        Some(found)
    } else {
        best
    }
}

pub fn find(
    document: &IndexedDocument,
    token: &SearchToken,
    allow_guesses: bool,
) -> Option<TokenMatch> {
    let is_word = token.len() >= 2;
    let mut best = None;
    if token.mask().is_within(document.name.mask()) {
        // Two letters occur inside of half of all names; that only helps when there is nothing else to show.
        let inside_words =
            token.len() >= 3 || token.has_signs() || (allow_guesses && token.len() == 2);
        best = find_in_name(&document.name, token, inside_words);
        let is_below = |best: &Option<TokenMatch>, level| best.is_none_or(|b| b.level < level);
        if is_word && is_below(&best, Level::Acronym) {
            best = find_acronym(document, token).or(best);
        }
        if is_word
            && is_below(&best, Level::Initials)
            && let Some(path) = find_path(document, token, Steps::Initials)
        {
            best = Some(TokenMatch {
                level: Level::Initials,
                quality: if path[0] == 0 { 0.8 } else { 0.4 },
                place: Place::Initials,
            });
        }
    }
    if best.is_none()
        && (is_word || token.has_signs())
        && token.mask().is_within(document.fields.mask())
    {
        best = find_in_fields(&document.fields, token);
    }
    if best.is_none() && allow_guesses && token.len() >= 3 {
        best = guess(document, token);
    }
    best
}

/// Marks the characters of the folded name that a match covers.
pub fn cover(document: &IndexedDocument, token: &SearchToken, place: Place, covered: &mut [bool]) {
    let mut cover_all = |positions: &[usize]| positions.iter().for_each(|&at| covered[at] = true);
    match place {
        Place::Field => {}
        Place::Run { start, length } => covered[start..start + length].fill(true),
        Place::Acronym => {
            if let Some((acronym, at)) = document
                .acronyms
                .iter()
                .find_map(|a| Some((a, a.find(token.chars())?)))
            {
                cover_all(acronym.positions(at, token.len()));
            }
        }
        Place::Initials => {
            cover_all(&find_path(document, token, Steps::Initials).unwrap_or_default())
        }
        Place::Scattered => {
            cover_all(&find_path(document, token, Steps::Scattered).unwrap_or_default())
        }
    }
}

/// Every place where the word stands in the text, overlapping ones too.
fn occurrences<'a>(text: &'a [char], word: &'a [char]) -> impl Iterator<Item = usize> + 'a {
    text.windows(word.len())
        .enumerate()
        .filter_map(move |(at, part)| (part == word).then_some(at))
}

fn find_in_name(name: &FoldedText, token: &SearchToken, inside_words: bool) -> Option<TokenMatch> {
    let mut best = None;
    for at in occurrences(name.chars(), token.chars()) {
        if let Some(found) = judge(name, at, token.len(), inside_words) {
            best = better(best, found);
        }
        if at == 0 {
            break; // nothing beats the beginning
        }
    }
    best
}

fn judge(name: &FoldedText, at: usize, length: usize, inside_words: bool) -> Option<TokenMatch> {
    let end = at + length;
    let ends_word = name.is_word_end(end);
    let (level, quality) = if at == 0 {
        if end == name.len() {
            (Level::ExactName, 1.0)
        } else {
            (Level::NamePrefix, if ends_word { 1.0 } else { 0.6 })
        }
    } else if name.mark(at).has(Mark::ANY_START) {
        let inside = if name.mark(at).has(Mark::WORD) {
            0.0
        } else {
            0.3
        };
        (Level::WordStart, if ends_word { 1.0 } else { 0.6 } - inside)
    } else if inside_words && !crosses_word(name.marks(), at, end) {
        (Level::InsideName, if ends_word { 0.7 } else { 0.4 })
    } else {
        // From the middle of one word into the next is a coincidence: "lst" in "Visual Studio".
        return None;
    };
    Some(TokenMatch {
        level,
        quality,
        place: Place::Run { start: at, length },
    })
}

fn crosses_word(marks: &[Mark], at: usize, end: usize) -> bool {
    marks[at + 1..end].iter().any(|mark| mark.has(Mark::WORD))
}

fn find_acronym(document: &IndexedDocument, token: &SearchToken) -> Option<TokenMatch> {
    document.acronyms.iter().find_map(|acronym| {
        let quality = match acronym.find(token.chars())? {
            _ if token.len() == acronym.len() => 1.0,
            0 => 0.8,
            _ => 0.6,
        };
        Some(TokenMatch {
            level: Level::Acronym,
            quality,
            place: Place::Acronym,
        })
    })
}

fn find_in_fields(fields: &FieldText, token: &SearchToken) -> Option<TokenMatch> {
    occurrences(fields.chars(), token.chars())
        .filter_map(|at| {
            let end = at + token.len(); // the text ends with a separator, so there is always a character here
            let at_start = fields.marks()[at].has(Mark::ANY_START);
            if !at_start
                && ((token.len() < 3 && !token.has_signs())
                    || crosses_word(fields.marks(), at, end))
            {
                return None;
            }
            let ends_word = fields.marks()[end].has(Mark::ANY_START);
            Some(TokenMatch {
                level: if at_start {
                    Level::Field
                } else {
                    Level::InsideField
                },
                quality: fields.weight_at(at) + if ends_word { 0.4 } else { 0.0 },
                place: Place::Field,
            })
        })
        .fold(None, better)
}

fn guess(document: &IndexedDocument, token: &SearchToken) -> Option<TokenMatch> {
    let foreign = token.mask().missing_in(document.name.mask()) as usize;
    let typo = if foreign <= token.allowed_typos() {
        find_typo(&document.name, token)
    } else {
        None
    };
    if foreign > 0 {
        return typo;
    }
    let Some(path) = find_path(document, token, Steps::Scattered) else {
        return typo;
    };
    let length = token.len() as f64;
    let fit = length / (length + path_gaps(document.name_starts, &path));
    if fit >= 0.65 {
        return Some(TokenMatch {
            level: Level::Scattered,
            quality: fit,
            place: Place::Scattered,
        });
    }
    typo.or(Some(TokenMatch {
        level: Level::Typo,
        quality: fit / 2.0,
        place: Place::Scattered,
    }))
}

/// How much a path skipped: letters inside a word count one each, a jump to another word counts two.
fn path_gaps(starts: u64, path: &[usize]) -> f64 {
    path.windows(2)
        .map(|step| match step[1] - step[0] {
            0 | 1 => 0.0,
            _ if starts_between(starts, step[0] + 1..step[1] + 1) => 2.0,
            skipped => (skipped - 1) as f64,
        })
        .sum()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Steps {
    /// Each next letter either follows directly or starts a later word: "vscode" in Visual Studio Code.
    Initials,
    /// Also skips up to two letters inside a word: "phtshp".
    Scattered,
}

/// Finds the letters in order, beginning at the start of a word. All positions a letter can be at are handled as one set of bits, so
/// this costs a few operations per letter.
fn find_path(document: &IndexedDocument, token: &SearchToken, steps: Steps) -> Option<Vec<usize>> {
    if token.len() > MAX_FUZZY_LENGTH {
        return None;
    }
    let starts = document.name_starts;
    let scattered = steps == Steps::Scattered;

    let mut reachable: Vec<u64> = Vec::with_capacity(token.len());
    for &c in token.chars() {
        let allowed = reachable.last().map_or(starts, |&before| {
            let next = before << 1;
            // Everything above the lowest reachable position.
            let after = !(before.isolate_lowest_one() - 1) << 1;
            let skip_one = if scattered { (next & !starts) << 1 } else { 0 };
            next | (after & starts) | skip_one | ((skip_one & !starts) << 1)
        });
        let positions = allowed & positions_of(c, document.name.chars());
        if positions == 0 {
            return None;
        }
        reachable.push(positions);
    }

    // Walk back, staying as close together as possible.
    let mut runs = 1;
    let mut position = reachable.last()?.trailing_zeros() as usize;
    let mut run_end = position;
    let mut path = vec![position];
    for &candidates in reachable.iter().rev().skip(1) {
        let near = (1..=if scattered { 3 } else { 1 })
            .take_while(|&step| step <= position)
            .map(|step| position - step)
            .find(|&at| {
                is_set(candidates, at)
                    && (at + 1 == position || !starts_between(starts, at + 1..position + 1))
            });
        let from = match near {
            Some(at) => at,
            None if is_set(starts, position) => {
                (candidates & ((1 << position) - 1)).checked_ilog2()? as usize
            }
            None => return None,
        };
        if from + 1 != position {
            if !scattered
                && (is_cut_off(starts, position, run_end, runs == 1)
                    || skips_word(starts, from, position))
            {
                return None;
            }
            runs += 1;
            run_end = from;
        }
        position = from;
        path.push(position);
    }
    if !scattered && is_cut_off(starts, position, run_end, runs == 1) {
        return None;
    }
    // Letters strewn one by one over a name are chance, not intent.
    if scattered && runs > 1 + token.len() / 2 {
        return None;
    }
    path.reverse();
    Some(path)
}

fn is_set(bits: u64, at: usize) -> bool {
    bits >> at & 1 != 0
}

/// People shorten words to a letter or three and go on with the next one. Four letters and then a jump is more likely a
/// misspelling: "nvida" is NVIDIA with a letter missing, not "NVID… A…".
fn is_cut_off(starts: u64, from: usize, to: usize, is_last: bool) -> bool {
    !is_last && to - from >= 3 && to < WINDOW - 1 && !is_set(starts, to + 1)
}

/// Only small words may be left out ("callduty"), otherwise long names match nearly any few letters.
fn skips_word(starts: u64, from: usize, to: usize) -> bool {
    let mut word = to;
    for i in (from + 1..to).rev().filter(|&i| is_set(starts, i)) {
        if word - i > 3 {
            return true;
        }
        word = i;
    }
    false
}

fn starts_between(starts: u64, mut positions: Range<usize>) -> bool {
    positions.any(|i| is_set(starts, i))
}

fn positions_of(c: char, text: &[char]) -> u64 {
    text.iter()
        .take(WINDOW)
        .enumerate()
        .filter(|&(_, &t)| t == c)
        .fold(0, |set, (i, _)| set | 1 << i)
}

fn find_typo(name: &FoldedText, token: &SearchToken) -> Option<TokenMatch> {
    let allowed = token.allowed_typos();
    if allowed == 0 || token.len() > MAX_FUZZY_LENGTH {
        return None;
    }
    let last = (name.len() + allowed).checked_sub(token.len())?;
    (0..name.len().min(WINDOW).min(last + 1))
        .filter(|&start| name.mark(start).has(Mark::ANY_START))
        .filter_map(|start| compare_from(name, token.chars(), start, allowed))
        .fold(None, better)
}

/// Edit distance (a swap of neighbours counts once) between the word and the best-fitting beginning of the name from `start`,
/// because the user may still be typing.
fn compare_from(
    name: &FoldedText,
    word: &[char],
    start: usize,
    allowed: usize,
) -> Option<TokenMatch> {
    let text = &name.chars()[start..];
    let columns = text.len().min(word.len() + allowed);
    // One edit cannot make both the first and the second letter differ from everything around them.
    if !word[..2]
        .iter()
        .any(|w| text.iter().take(columns.min(2)).any(|t| t == w))
    {
        return None;
    }

    let mut before = [0; MAX_FUZZY_LENGTH + MOST_TYPOS + 1];
    let mut previous: [usize; MAX_FUZZY_LENGTH + MOST_TYPOS + 1] = std::array::from_fn(|j| j);
    let mut row = before;
    for i in 1..=word.len() {
        row[0] = i;
        for j in 1..=columns {
            let cost = usize::from(word[i - 1] != text[j - 1]);
            let mut value = (previous[j] + 1)
                .min(row[j - 1] + 1)
                .min(previous[j - 1] + cost);
            if i > 1 && j > 1 && word[i - 1] == text[j - 2] && word[i - 2] == text[j - 1] {
                value = value.min(before[j - 2] + 1);
            }
            row[j] = value;
        }
        if row[..=columns].iter().all(|&value| value > allowed) {
            return None;
        }
        (before, previous, row) = (previous, row, before);
    }

    (word.len().saturating_sub(allowed).max(1)..=columns)
        .filter_map(|length| {
            let distance = previous[length];
            let ends_word = name.is_word_end(start + length);
            // A wrong first letter is unusual enough that the rest has to be there.
            if distance > allowed || (text[0] != word[0] && !ends_word) {
                return None;
            }
            let quality = 1.0
                - 0.3 * distance as f64
                - if ends_word { 0.0 } else { 0.2 }
                - 0.02 * length.abs_diff(word.len()) as f64;
            Some(TokenMatch {
                level: Level::Typo,
                quality,
                place: Place::Run { start, length },
            })
        })
        .fold(None, better)
}
