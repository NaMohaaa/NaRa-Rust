//! What NaRa knows about apps that can be installed: what WinGet has said, what is on its way, and what the library already has.

use crate::host::Host;
use nara_core::chars::{lower, same_ignoring_case};
use nara_core::diary::DiaryKind;
use nara_core::discovery::NameKey;
use nara_core::language::Value;
use nara_core::packs::{Pack, PackApp};
use nara_core::store::{
    self, AppStore, JobState, Offer, StoreApp, StoreDetails, StoreError, StoreProgress,
    StoreResult, StoreState,
};
use nara_core::{lock, log};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

const REFRESH_AFTER: Duration = Duration::from_mins(1);

/// Ids are the same whatever their case, so all of them are kept in lower case here.
#[derive(Default)]
struct Known {
    state: Option<StoreState>,
    found: HashMap<String, StoreApp>,
    /// What was in a question that WinGet answered.
    asked: HashSet<String>,
    /// Those that WinGet has recognised as installed. From then on it is believed as well when it says that one is gone.
    confirmed: HashSet<String>,
    refreshed: Option<Instant>,
    /// When the question of that answer was asked, and when something was last installed: an answer from before that is no longer true.
    began: Option<Instant>,
    outdated: Option<Instant>,
    /// What that question was about.
    latest: HashSet<String>,
    /// What the user has seen of an app before saying yes.
    details: HashMap<String, StoreDetails>,
    /// What was fetched since NaRa started, in this order.
    fetched: Vec<(String, String)>,
    /// Packs on their way that are to become a collection, with the ids that were missing.
    packs: Vec<(Pack, Vec<String>)>,
}

#[derive(Default)]
pub struct Shop {
    known: Mutex<Known>,
    /// One question at a time.
    asking: Mutex<()>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemState {
    Available,
    Waiting,
    Downloading,
    Installing,
    Installed,
    Failed,
}

/// An app that can be installed, the way the page draws it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub name: String,
    pub text: String,
    /// Of its plate, for apps on the shelf: somebody has looked at who makes those.
    pub color: Option<&'static str>,
    /// Only the Microsoft Store has it, which then does everything else.
    pub is_store_only: bool,
    pub state: ItemState,
    pub percent: Option<u32>,
    pub error: Option<String>,
    /// Its counterpart in the library, once NaRa has found it.
    pub app: Option<String>,
    /// WinGet no longer has it.
    pub is_gone: bool,
}

/// The diary says who it was. A scan may find the app before its setup has ended, so this counts from the moment it begins.
fn is_own_work(state: &JobState) -> bool {
    matches!(
        state,
        JobState::Running(StoreProgress::Installing | StoreProgress::Finishing)
            | JobState::Ended(StoreResult::Installed { .. }, _)
    )
}

impl Known {
    fn is_fresh(&self) -> bool {
        self.refreshed
            .is_some_and(|when| when.elapsed() < REFRESH_AFTER)
            && self.began >= self.outdated
    }
}

impl Shop {
    pub fn state(&self) -> Option<StoreState> {
        lock(&self.known).state
    }

    fn official_name(&self, id: &str) -> Option<String> {
        lock(&self.known)
            .found
            .get(&lower(id))
            .map(|app| app.name.clone())
    }

    pub fn learn(&self, found: &[StoreApp]) {
        let mut known = lock(&self.known);
        for app in found {
            let id = lower(&app.id);
            if app.installed.is_some() {
                known.confirmed.insert(id.clone());
            }
            known.asked.insert(id.clone());
            known.found.insert(id, app.clone());
        }
    }

    pub fn is_known(&self, id: &str) -> bool {
        lock(&self.known).asked.contains(&lower(id))
    }

    pub fn has_answered(&self) -> bool {
        lock(&self.known).refreshed.is_some()
    }

    pub fn is_fresh(&self) -> bool {
        lock(&self.known).is_fresh()
    }

    /// Whether the last answer still counts and was also about these.
    fn is_fresh_about<'a>(&self, mut ids: impl Iterator<Item = &'a str>) -> bool {
        let known = lock(&self.known);
        known.is_fresh()
            && ids.all(|id| store_page(id).is_some() || known.latest.contains(&lower(id)))
    }

    pub fn is_outdated(&self) {
        let mut known = lock(&self.known);
        known.refreshed = None;
        known.outdated = Some(Instant::now());
    }

    pub fn keep_details(&self, details: &StoreDetails) {
        lock(&self.known)
            .details
            .insert(lower(&details.id), details.clone());
    }

    pub fn details(&self, id: &str) -> Option<StoreDetails> {
        lock(&self.known).details.get(&lower(id)).cloned()
    }

    pub fn fetched(&self) -> Vec<(String, String)> {
        lock(&self.known).fetched.clone()
    }

    pub fn collect_afterwards(&self, pack: Pack, missing: Vec<String>) {
        lock(&self.known).packs.push((pack, missing));
    }

    /// Packs of which nothing is on its way any more.
    pub fn finished_packs(&self, is_busy: impl Fn(&str) -> bool) -> Vec<(Pack, Vec<String>)> {
        let mut known = lock(&self.known);
        let packs = std::mem::take(&mut known.packs);
        let is_busy = |(pack, _): &(Pack, _)| pack.apps.iter().any(|app| is_busy(&app.store_id));
        let (busy, finished) = packs.into_iter().partition(is_busy);
        known.packs = busy;
        finished
    }
}

