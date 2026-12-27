use super::commands;
use crate::actions::{is_web, open_store_page};
use crate::host::Host;
use crate::shop::{Item, ItemState, store_page};
use nara_core::language::Value;
use nara_core::store::{self, AppStore, Job, SHELF, StoreDetails, StoreError, StoreState};
use nara_core::{lock, log};
use nara_windows::system::compare_names;
use serde::Serialize;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

const APP_INSTALLER: &str = "9NBLGGH4NNS1";
/// Details are fetched for so many apps at once.
const AT_ONCE: usize = 4;

/// Of one app, whenever its state changes.
#[derive(Serialize)]
#[serde(transparent)]
pub struct ShownJob(Item);

impl ShownJob {
    pub fn of(host: &Host, job: &Job) -> Self {
        host.note_job(job);
        Self(host.store_item(&job.id, &job.name))
    }
}

#[derive(Serialize)]
pub struct Section {
    name: &'static str,
    items: Vec<Item>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shelf {
    /// "Ready", "Missing", "Outdated", "Blocked" or "Offline". `None` as long as nobody has asked.
    state: Option<String>,
    sections: Vec<Section>,
    is_fresh: bool,
}

/// What the user reads before an app is installed.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    id: String,
    name: String,
    is_known: bool,
    /// Publisher and version.
    line: String,
    needs_admin: bool,
    website: Option<String>,
    license: String,
    license_url: Option<String>,
    has_license: bool,
    terms: Vec<Terms>,
}

#[derive(Serialize)]
pub struct Terms {
    title: String,
    text: Option<String>,
    url: Option<String>,
}

#[derive(Default, Serialize)]
pub struct Details {
    ready: Vec<About>,
    /// What to tell about the others.
    notes: Vec<String>,
}

fn web(address: Option<&String>) -> Option<String> {
    address.filter(|address| is_web(address)).cloned()
}

fn about(host: &Host, details: &StoreDetails) -> About {
    let language = host.language;
    let offer = store::find(&details.id);
    let version = language.fill("Version {0}", &[Value::Text(&details.version)]);
    let line = [Value::Text(&details.publisher), Value::Text(&version)];
    About {
        id: details.id.clone(),
        name: details.name.clone(),
        is_known: offer.is_some(),
        line: language.fill("{0} · {1}", &line),
        needs_admin: details.needs_admin,
        website: web(details.website.as_ref()),
        license: match &details.license {
            Some(name) => language.fill("License: {0}", &[Value::Text(name)]),
            None => language.text("License").to_owned(),
        },
        license_url: web(details.license_url.as_ref()),
        has_license: details.license.is_some(),
        terms: details
            .terms
            .iter()
            .map(|terms| Terms {
                title: terms
                    .title
                    .clone()
                    .unwrap_or_else(|| language.text("Terms").to_owned()),
                text: terms.text.clone(),
                url: web(terms.url.as_ref()),
            })
            .collect(),
    }
}

/// Several at once, in the order of the ids.
fn fetch(host: &Host, ids: &[String]) -> Vec<Result<Option<StoreDetails>, StoreError>> {
    let (next, results) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(ids.len()) {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(id) = ids.get(at) else { return };
                    let details = host.store.details(id);
                    lock(&results).push((at, details));
                }
            });
        }
    });
    let mut results = std::mem::take(&mut *lock(&results));
    results.sort_by_key(|(at, _)| *at);
    results.into_iter().map(|(_, details)| details).collect()
}

fn joined(host: &Host, names: &[String]) -> String {
    names.join(host.language.text(", "))
}

pub fn open_page(host: &Arc<Host>, id: &str) {
    if let Some(page) = store_page(id) {
        open_store_page(host, page.rsplit('=').next().unwrap_or(page));
    }
}

