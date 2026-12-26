//! Which apps are shown, and in which order.

use crate::chars::{ends_ignoring_case, is_blank, same_ignoring_case};
use crate::model::{
    AppEntry, AppUserData, Catalog, EntryKind, LaunchKind, LaunchSpec, LibraryData, Moment,
    Settings, SortMode, Source, looks_like_uri,
};
use crate::own_name;
use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;
use std::sync::LazyLock;

const HALF_LIFE_DAYS: f64 = 10.0;
/// In steps of 100 nanoseconds.
const DAY: f64 = 864e9;

/// The order of names in the language of the user, without case. Windows knows it.
pub type NameOrder<'a> = &'a dyn Fn(&str, &str) -> Ordering;

/// An app that was found, with the choices of the user on top.
#[derive(Clone, Copy, Debug)]
pub struct ResolvedApp<'a> {
    pub entry: &'a AppEntry,
    pub user: &'a AppUserData,
}

impl<'a> ResolvedApp<'a> {
    pub fn id(&self) -> &'a str {
        &self.entry.id
    }

    pub fn name(&self) -> &'a str {
        filled(&self.user.name).unwrap_or(&self.entry.name)
    }

    pub fn category_id(&self) -> &'a str {
        let chosen = self.user.category_id.as_deref().filter(|id| !id.is_empty());
        chosen.unwrap_or(self.entry.auto_category.id())
    }

    pub fn is_manual(&self) -> bool {
        self.entry.sources.has(Source::Manual)
    }

    /// What to start.
    pub fn launch(&self) -> LaunchSpec {
        let arguments = filled(&self.user.arguments).map(String::from);
        let working_directory = filled(&self.user.working_directory).map(String::from);
        if let Some(target) = filled(&self.user.target) {
            let is_uri = looks_like_uri(target);
            return LaunchSpec {
                kind: if is_uri {
                    LaunchKind::Uri
                } else {
                    LaunchKind::ShellItem
                },
                target: target.into(),
                arguments,
                working_directory,
            };
        }
        if arguments.is_none() && working_directory.is_none() {
            return self.entry.launch.clone();
        }

        // Windows does not reliably hand arguments to a shortcut, so what it points at is started instead.
        let entry = self.entry;
        let can_start_program = entry.launch.kind != LaunchKind::Uri && !entry.is_packaged();
        let program = entry
            .target_path
            .as_deref()
            .filter(|path| can_start_program && ends_ignoring_case(path, ".exe"));
        let found = program.map_or_else(
            || entry.launch.clone(),
            |path| LaunchSpec {
                kind: LaunchKind::ShellItem,
                target: path.into(),
                arguments: entry.arguments.clone(),
                working_directory: entry.working_directory.clone(),
            },
        );
        LaunchSpec {
            arguments: arguments.or(found.arguments),
            working_directory: working_directory.or(found.working_directory),
            ..found
        }
    }
}

fn filled(text: &Option<String>) -> Option<&str> {
    text.as_deref().filter(|t| !is_blank(Some(t)))
}

/// How much an app is used. A start counts for less the longer it is ago: half as much every ten days.
pub fn usage(user: &AppUserData, now: Moment) -> f64 {
    let weight = |&start| {
        let days = now.ticks_since(start) as f64 / DAY;
        0.5f64.powf(days.max(0.0) / HALF_LIFE_DAYS)
    };
    user.recent_launches
        .iter()
        .map(weight)
        .fold(0.0, |all, one| all + one)
}

/// NaRa finds itself like any other app. It has no use for its own tile, and must never tidy its own shortcut away.
pub fn is_nara(entry: &AppEntry) -> bool {
    static THIS_PROGRAM: LazyLock<Option<String>> = LazyLock::new(|| {
        std::env::current_exe()
            .ok()?
            .into_os_string()
            .into_string()
            .ok()
    });
    let is_made_by_us = || {
        entry
            .publisher
            .as_deref()
            .is_some_and(|p| same_ignoring_case(p, own_name::PUBLISHER))
    };
    entry.target_path.as_deref().is_some_and(|path| {
        THIS_PROGRAM
            .as_deref()
            .is_some_and(|this| same_ignoring_case(this, path))
            || own_name::is_program(path) && is_made_by_us()
    })
}

/// Without what the settings and the user filter out.
pub fn resolve<'a>(
    catalog: &'a Catalog,
    library: &'a LibraryData,
    settings: &Settings,
    with_hidden: bool,
) -> Vec<ResolvedApp<'a>> {
    let apps = catalog
        .entries
        .iter()
        .filter(|e| !is_nara(e))
        .map(|entry| ResolvedApp {
            entry,
            user: library.get(&entry.id),
        });
    apps.filter(|ResolvedApp { entry, user }| {
        let is_wanted = (settings.show_helpers || !entry.kind.is_helper())
            && (settings.show_system_tools || entry.kind != EntryKind::SystemTool);
        // A favourite is always shown, whatever the filters say.
        !user.removed && (with_hidden || !user.hidden) && (user.favorite || is_wanted)
    })
    .collect()
}

pub fn sort(
    apps: &mut [ResolvedApp],
    mode: SortMode,
    custom_order: &[String],
    now: Moment,
    names: NameOrder,
) {
    apps.sort_by(|a, b| names(a.name(), b.name()));
    match mode {
        SortMode::Name => {}
        SortMode::Custom => sort_in_order(apps, custom_order),
        SortMode::MostUsed => {
            apps.sort_by(|a, b| usage(b.user, now).total_cmp(&usage(a.user, now)))
        }
        SortMode::RecentlyUsed => {
            apps.sort_by_key(|a| Reverse(a.user.last_launched.unwrap_or_default()))
        }
        SortMode::RecentlyInstalled => {
            apps.sort_by_key(|a| Reverse(a.entry.installed_at.unwrap_or(a.entry.first_seen)))
        }
    }
}

/// Those in the list first, in its order. The others stay in theirs.
pub fn sort_in_order(apps: &mut [ResolvedApp], order: &[String]) {
    let rank: HashMap<_, _> = order
        .iter()
        .enumerate()
        .rev()
        .map(|(at, id)| (id.as_str(), at))
        .collect();
    apps.sort_by_key(|a| rank.get(a.id()).copied().unwrap_or(usize::MAX));
}