/// What the Microsoft Store has and WinGet does not.
pub fn store_page(id: &str) -> Option<&'static str> {
    store::find(id)?.store_page
}

impl Host {
    /// Connects, and asks what is installed: only then is it ready. May take a while on a new PC.
    pub fn connect_store(&self) -> StoreState {
        let mut state = self.store.open();
        if state == StoreState::Ready && self.ask_store(&[]).is_err() {
            state = StoreState::Offline;
        }
        lock(&self.shop.known).state = Some(state);
        state
    }

    pub fn set_store_offline(&self) {
        lock(&self.shop.known).state = Some(StoreState::Offline);
    }

    /// Asks what is installed: of the shelf, of what was fetched, of all packs, and of these.
    pub fn ask_store(&self, more: &[String]) -> Result<(), StoreError> {
        let turn = lock(&self.shop.asking);
        self.ask_store_now(more, &turn)
    }

    /// The same, unless somebody has just got the answer, perhaps while this waited for its turn. WinGet can take most of a minute.
    pub fn ask_store_once(&self, about: &[PackApp]) -> Result<(), StoreError> {
        let turn = lock(&self.shop.asking);
        if self
            .shop
            .is_fresh_about(about.iter().map(|app| app.store_id.as_str()))
        {
            return Ok(());
        }
        self.ask_store_now(&[], &turn)
    }

    fn ask_store_now(&self, more: &[String], _turn: &MutexGuard<'_, ()>) -> Result<(), StoreError> {
        let began = Instant::now();
        let shelf = store::SHELF.iter().flat_map(|section| section.offers);
        let packs = self.packs.data();
        let ready = nara_core::packs::templates::create(self.language);
        let in_packs = packs.packs.iter().chain(&ready).flat_map(|pack| &pack.apps);
        let mut ids: Vec<String> = shelf.map(|offer| offer.id.to_owned()).collect();
        ids.extend(in_packs.map(|app| app.store_id.clone()));
        ids.extend(self.shop.fetched().into_iter().map(|(id, _)| id));
        ids.extend(more.iter().cloned());
        let mut seen = HashSet::new();
        ids.retain(|id| store_page(id).is_none() && seen.insert(lower(id)));
        let found = self.store.find(&ids).inspect_err(|error| {
            log::warn(format_args!("What is installed: {error:?}"));
        })?;
        {
            let mut known = lock(&self.shop.known);
            for id in &ids {
                known.found.remove(&lower(id));
            }
            known.asked.extend(seen.iter().cloned());
            known.latest = seen;
            known.refreshed = Some(Instant::now());
            known.began = Some(began);
        }
        self.shop.learn(&found);
        Ok(())
    }

    /// In the library, by what the shelf or WinGet calls it.
    fn in_library(&self, name: &str, id: &str) -> Option<String> {
        let names = self.names();
        let official = self.shop.official_name(id);
        let found = names
            .find(name)
            .or_else(|| names.find(official.as_deref()?));
        found.map(str::to_owned)
    }

    /// The same for an app of a pack, whose version counts: WinGet's name of it often has one that the name in the pack lacks.
    pub fn pack_app_in_library(&self, app: &PackApp) -> Option<String> {
        let names = self.names();
        let official = self.shop.official_name(&app.store_id);
        let version = official
            .as_deref()
            .and_then(|name| NameKey::of(name).version);
        let version = version.as_deref();
        let found = names
            .find_version(&app.name, version)
            .or_else(|| names.find_version(official.as_deref()?, version));
        found.map(str::to_owned)
    }

    /// WinGet does not recognise everything that it has installed, and then a finished job knows better.
    fn is_installed(&self, id: &str) -> bool {
        let known = lock(&self.shop.known);
        let id = lower(id);
        if known
            .found
            .get(&id)
            .is_some_and(|app| app.installed.is_some())
        {
            return true;
        }
        let is_confirmed = known.confirmed.contains(&id);
        drop(known);
        let job = self.queue.find(&id);
        !is_confirmed && job.is_some_and(|job| job.has_just_installed(Instant::now()))
    }

    pub fn is_pack_app_installed(&self, app: &PackApp) -> bool {
        self.is_installed(&app.store_id) || self.pack_app_in_library(app).is_some()
    }

