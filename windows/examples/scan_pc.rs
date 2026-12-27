//! Looks for the apps of this PC and changes nothing on it: `scan <folder for the result> [folder to look in as well]`.

use nara_core::catalog::{CatalogService, ScanOptions};
use nara_core::storage::Paths;
use nara_windows::discovery::{DiskProbe, sources};
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let Some(folder) = arguments.next() else {
        println!("scan <folder for the result> [folder to look in as well]");
        return;
    };
    let options = ScanOptions {
        extra_folders: arguments.collect(),
        force: true,
        ..ScanOptions::default()
    };
    let paths = Paths::new(&folder, format!(r"{folder}\desktop"));
    let probe = Box::new(|| Arc::new(DiskProbe::default()) as _);
    let service = CatalogService::new(&paths, sources(), probe);
    for (round, force) in [("first", true), ("nothing new", false)] {
        let start = Instant::now();
        let options = ScanOptions {
            force,
            ..options.clone()
        };
        let Some(change) = service.rescan(options) else {
            return;
        };
        println!(
            "{round}: {} apps, {:?}",
            change.catalog.entries.len(),
            start.elapsed()
        );
        for report in &change.reports {
            println!("  {report:?}");
        }
    }
}
