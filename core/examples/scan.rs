//! How long it takes to make apps out of what a PC's sources found: scan <scan-cache.json of the C# version>.
//! Then waits for Enter, so that the memory can be looked at.

use nara_core::categories::categorize;
use nara_core::discovery::{Context, merge};
use nara_core::model::{AppCandidate, Catalog, Moment};
use std::time::Instant;

#[derive(serde::Deserialize)]
struct ScanCache {
    snapshots: Vec<Snapshot>,
}

#[derive(serde::Deserialize)]
struct Snapshot {
    candidates: Vec<AppCandidate>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let file = std::env::args().nth(1).ok_or("which scan-cache.json?")?;
    let cache: ScanCache = serde_json::from_str(&std::fs::read_to_string(file)?)?;
    let found: Vec<_> = cache
        .snapshots
        .into_iter()
        .flat_map(|s| s.candidates)
        .collect();
    println!("{} findings; press Enter", found.len());
    std::io::stdin().read_line(&mut String::new())?;
    let mut catalog = Catalog::default();
    for run in 1..=5 {
        let context = Context {
            now: Moment::default(),
            extra_folders: &[],
            paths: None,
            categorize: Some(&categorize),
        };
        let candidates = found.clone();
        let start = Instant::now();
        catalog.entries = merge(candidates, &catalog, &context);
        println!(
            "run {run}: {} apps, {:.1} ms",
            catalog.entries.len(),
            start.elapsed().as_secs_f64() * 1000.0
        );
    }
    println!("press Enter");
    std::io::stdin().read_line(&mut String::new())?;
    Ok(())
}
