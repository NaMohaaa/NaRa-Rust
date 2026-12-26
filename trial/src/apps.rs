//! The apps of the trial: those NaRa recommends, repeated until there are 200.

use serde::{Deserialize, Serialize};

pub const COUNT: usize = 200;

#[derive(Debug, Deserialize)]
struct Offer {
    id: String,
    name: String,
    section: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct App {
    /// Makes the address of every icon different, so that each is decoded by itself, as 200 different ones would be.
    pub number: usize,
    pub id: String,
    pub name: String,
    pub section: String,
}

pub fn list() -> Result<Vec<App>, serde_json::Error> {
    let shelf: Vec<Offer> = serde_json::from_str(include_str!("../shelf.json"))?;
    let mut apps: Vec<App> = shelf
        .iter()
        .cycle()
        .take(COUNT)
        .enumerate()
        .map(|(number, offer)| App {
            number,
            id: offer.id.clone(),
            name: offer.name.clone(),
            section: offer.section.clone(),
        })
        .collect();
    apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.number));
    Ok(apps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn there_are_200_apps_and_each_has_its_icon() -> Result<(), serde_json::Error> {
        let apps = list()?;
        assert_eq!(apps.len(), COUNT);
        for app in &apps {
            let icon = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("ui/apps")
                .join(format!("{}.png", app.id));
            assert!(icon.is_file(), "no icon for {}", app.id);
        }
        Ok(())
    }

    #[test]
    fn they_are_sorted_by_name_whatever_the_case() -> Result<(), serde_json::Error> {
        let names: Vec<String> = list()?
            .into_iter()
            .map(|app| app.name.to_lowercase())
            .collect();
        assert!(names.is_sorted());
        Ok(())
    }
}