commands! {
    fn store_shelf(host) -> Shelf {
        let mut sections: Vec<_> = SHELF.iter().map(|section| Section {
            name: host.language.text(section.name),
            items: section.offers.iter().map(|offer| host.offer_item(offer)).filter(|item| !item.is_gone).collect(),
        }).filter(|section| !section.items.is_empty()).collect();
        // What was found by searching, or failed, would otherwise be out of sight.
        let recent: Vec<_> = host.shop.fetched().iter().map(|(id, name)| host.store_item(id, name)).filter(|item| {
            if item.color.is_none() { item.state != ItemState::Available } else { item.state == ItemState::Failed }
        }).collect();
        if !recent.is_empty() {
            sections.insert(0, Section { name: host.language.text("Recent downloads"), items: recent });
        }
        Shelf {
            state: host.shop.state().map(|state| format!("{state:?}")),
            sections,
            is_fresh: host.shop.is_fresh(),
        }
    }

    /// Goes online, so only once somebody opens the page.
    fn store_connect(host) { host.connect_store(); }

    /// Asks again what is installed. `more` are the results of a search.
    fn store_refresh(host, more: Vec<String>) -> bool { host.ask_store(&more).is_ok() }

    /// Sets WinGet up, or opens the Microsoft Store where only that can help.
    fn store_set_up(host) {
        if host.shop.state() == Some(StoreState::Missing) && host.store.set_up() {
            let state = host.connect_store();
            // Windows also reports success when it set up an App Installer from before WinGet was a part of it.
            if !matches!(state, StoreState::Missing | StoreState::Outdated) {
                return;
            }
        }
        open_store_page(host, APP_INSTALLER);
    }

    /// Those that NaRa recommends come first: many apps carry the name of a famous one, and only one of them is it.
    fn store_on_shelf(host, text: String) -> Vec<Item> {
        let offers = store::on_shelf(&text).into_iter().filter_map(store::find);
        offers.map(|offer| host.offer_item(offer)).filter(|item| !item.is_gone).collect()
    }

    /// How those that were found by searching are now. Each with its id and its name.
    fn store_items(host, items: Vec<(String, String)>) -> Vec<Item> {
        items.iter().map(|(id, name)| host.store_item(id, name)).collect()
    }

    /// `None`: there was no answer.
    fn store_search(host, text: String) -> Option<Vec<Item>> {
        match host.store.search(&store::for_winget(&text)) {
            Ok(found) => {
                // There is an answer again, so the connection is back. Before what was found is learned: this forgets what was known.
                if host.shop.state() == Some(StoreState::Offline) {
                    host.connect_store();
                }
                host.shop.learn(&found);
                Some(found.iter().map(|app| host.store_item(&app.id, &app.name)).collect())
            }
            Err(error) => {
                log::warn(format_args!("Searching apps: {error:?}"));
                host.set_store_offline();
                None
            }
        }
    }

    fn store_details(host, ids: Vec<String>) -> Details {
        let language = host.language;
        let mut answer = Details::default();
        let (mut silent, mut without) = (Vec::new(), Vec::new());
        for (id, details) in ids.iter().zip(fetch(host, &ids)) {
            match details {
                Ok(Some(details)) => {
                    host.shop.keep_details(&details);
                    answer.ready.push(about(host, &details));
                }
                Ok(None) => without.push(host.store_name(id)),
                Err(error) => {
                    log::warn(format_args!("Details of {id}: {error:?}"));
                    silent.push(host.store_name(id));
                }
            }
        }
        if !silent.is_empty() {
            answer.notes.push(if answer.ready.is_empty() {
                StoreError::Unreachable.text(language)
            } else {
                host.say("Left out for now, because there was no answer: {0}", &joined(host, &silent))
            });
        }
        let text = "There are no details of {0} for this PC right now, so it is left out.";
        answer.notes.extend(without.iter().map(|name| host.say(text, name)));
        answer
    }

    /// Only what was shown, and with the terms that were shown. Should there be others by then, the installation stops and says so.
    fn store_install(host, ids: Vec<String>, collect: Option<String>) {
        // The setup of the update is going to close NaRa, and an installation with it.
        let added = host.unless_updating(|| {
            let mut added = Vec::new();
            for id in ids {
                if let Some(details) = host.shop.details(&id).filter(|_| store_page(&id).is_none()) {
                    let name = store::find(&id).map_or(details.name, |offer| offer.name.to_owned());
                    host.queue.add(&id, &name, details.terms);
                    added.push(id);
                }
            }
            added
        });
        let Some(added) = added else { return host.tell("open-update", ()) };
        if let Some(pack) = collect.and_then(|id| super::packs::find(host, &id)) && !added.is_empty() {
            host.shop.collect_afterwards(pack, added);
        }
    }

    fn store_cancel(host, id: String) {
        if let Some(job) = host.queue.find(&id) {
            host.queue.cancel(&job);
        }
    }

    fn store_page_open(host, id: String) { open_page(host, &id); }

    /// What is installed here and can be had from WinGet, for a pack. `None`: there was no answer.
    fn store_installed(host) -> Option<Vec<Item>> {
        let found = host.store.installed().inspect_err(|error| {
            log::warn(format_args!("What is installed: {error:?}"));
        }).ok()?;
        host.shop.learn(&found);
        let found = found.iter().filter(|app| !nara_core::packs::is_runtime(&app.id));
        let mut items: Vec<_> = found.map(|app| host.store_item(&app.id, &app.name)).collect();
        items.sort_by(|a, b| compare_names(&a.name, &b.name));
        Some(items)
    }

    /// The same without a connection: only what is on the shelf, and also what only the Microsoft Store has.
    fn shelf_installed(host) -> Vec<Item> {
        let names = host.names();
        let offers = SHELF.iter().flat_map(|section| section.offers);
        let here = offers.filter(|offer| names.find(offer.name).is_some());
        let mut items: Vec<_> = here.map(|offer| host.offer_item(offer)).collect();
        items.sort_by(|a, b| compare_names(&a.name, &b.name));
        items
    }
}
