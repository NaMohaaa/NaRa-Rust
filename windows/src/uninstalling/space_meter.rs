use super::folder_size::measure;
use super::pc_view::is_link;
use super::{Uninstaller, store_apps};
use crate::system::is_there;
use nara_core::Cancellation;
use nara_core::chars::same_ignoring_case;
use nara_core::discovery::{is_under, same_path};
use nara_core::uninstalling::{BinnedItem, MeasuredPlace, Plan, Reclaimed, RemovedItem};
use std::fs;
use std::thread;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(10);

/// Measures the places of an app before its uninstaller runs, and again when all is over. Only reads.
#[derive(Debug)]
pub struct SpaceMeter {
    before: Vec<(String, u64)>,
    is_store_app: bool,
}

fn size(path: &str, cancellation: &Cancellation) -> Option<u64> {
    // Behind a link lies something that does not go with the app.
    if is_link(&fs::symlink_metadata(path).ok()?) {
        return None;
    }
    let (bytes, is_all) = measure(path, LIMIT, cancellation);
    is_all.then_some(bytes)
}

impl SpaceMeter {
    /// `None` when it takes too long, or when not everything can be found.
    pub fn start(
        uninstaller: &Uninstaller,
        plan: &Plan,
        cancellation: &Cancellation,
    ) -> Option<Self> {
        let is_store_app = plan.package_family.is_some();
        let places: Vec<String> = match &plan.package_family {
            Some(family) => store_apps::places(family),
            None => {
                let items = uninstaller.leftovers(plan).items.into_iter();
                let files = items.filter(|item| !item.kind.is_registry());
                files.map(|item| item.path).collect()
            }
        };
        // A program that is in none of them will take along more than was counted.
        let home = plan.program.as_deref().or(plan.folder.as_deref());
        let home = home.filter(|_| !plan.is_hosted && !is_store_app);
        if home.is_some_and(|h| !places.iter().any(|p| same_path(h, p) || is_under(h, p))) {
            return None;
        }
        let mut before: Vec<(String, u64)> = Vec::new();
        for place in &places {
            let is_inside = places.iter().any(|other| is_under(place, other));
            let is_known = before.iter().any(|(p, _)| same_ignoring_case(p, place));
            if !is_inside && !is_known {
                before.push((place.clone(), size(place, cancellation)?));
            }
        }
        (!before.is_empty()).then_some(Self {
            before,
            is_store_app,
        })
    }

    /// `removed` is what NaRa took away itself, after the uninstaller.
    pub fn finish(
        &self,
        removed: &[RemovedItem],
        cancellation: &Cancellation,
    ) -> Option<Reclaimed> {
        // Windows tidies up after an app from the Store when it has already said that it is done.
        for _ in 0..10 {
            if !self.is_store_app || !self.before.iter().any(|(path, _)| is_there(path)) {
                break;
            }
            thread::sleep(Duration::from_millis(200));
        }
        let after = |path: &str| match is_there(path) {
            false => Some(0),
            true if self.is_store_app => None,
            true => size(path, cancellation),
        };
        let places = self.before.iter().map(|(path, bytes)| MeasuredPlace {
            path: path.clone(),
            before: Some(*bytes),
            after: after(path),
        });
        let places: Vec<_> = places.collect();
        let is_file = |r: &&RemovedItem| r.why_stayed.is_none() && !r.item.kind.is_registry();
        let binned = removed.iter().filter(is_file).map(|removed| BinnedItem {
            path: removed.item.path.clone(),
            bytes: removed
                .in_bin
                .as_deref()
                .and_then(|place| size(place, cancellation)),
        });
        let binned: Vec<_> = binned.collect();
        Reclaimed::measure(&places, &binned)
    }
}
