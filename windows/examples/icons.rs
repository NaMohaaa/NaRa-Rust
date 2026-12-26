//! Makes the icons of all apps of this PC and changes nothing on it: `icons <folder for the result>`.

use nara_core::catalog::{CatalogService, ScanOptions};
use nara_core::storage::Paths;
use nara_windows::discovery::{DiskProbe, sources};
use nara_windows::icons::IconService;
use std::collections::BTreeMap;
use std::sync::{Arc, mpsc};
use std::time::Instant;

fn main() -> std::io::Result<()> {
    let Some(folder) = std::env::args().nth(1) else {
        println!("icons <folder for the result>");
        return Ok(());
    };
    let paths = Paths::new(&folder, format!(r"{folder}\desktop"));
    let probe = Box::new(|| Arc::new(DiskProbe::default()) as _);
    let service = CatalogService::new(&paths, sources(), probe);
    let Some(change) = service.rescan(ScanOptions::default()) else {
        return Ok(());
    };
    let icons = IconService::new(&paths);
    let start = Instant::now();
    let (answer, answers) = mpsc::channel();
    for entry in &change.catalog.entries {
        let (answer, id, name) = (answer.clone(), entry.id.clone(), entry.name.clone());
        icons.get(entry, None, move |icon| {
            let _ = answer.send((id, (name, icon)));
        });
    }
    drop(answer);
    let made: BTreeMap<_, _> = answers.iter().collect();
    let count = made.values().filter(|(_, icon)| icon.is_some()).count();
    println!(
        "Rust: {count} icons of {}, {:?}",
        made.len(),
        start.elapsed()
    );
    std::fs::write(format!(r"{folder}\map.json"), serde_json::to_string(&made)?)
}
