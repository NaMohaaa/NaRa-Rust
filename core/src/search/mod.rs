//! Search over a few thousand names on every key press. The kind of match decides the order; how well it fits and how much the
//! app is used only decide between matches of the same kind.

pub mod aliases;

mod document;
pub(crate) mod fold;
pub(crate) mod keyboard;
mod matcher;
mod query;

use crate::chars;
use document::IndexedDocument;
use fold::Mark;
use matcher::{Level, Place, TokenMatch};
use query::SearchQuery;
use std::collections::{HashMap, HashSet};

const MAX_QUERY_LENGTH: usize = 200;
const MAX_GUESSES: usize = 10;

// Together below 100, the distance between two levels, so a weak match can never pass a stronger one.
const FIT_WEIGHT: f64 = 45.0;
const OTHER_WORDS_WEIGHT: f64 = 10.0;
const BOOST_WEIGHT: f64 = 25.0;
const HIGHEST_SCORE: f64 = Level::ExactName.score() + 100.0;

/// What can be found. `boost` says how much the app is used, from 0 to 1.
#[derive(Clone, Debug, Default)]
pub struct Document {
    pub id: String,
    pub name: String,
    pub publisher: Option<String>,
    pub category: Option<String>,
    pub keywords: Vec<String>,
    pub boost: f64,
}

/// A part of the name, counted in UTF-16 units: that is what Windows and JavaScript count in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRange {
    pub start: usize,
    pub length: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit<'a> {
    pub id: &'a str,
    pub score: f64,
    /// The parts of the name that match, sorted and separate.
    pub name_matches: Vec<TextRange>,
}

/// Never changes: when the apps change, a new one takes its place.
#[derive(Default)]
pub struct Index {
    documents: Vec<IndexedDocument>,
}

#[derive(Clone, Copy)]
struct Found {
    document: usize,
    score: f64,
}

/// One way to read what was typed, and what it finds.
struct Reading {
    query: SearchQuery,
    found: Vec<Found>,
    is_convincing: bool,
}

impl Index {
    pub fn new(documents: impl IntoIterator<Item = Document>) -> Self {
        Self {
            documents: documents.into_iter().map(IndexedDocument::new).collect(),
        }
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit<'_>> {
        if limit == 0 || self.documents.is_empty() {
            return Vec::new();
        }
        let query = shorten(query);
        let mut literal = self.run(query);
        let is_convincing =
            |reading: &Option<Reading>| reading.as_ref().is_some_and(|r| r.is_convincing);

        let mut others = Vec::new();
        if keyboard::has_arabic(query) {
            others.extend(
                keyboard::to_latin(query)
                    .iter()
                    // Common Arabic letters sit on punctuation keys that no app name needs: this is a word, not another layout.
                    .filter(|text| !text.contains([',', ';', '[', ']', '`']))
                    .filter_map(|text| self.run_other_layout(text)),
            );
        } else if !is_convincing(&literal) {
            others.extend(self.run_other_layout(&keyboard::to_arabic(query)));
            let is_latin = query.contains(|c: char| c.is_ascii_alphabetic());
            let texts = if is_latin {
                keyboard::to_other_alphabets(query)
            } else {
                keyboard::from_other_alphabet(query)
            };
            others.extend(
                texts
                    .iter()
                    .filter_map(|text| self.run_other_layout(text))
                    .filter(|r| r.is_convincing),
            );
        }

        // A guess at what was typed is worth less than a real match of the other keyboard reading, and the other way round.
        if is_convincing(&literal) || others.iter().any(|r| r.is_convincing) {
            others.retain(|r| r.is_convincing);
            literal = literal.filter(|r| r.is_convincing);
        }
        self.merge(literal.as_ref(), &others)
            .into_iter()
            .take(limit)
            .map(|(hit, query)| {
                let document = &self.documents[hit.document];
                Hit {
                    id: &document.id,
                    score: hit.score,
                    name_matches: ranges(document, query),
                }
            })
            .collect()
    }

    /// `None` when the text holds nothing to search for.
    fn run(&self, text: &str) -> Option<Reading> {
        SearchQuery::parse(text).map(|query| self.run_query(query))
    }

    /// `None` also when this reading finds nothing.
    fn run_other_layout(&self, text: &str) -> Option<Reading> {
        let query = SearchQuery::parse(text).filter(|q| !q.is_only_letters())?;
        Some(self.run_query(query)).filter(|r| !r.found.is_empty())
    }

    fn run_query(&self, query: SearchQuery) -> Reading {
        let mut found = self.collect(&query, false);
        let is_convincing = found.iter().any(|f| f.score >= Level::CONVINCING.score());
        if !is_convincing {
            found = self.collect(&query, true);
        }
        self.sort(&mut found);
        if !is_convincing {
            keep_best_guesses(&mut found);
        }
        Reading {
            query,
            found,
            is_convincing,
        }
    }

    fn collect(&self, query: &SearchQuery, allow_guesses: bool) -> Vec<Found> {
        let score =
            |(document, d)| score(d, query, allow_guesses).map(|score| Found { document, score });
        self.documents
            .iter()
            .enumerate()
            .filter_map(score)
            .collect()
    }

    fn sort(&self, found: &mut [Found]) {
        found.sort_by(|a, b| {
            let (x, y) = (&self.documents[a.document], &self.documents[b.document]);
            b.score
                .total_cmp(&a.score)
                .then_with(|| chars::compare_ignoring_case(&x.display_name, &y.display_name))
                .then_with(|| chars::compare(&x.id, &y.id))
        });
    }

