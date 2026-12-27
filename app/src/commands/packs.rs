use super::commands;
use super::data::{open_file, save_file};
use crate::host::Host;
use crate::notices::Kind;
use crate::shop::{Item, store_page};
use crate::windows;
use nara_core::language::Value;
use nara_core::log;
use nara_core::packs::{self, Pack, PackApp, PackCollector, templates};
use nara_core::search::{Document, Index};
use nara_core::store;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

const LETTERS: usize = 5;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    id: String,
    name: String,
    description: String,
    glyph: String,
    color: String,
    is_mine: bool,
    count: usize,
    first: Vec<Item>,
    names: String,
    /// How many are on this PC. `None` as long as nobody knows.
    installed: Option<usize>,
    is_busy: bool,
    has_apps_here: bool,
}

#[derive(Serialize)]
pub struct Cards {
    mine: Vec<Card>,
    ready: Vec<Card>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Draft {
    /// Empty for a new one.
    id: String,
    name: String,
    description: String,
    glyph: String,
    color: String,
    apps: Vec<DraftApp>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct DraftApp {
    id: String,
    name: String,
    #[serde(default)]
    color: Option<String>,
}

impl From<PackApp> for DraftApp {
    fn from(app: PackApp) -> Self {
        let color = store::find(&app.store_id).map(|offer| offer.color.to_owned());
        Self {
            id: app.store_id,
            name: app.name,
            color,
        }
    }
}

impl From<Pack> for Draft {
    fn from(pack: Pack) -> Self {
        Self {
            id: pack.id,
            name: pack.name,
            description: pack.description,
            glyph: pack.glyph,
            color: pack.color,
            apps: pack.apps.into_iter().map(DraftApp::from).collect(),
        }
    }
}

#[derive(Serialize)]
pub struct Missing {
    /// `false`: WinGet did not answer, and nothing else is known.
    answered: bool,
    direct: Vec<Item>,
    /// NaRa cannot install these itself.
    store: Vec<Item>,
}

fn all(host: &Host) -> Vec<(Pack, bool)> {
    let mine = host.packs.data();
    let mine = mine.packs.iter().map(|pack| (pack.clone(), true));
    mine.chain(
        templates::create(host.language)
            .into_iter()
            .map(|pack| (pack, false)),
    )
    .collect()
}

pub fn find(host: &Host, id: &str) -> Option<Pack> {
    all(host)
        .into_iter()
        .map(|(pack, _)| pack)
        .find(|pack| pack.id == id)
}

fn card(host: &Host, pack: &Pack, is_mine: bool) -> Card {
    let is_known = |app: &PackApp| {
        host.shop.is_known(&app.store_id)
            || store_page(&app.store_id).is_some() && host.shop.has_answered()
    };
    let names: Vec<_> = pack.apps.iter().map(|app| app.name.as_str()).collect();
    let first = pack.apps.iter().take(LETTERS).map(|app| {
        let mut item = host.store_item(&app.store_id, &app.name);
        // Nobody can say what an app that only somebody else's pack knows looks like, until it is on this PC.
        if item.color.is_none() {
            item.app = host.pack_app_in_library(app);
        }
        item
    });
    Card {
        id: pack.id.clone(),
        name: pack.name.clone(),
        description: pack.description.clone(),
        glyph: pack.glyph.clone(),
        color: pack.color.clone(),
        is_mine,
        count: pack.apps.len(),
        first: first.collect(),
        names: names.join(host.language.text(", ")),
        installed: pack.apps.iter().all(is_known).then(|| {
            pack.apps
                .iter()
                .filter(|app| host.is_pack_app_installed(app))
                .count()
        }),
        is_busy: pack
            .apps
            .iter()
            .any(|app| host.is_on_its_way(&app.store_id)),
        has_apps_here: pack
            .apps
            .iter()
            .any(|app| host.pack_app_in_library(app).is_some()),
    }
}

/// Those that the installation of a pack has brought.
pub fn on_downloads_finished(host: &Arc<Host>) {
    for (pack, missing) in host.shop.finished_packs(|id| host.is_on_its_way(id)) {
        let is_done = |id: &str| {
            host.queue.find(id).is_some_and(|job| {
                matches!(
                    job.state(),
                    store::JobState::Ended(store::StoreResult::Installed { .. }, _)
                )
            })
        };
        let done: Vec<_> = missing.into_iter().filter(|id| is_done(id)).collect();
        // Everything failed or was cancelled: then nobody expects a collection either.
        if done.is_empty() {
            continue;
        }
        let is_wanted =
            |app: &&PackApp| done.contains(&app.store_id) || host.is_pack_app_installed(app);
        let apps = pack.apps.iter().filter(is_wanted).cloned().collect();
        crate::scanning::collect(host, PackCollector::new(&pack, apps));
    }
    host.shop.is_outdated();
}

commands! {
    /// Those that fit the text, or all of them.
    fn packs(host, text: String) -> Cards {
        let packs = all(host);
        let text = text.trim();
        let documents = packs.iter().map(|(pack, _)| Document {
            id: pack.id.clone(),
            name: pack.name.clone(),
            publisher: None,
            category: None,
            keywords: std::iter::once(pack.description.clone()).chain(pack.apps.iter().map(|app| app.name.clone())).collect(),
            boost: 0.0,
        });
        let index = Index::new(documents);
        let hits: Option<Vec<_>> = (!text.is_empty()).then(|| {
            index.search(text, packs.len()).iter().map(|hit| hit.id.to_owned()).collect()
        });
        let fits = |pack: &Pack| hits.as_ref().is_none_or(|hits| hits.contains(&pack.id));
        let cards = |wanted: bool| packs.iter()
            .filter(|(pack, is_mine)| *is_mine == wanted && fits(pack))
            .map(|(pack, is_mine)| card(host, pack, *is_mine))
            .collect();
        Cards { mine: cards(true), ready: cards(false) }
    }

    /// Asks WinGet what is installed. False: no answer.
    fn packs_ask(host, force: bool) -> bool {
        if force { host.ask_store(&[]) } else { host.ask_store_once(&[]) }.is_ok()
    }

    fn pack(host, id: String) -> Option<Draft> { find(host, &id).map(Draft::from) }

    /// Returns its id, or nothing when it has no name or no apps.
    fn pack_save(host, draft: Draft) -> Option<String> {
        if draft.name.trim().is_empty() || draft.apps.is_empty() {
            return None;
        }
        let apps = draft.apps.into_iter().map(|app| PackApp { store_id: app.id, name: app.name });
        let saved = host.packs.save(Pack {
            id: draft.id,
            name: draft.name,
            description: draft.description,
            glyph: draft.glyph,
            color: draft.color,
            apps: apps.collect(),
        });
        Some(saved.id)
    }

    fn pack_duplicate(host, id: String) {
        if let Some(pack) = find(host, &id) {
            let name = host.say("{0} (copy)", &pack.name);
            host.packs.save(Pack { id: String::new(), name, ..pack });
        }
    }

    fn pack_delete(host, id: String) { host.packs.delete(&id); }

    fn pack_share(host, id: String) {
        let Some(pack) = find(host, &id) else { return };
        let is_forbidden = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
        let words = pack.name.split(is_forbidden).map(str::trim).filter(|word| !word.is_empty());
        let name = words.collect::<Vec<_>>().join(" ");
        let name = match name.trim_end_matches('.') {
            "" => "NaRa",
            name => name,
        };
        let kind = host.language.text("NaRa pack");
        let Some(path) = save_file(host, name, kind, packs::EXTENSION) else { return };
        match packs::write(&path, &pack) {
            Ok(()) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                host.succeed(host.say("Exported to {0}.", &name));
            }
            Err(error) => {
                log::warn(format_args!("Sharing a pack: {error}"));
                host.fail(host.language.text("That file couldn't be written. Try another folder.").into());
            }
        }
    }

    /// Lets the user choose a file. Returns its path.
    fn pack_pick(host) -> Option<String> {
        open_file(host, &[packs::EXTENSION.trim_start_matches('.')])
    }

    /// What is in a file, before it is kept.
    fn pack_read(host, path: String) -> Option<Draft> {
        match packs::read(Path::new(&path), host.language) {
            Ok(pack) => Some(pack.into()),
            Err(error) => {
                log::warn(format_args!("Opening a pack: {error}"));
                let unreadable = || host.language.text("That file couldn't be read.").to_owned();
                host.fail(error.text(host.language).unwrap_or_else(unreadable));
                None
            }
        }
    }

    /// What a pack would bring to this PC, for the question before anything is installed.
    fn pack_missing(host, id: String) -> Missing {
        let about = find(host, &id).map(|pack| pack.apps).unwrap_or_default();
        let answered = host.ask_store_once(&about).is_ok();
        let mut missing = Missing { answered, direct: Vec::new(), store: Vec::new() };
        // Again, because it may have been changed or deleted meanwhile.
        let Some(pack) = find(host, &id).filter(|_| answered) else { return missing };
        for app in &pack.apps {
            if !host.is_pack_app_installed(app) && !host.is_on_its_way(&app.store_id) {
                let item = host.store_item(&app.store_id, &app.name);
                if item.is_store_only { missing.store.push(item) } else { missing.direct.push(item) }
            }
        }
        missing
    }

    fn pack_collection(host, id: String) {
        let Some(pack) = find(host, &id) else { return };
        let here = pack.apps.iter().filter(|app| host.pack_app_in_library(app).is_some());
        let mut collector = PackCollector::new(&pack, here.cloned().collect());
        collector.collect(&host.library, |app| host.pack_app_in_library(app));
        let Some(id) = collector.collection_id().map(str::to_owned) else { return };
        let library = host.library.data();
        let count = library.collections.iter().find(|c| c.id == id).map_or(0, |c| c.app_ids.len());
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        let name = [Value::Text(&pack.name)];
        let (one, many) = ("{0} app is now in {1}.", "{0} apps are now in {1}.");
        let text = host.language.count(count, one, many, &name);
        host.offer(Kind::Success, &text, host.language.text("Show"), move |host| {
            windows::go(host, &format!("collection:{id}"));
        });
    }
}