    pub fn is_on_its_way(&self, id: &str) -> bool {
        self.queue.find(id).is_some_and(|job| job.is_active())
    }

    /// As WinGet or the shelf calls it, and never as somebody's pack does.
    pub fn store_name(&self, id: &str) -> String {
        let offer = store::find(id).map(|offer| offer.name.to_owned());
        offer
            .or_else(|| self.shop.official_name(id))
            .unwrap_or_else(|| id.to_owned())
    }

    pub fn offer_item(&self, offer: &'static Offer) -> Item {
        self.store_item(offer.id, offer.name)
    }

    pub fn store_item(&self, id: &str, name: &str) -> Item {
        let offer = store::find(id);
        let name = offer.map_or(name, |offer| offer.name);
        let is_store_only = store_page(id).is_some();
        let mut item = Item {
            id: id.to_owned(),
            name: name.to_owned(),
            text: offer
                .map(|offer| self.language.text(offer.text).to_owned())
                .unwrap_or_default(),
            color: offer.map(|offer| offer.color),
            is_store_only,
            state: ItemState::Available,
            percent: None,
            error: None,
            app: None,
            is_gone: false,
        };
        if is_store_only {
            item.app = self.in_library(name, id);
            if item.app.is_some() {
                item.state = ItemState::Installed;
            }
            return item;
        }
        item.is_gone = {
            let (known, id) = (lock(&self.shop.known), lower(id));
            known.asked.contains(&id) && !known.found.contains_key(&id)
        };
        let job = self.queue.find(id).map(|job| job.state());
        match job {
            Some(JobState::Waiting | JobState::Running(StoreProgress::Waiting)) => {
                item.state = ItemState::Waiting;
            }
            Some(JobState::Running(StoreProgress::Downloading(share))) => {
                item.state = ItemState::Downloading;
                item.percent = share.map(|share| (share * 100.0).clamp(0.0, 100.0) as u32);
            }
            Some(JobState::Running(_)) => item.state = ItemState::Installing,
            _ if self.is_installed(id) => {
                item.state = ItemState::Installed;
                item.app = self.in_library(name, id);
            }
            Some(JobState::Ended(StoreResult::Failed(error), _)) => {
                item.state = ItemState::Failed;
                item.error = Some(error.text(self.language));
            }
            _ => {}
        }
        item
    }

    /// A job began, went on or ended.
    pub fn note_job(&self, job: &store::Job) {
        if is_own_work(&job.state()) {
            self.diary.note_own_work(&job.name, DiaryKind::Added);
        }
        let mut known = lock(&self.shop.known);
        if !known
            .fetched
            .iter()
            .any(|(id, _)| same_ignoring_case(id, &job.id))
        {
            known.fetched.push((job.id.clone(), job.name.clone()));
        }
        if matches!(
            job.state(),
            JobState::Ended(StoreResult::Installed { .. }, _)
        ) {
            known.confirmed.remove(&lower(&job.id));
        }
    }

    pub fn nothing_found(&self, text: &str) -> String {
        self.language
            .fill("Nothing found for “{0}”", &[Value::Text(text)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_counts_only_for_what_was_asked_and_until_something_is_installed() {
        let shop = Shop::default();
        let answer = |began| {
            let mut known = lock(&shop.known);
            known.asked.insert("maker.searched".to_owned());
            known.latest = HashSet::from(["maker.app".to_owned()]);
            known.refreshed = Some(Instant::now());
            known.began = Some(began);
        };
        assert!(!shop.is_fresh_about(["Maker.App"].into_iter()));
        let before = Instant::now();
        answer(before);
        assert!(shop.is_fresh_about(["Maker.App"].into_iter()));
        assert!(!shop.is_fresh_about(["Maker.App", "Maker.Other"].into_iter()));
        // Known from a search at some time, which says nothing about now.
        assert!(!shop.is_fresh_about(["Maker.Searched"].into_iter()));

        std::thread::sleep(Duration::from_millis(2));
        shop.is_outdated();
        assert!(!shop.is_fresh());
        // This one was on its way while something was installed.
        answer(before);
        assert!(!shop.is_fresh());
        std::thread::sleep(Duration::from_millis(2));
        answer(Instant::now());
        assert!(shop.is_fresh());
    }

    #[test]
    fn what_nara_installs_is_its_own_work_from_the_moment_the_setup_runs() {
        assert!(!is_own_work(&JobState::Waiting));
        let loading = StoreProgress::Downloading(Some(0.5));
        assert!(!is_own_work(&JobState::Running(loading)));
        assert!(is_own_work(&JobState::Running(StoreProgress::Installing)));
        let failed = StoreResult::Failed(StoreError::NoSpace);
        assert!(!is_own_work(&JobState::Ended(failed, Instant::now())));
    }
}