    /// The literal reading first; what only the other keyboard layout finds follows, with scores scaled to fit below.
    fn merge<'r>(
        &self,
        literal: Option<&'r Reading>,
        others: &'r [Reading],
    ) -> Vec<(Found, &'r SearchQuery)> {
        let mut merged: Vec<_> = literal
            .iter()
            .flat_map(|r| r.found.iter().map(|f| (*f, &r.query)))
            .collect();
        let scale = merged
            .last()
            .map_or(1.0, |(last, _)| last.score / HIGHEST_SCORE);
        let taken: HashSet<usize> = merged.iter().map(|(f, _)| f.document).collect();

        let mut best: HashMap<usize, (Found, &SearchQuery)> = HashMap::new();
        for reading in others {
            for hit in reading
                .found
                .iter()
                .filter(|f| !taken.contains(&f.document))
            {
                if best
                    .get(&hit.document)
                    .is_none_or(|(known, _)| hit.score > known.score)
                {
                    best.insert(hit.document, (*hit, &reading.query));
                }
            }
        }
        let mut order: Vec<Found> = best.values().map(|(f, _)| *f).collect();
        self.sort(&mut order);
        merged.extend(order.iter().map(|f| {
            (
                Found {
                    score: f.score * scale,
                    ..*f
                },
                best[&f.document].1,
            )
        }));
        merged
    }
}

/// The first 200 UTF-16 units.
fn shorten(query: &str) -> &str {
    let mut units = 0;
    let end = query.char_indices().find(|(_, c)| {
        units += c.len_utf16();
        units > MAX_QUERY_LENGTH
    });
    end.map_or(query, |(at, _)| &query[..at])
}

/// With "Excel" found for "exel" nobody wants to see "Explorer" as well.
fn keep_best_guesses(sorted: &mut Vec<Found>) {
    let (scattered, inside_field) = (Level::Scattered.score(), Level::InsideField.score());
    if sorted
        .iter()
        .any(|f| (scattered..inside_field).contains(&f.score))
    {
        sorted.retain(|f| f.score >= scattered);
    }
    if let Some(first) = sorted.iter().position(|f| f.score < inside_field) {
        sorted.truncate(first + MAX_GUESSES);
    }
}

/// `None` when any word of the query is missing.
fn score(document: &IndexedDocument, query: &SearchQuery, allow_guesses: bool) -> Option<f64> {
    let name_length = document.name.len() as f64;
    if let Some((level, quality)) = match_whole(document, query) {
        let coverage = query.whole.len() as f64 / name_length;
        return Some(total(
            level,
            coverage,
            quality,
            level.score(),
            document.boost,
        ));
    }

    let mut level = Level::ExactName;
    let (mut coverage, mut quality, mut levels) = (0.0, 0.0, 0.0);
    for token in &query.tokens {
        let found = matcher::find(document, token, allow_guesses)?;
        level = level.min(found.level);
        levels += found.level.score();
        quality += found.quality;
        if found.place != Place::Field {
            coverage += token.len() as f64 / name_length;
        }
    }
    let count = query.tokens.len();
    // One word can be the whole name while the others match elsewhere; only the whole query makes an exact match.
    if count > 1 {
        level = level.min(Level::NamePrefix);
    }
    let count = count as f64;
    Some(total(
        level,
        coverage.min(1.0),
        quality / count,
        levels / count,
        document.boost,
    ))
}

fn total(level: Level, coverage: f64, quality: f64, average_level: f64, boost: f64) -> f64 {
    level.score()
        + FIT_WEIGHT * (coverage + quality) / 2.0
        + OTHER_WORDS_WEIGHT * average_level / Level::ExactName.score()
        + BOOST_WEIGHT * boost
}

/// "visual studio" or "pot player" typed as the beginning of the name, wherever the spaces are.
fn match_whole(document: &IndexedDocument, query: &SearchQuery) -> Option<(Level, f64)> {
    let (name, whole) = (&document.name, &query.whole);
    if query.tokens.len() < 2 || !name.chars().starts_with(whole.chars()) {
        return None;
    }
    if name.len() == whole.len() {
        return Some((Level::ExactName, 1.0));
    }
    let ends_word = name.mark(whole.len()).has(Mark::ANY_START);
    Some((Level::NamePrefix, if ends_word { 1.0 } else { 0.6 }))
}

fn ranges(document: &IndexedDocument, query: &SearchQuery) -> Vec<TextRange> {
    let name = &document.name;
    let mut covered = vec![false; name.len()];
    if match_whole(document, query).is_some() {
        covered[..query.whole.len()].fill(true);
    } else {
        for token in &query.tokens {
            if let Some(TokenMatch { place, .. }) = matcher::find(document, token, true) {
                matcher::cover(document, token, place, &mut covered);
            }
        }
    }

    let mut ranges: Vec<TextRange> = Vec::new();
    let mut i = 0;
    while i < covered.len() {
        if !covered[i] {
            i += 1;
            continue;
        }
        let start = name.source(i).start;
        // Within a word the highlight also spans what folding dropped, such as an apostrophe. Several folded characters can
        // come from one original one (æ), so the last of them decides where it ends.
        while i + 1 < covered.len()
            && ((covered[i + 1] && !name.mark(i + 1).has(Mark::WORD))
                || name.source(i + 1).start == name.source(i).start)
        {
            i += 1;
        }
        let end = name.source(i).end;
        match ranges.last_mut() {
            Some(last) if last.start + last.length >= start => {
                last.length = (last.start + last.length).max(end) - last.start
            }
            _ => ranges.push(TextRange {
                start,
                length: end - start,
            }),
        }
        i += 1;
    }
    ranges
}
