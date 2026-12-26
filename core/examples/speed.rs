//! How long one search takes on 500 and 5,000 apps, with the same queries as the C# version's speed test.

use nara_core::search::{Document, Index};
use std::hint::black_box;
use std::time::Instant;

const WORDS: [&str; 24] = [
    "Visual",
    "Studio",
    "Code",
    "Discord",
    "Call",
    "of",
    "Duty:",
    "Black",
    "Ops",
    "Steam",
    "Google",
    "Chrome",
    "Microsoft",
    "Edge",
    "Adobe",
    "Photoshop",
    "2025",
    "PotPlayer",
    "Notepad++",
    "القرآن",
    "Manager",
    "Player",
    "Launcher",
    "Tools",
];
const QUERIES: [&str; 12] = [
    "s",
    "st",
    "ste",
    "steam",
    "vsc",
    "visual studio code",
    "discrod",
    "photshop maneger",
    "zzzzzzzz",
    "ؤاقخةث",
    "microsoft edge pro",
    "abcdefghijkl",
];

fn main() {
    let mut state = 1u64;
    let mut random = |below: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize % below
    };
    for count in [500, 5000] {
        let documents: Vec<Document> = (0..count)
            .map(|i| Document {
                id: format!("id{i}"),
                name: (0..=random(4))
                    .map(|_| WORDS[random(WORDS.len())])
                    .collect::<Vec<_>>()
                    .join(" "),
                publisher: Some(format!("Publisher {}", WORDS[random(WORDS.len())])),
                category: Some("Productivity".into()),
                keywords: vec![
                    format!("keyword{i}"),
                    WORDS[random(WORDS.len())].to_lowercase(),
                ],
                boost: random(100) as f64 / 100.0,
            })
            .collect();
        let start = Instant::now();
        let index = Index::new(documents);
        println!(
            "{count} apps: index {:.1} ms",
            start.elapsed().as_secs_f64() * 1000.0
        );
        for query in QUERIES {
            let mut times: Vec<f64> = (0..41)
                .map(|_| {
                    let start = Instant::now();
                    black_box(index.search(black_box(query), 60));
                    start.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            times.sort_by(f64::total_cmp);
            println!(
                "  {query:<20} median {:.3} ms  worst {:.3} ms",
                times[20], times[40]
            );
        }
    }
}
