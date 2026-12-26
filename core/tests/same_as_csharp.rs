//! Every answer the C# version gave, recorded by `compare/csharp`, has to come out here too: the same apps, order, scores and
//! highlighted parts. `NARA_RECORDED` names another recording than the one kept here.

#![allow(clippy::unwrap_used)]

use nara_core::search::{Document, Index};
use serde::Deserialize;

#[derive(Deserialize)]
struct Library {
    documents: Vec<RecordedDocument>,
    searches: Vec<Search>,
}

#[derive(Deserialize)]
struct RecordedDocument {
    id: String,
    name: String,
    publisher: Option<String>,
    category: Option<String>,
    keywords: Vec<String>,
    boost: f64,
}

#[derive(Deserialize)]
struct Search {
    query: String,
    hits: Vec<RecordedHit>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct RecordedHit {
    id: String,
    score: f64,
    ranges: Vec<[usize; 2]>,
}

impl From<RecordedDocument> for Document {
    fn from(d: RecordedDocument) -> Self {
        Self {
            id: d.id,
            name: d.name,
            publisher: d.publisher,
            category: d.category,
            keywords: d.keywords,
            boost: d.boost,
        }
    }
}

#[test]
fn search_answers_like_the_csharp_version() {
    let file = std::env::var("NARA_RECORDED").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/recorded/search.jsonl").into()
    });
    let (mut searches, mut with_hits, mut different) = (0, 0, Vec::new());
    for line in std::fs::read_to_string(file).unwrap().lines() {
        let library: Library = serde_json::from_str(line).unwrap();
        let names: Vec<String> = library
            .documents
            .iter()
            .map(|d| format!("{} {:?}", d.id, d.name))
            .collect();
        let index = Index::new(library.documents.into_iter().map(Document::from));
        for search in library.searches {
            searches += 1;
            with_hits += usize::from(!search.hits.is_empty());
            let hits: Vec<RecordedHit> = index
                .search(&search.query, 60)
                .into_iter()
                .map(|h| RecordedHit {
                    id: h.id.into(),
                    score: h.score,
                    ranges: h.name_matches.iter().map(|r| [r.start, r.length]).collect(),
                })
                .collect();
            // The last bits of a sum may differ, nothing else.
            let is_same = hits.len() == search.hits.len()
                && hits.iter().zip(&search.hits).all(|(a, b)| {
                    a.id == b.id && a.ranges == b.ranges && (a.score - b.score).abs() < 1e-9
                });
            if !is_same {
                different.push(format!(
                    "{:?} in {names:?}\n  C#:   {:?}\n  Rust: {hits:?}",
                    search.query, search.hits
                ));
            }
        }
    }
    println!(
        "{searches} searches compared, {with_hits} of them with hits, {} different",
        different.len()
    );
    assert!(
        searches > 1000 && with_hits > searches / 3,
        "the recording holds too little"
    );
    assert!(
        different.is_empty(),
        "{} of {searches} differ, for example:\n{}",
        different.len(),
        different[..different.len().min(12)].join("\n")
    );
}
