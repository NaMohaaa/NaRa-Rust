//! Turns the findings of all sources into one entry per application. The order of the findings does not matter.
//!
//! Steps: drop what points nowhere, join candidates that share an identity key, join the rest only when name and place agree, add
//! what the registry knows, drop guesses that a better source already covers, then choose name, way to start and a lasting id.

mod group;
mod item;

use super::digest::short_id;
use super::{keys, names, paths, publishers};
use crate::chars;
use crate::model::{
    AppCandidate, AppEntry, Catalog, Category, EntryKind, LaunchKind, Moment, Source, Sources,
};
use group::Group;
use item::Item;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathState {
    Exists,
    /// The drive is there, the file is not.
    Missing,
    /// On a drive that is not connected or on the network: no reason to forget the app.
    Away,
}

pub trait PathProbe {
    fn check(&self, path: &str) -> PathState;
}

pub struct Context<'a> {
    pub now: Moment,
    /// Folders the user added: what is found there is wanted, even next to a better known app.
    pub extra_folders: &'a [String],
    /// Tells dead shortcuts from living ones. Without it every target counts as present.
    pub paths: Option<&'a dyn PathProbe>,
    /// Sees the finished entry. Without it everything is "other".
    pub categorize: Option<&'a dyn Fn(&AppEntry) -> Category>,
}

pub fn merge(
    candidates: Vec<AppCandidate>,
    previous: &Catalog,
    context: &Context,
) -> Vec<AppEntry> {
    let candidates = mark_uninstallers(candidates);
    let mut items: Vec<Item> = candidates
        .into_iter()
        .map(|c| Item::new(c, context.extra_folders))
        .collect();
    items.sort_by(Item::compare);
    let registry: Vec<&Item> = items
        .iter()
        .filter(|i| i.candidate.source == Source::Registry)
        .collect();
    let living: Vec<&Item> = items
        .iter()
        .filter(|i| can_start(i, context.paths))
        .collect();

    let mut groups = join_by_key(&living);
    attach_aliases(&mut groups, &registry);
    let mut groups = join_by_product(groups);
    attach_registry(&mut groups, &registry);
    let groups = drop_covered_guesses(groups);

    let identities = assign_ids(&groups, previous);
    let names = choose_names(&groups);
    let mut entries: Vec<AppEntry> = groups
        .iter()
        .zip(identities)
        .zip(names)
        .filter_map(|((group, identity), name)| {
            let mut entry = build(group, identity, name, context.now)?;
            entry.auto_category = context
                .categorize
                .map_or(Category::Other, |categorize| categorize(&entry));
            Some(entry)
        })
        .collect();
    sort_entries(&mut entries);
    entries
}

pub(crate) fn sort_entries(entries: &mut [AppEntry]) {
    entries.sort_by(|a, b| {
        chars::compare_ignoring_case(&a.name, &b.name).then_with(|| chars::compare(&a.id, &b.id))
    });
}

// ---- Which candidates count ------------------------------------------------------------------------

/// The command Windows runs to remove a program is not that program, whatever the shortcut to it is called and in which language.
/// A shortcut or file with the very name of the product is believed, for the odd record that names the app itself.
fn mark_uninstallers(mut candidates: Vec<AppCandidate>) -> Vec<AppCandidate> {
    let mut products: HashMap<String, HashSet<String>> = HashMap::new();
    for c in &candidates {
        if let Some(key) = &c.uninstall_key {
            products
                .entry(key.clone())
                .or_default()
                .insert(names::NameKey::of(&c.name).base);
        }
    }
    if products.is_empty() {
        return candidates;
    }
    for c in &mut candidates {
        if c.kind != EntryKind::App || matches!(c.source, Source::Manual | Source::Registry) {
            continue;
        }
        let Some(path) = keys::file_path(c) else {
            continue;
        };
        let removes = keys::exe_keys(path, c.arguments.as_deref())
            .first()
            .and_then(|key| products.get(key));
        if let Some(products) = removes
            && !products.contains(&names::NameKey::of(&c.name).base)
            && !products.contains(&names::fold(paths::file_stem(path)))
        {
            c.kind = EntryKind::Uninstaller;
            c.kind_reason = Some("Uninstaller".to_owned());
        }
    }
    candidates
}

fn can_start(item: &Item, probe: Option<&dyn PathProbe>) -> bool {
    let c = &item.candidate;
    let Some(launch) = c.launch.as_ref().filter(|_| !c.enrich_only) else {
        return false;
    };
    let Some(probe) = probe else {
        return true;
    };
    let needed = [
        keys::file_path(c),
        (launch.kind == LaunchKind::ShellItem).then_some(launch.target.as_str()),
        c.install_location
            .as_deref()
            .filter(|_| c.source == Source::Games),
    ];
    needed
        .into_iter()
        .flatten()
        .all(|path| probe.check(path) != PathState::Missing)
}

// ---- Joining ---------------------------------------------------------------------------------------

fn join_by_key<'a>(items: &[&'a Item]) -> Vec<Group<'a>> {
    let mut by_key: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        for key in &item.keys {
            by_key.entry(key).or_default().push(i);
        }
    }

    // Each points to an earlier one of its group, the first of a group to itself.
    let mut parents: Vec<usize> = (0..items.len()).collect();
    fn first(parents: &mut [usize], mut i: usize) -> usize {
        while parents[i] != i {
            parents[i] = parents[parents[i]];
            i = parents[i];
        }
        i
    }
    for (key, members) in &by_key {
        for (at, &x) in members.iter().enumerate() {
            for &y in &members[at + 1..] {
                if can_share(key, items[x], items[y]) {
                    let (p, q) = (first(&mut parents, x), first(&mut parents, y));
                    parents[p.max(q)] = p.min(q);
                }
            }
        }
    }

    let mut groups: BTreeMap<usize, Vec<&'a Item>> = BTreeMap::new();
    for (i, item) in items.iter().enumerate() {
        groups.entry(first(&mut parents, i)).or_default().push(item);
    }
    let make = |members: Vec<&'a Item>| {
        let mut group = Group::new(members[0]);
        group.absorb(&members[1..], &BTreeSet::new());
        group
    };
    groups.into_values().map(make).collect()
}

fn can_share(key: &str, a: &Item, b: &Item) -> bool {
    // An app and its uninstaller are never one entry, even if a vendor reuses the program for both.
    if a.is_uninstaller() != b.is_uninstaller() {
        return false;
    }
    // Only package ids are guaranteed unique. Sloppy desktop programs ship ids copied from samples, so ask for a second sign.
    let is_package = |i: &Item| i.candidate.package_family_name.is_some();
    if !key.starts_with("aumid:")
        || is_package(a)
        || is_package(b)
        || a.file.is_none()
        || b.file.is_none()
    {
        return true;
    }
    a.file == b.file || is_same(&a.root, &b.root) || a.name.base == b.name.base
}

/// Both known and equal.
fn is_same(a: &Option<String>, b: &Option<String>) -> bool {
    a.is_some() && a == b
}

fn attach_aliases<'a>(groups: &mut [Group<'a>], registry: &[&'a Item]) {
    let mut by_file: HashMap<&str, Vec<&'a str>> = HashMap::new();
    for record in registry {
        if let Some(file) = record
            .file
            .as_deref()
            .filter(|f| !f.starts_with("c:\\windows\\"))
        {
            by_file.entry(file).or_default().push(&record.name.base);
        }
    }
    for group in groups {
        for item in group.items.iter().filter(|i| i.arguments.is_empty()) {
            let names = item.file.as_deref().and_then(|file| by_file.get(file));
            group.aliases.extend(names.into_iter().flatten());
        }
    }
}

/// Same name plus evidence of being the same product. Repeats until nothing changes, because each join adds evidence.
fn join_by_product(mut groups: Vec<Group>) -> Vec<Group> {
    while let Some((into, from)) = best_pair(&groups) {
        let gone = groups.remove(from);
        groups[into].absorb(&gone.items, &gone.aliases);
    }
    groups
}

/// The two groups that most certainly are one product, the one that stays first.
fn best_pair(groups: &[Group]) -> Option<(usize, usize)> {
    let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, group) in groups.iter().enumerate().filter(|(_, g)| !g.is_helper()) {
        for name in group.name_bases() {
            by_name.entry(name).or_default().push(i);
        }
    }
    let mut best = None;
    let mut best_score = 0;
    for same in by_name.values() {
        for (at, &x) in same.iter().enumerate() {
            for &y in &same[at + 1..] {
                let score = same_product_score(&groups[x], &groups[y]);
                if score > best_score {
                    best = Some((x, y));
                    best_score = score;
                }
            }
        }
    }
    best
}

/// 0 when the groups must stay apart; higher for better evidence.
fn same_product_score(a: &Group, b: &Group) -> u32 {
    // Web apps, Store apps and library games have exact ids. If those differed, a similar name means nothing.
    if a.is_hosted()
        || b.is_hosted()
        || a.package().is_some()
        || b.package().is_some()
        || a.has_exact_id() && b.has_exact_id()
    {
        return 0;
    }
    let (left, right) = (&a.name_item.name, &b.name_item.name);
    if names::versions_conflict(left.version.as_deref(), right.version.as_deref()) {
        return 0;
    }
    // "Cheat Engine" and "Cheat Engine (64-bit)" side by side in the Start menu are the vendor's two programs.
    let both_listed = a.is_vendor_listed() && b.is_vendor_listed();
    let both_known = left.architecture.is_some() && right.architecture.is_some();
    if left.architecture != right.architecture && (both_listed || both_known) {
        return 0;
    }

    let mut score = 0;
    for x in &a.items {
        for y in &b.items {
            if is_same(&x.file, &y.file) && x.arguments != y.arguments {
                return 0;
            }
            score = score.max(evidence(x, y));
        }
    }
    score
}

fn evidence(x: &Item, y: &Item) -> u32 {
    let is_inside = |inner: &Item, outer: &Item| match (&inner.file, &outer.location) {
        (Some(file), Some(location)) => paths::is_below(file, location),
        _ => false,
    };
    let publishers = || {
        publishers::same(
            x.candidate.publisher.as_deref(),
            y.candidate.publisher.as_deref(),
        )
    };
    match () {
        () if is_same(&x.file, &y.file) => 4,
        () if is_same(&x.product, &y.product) || is_inside(y, x) || is_inside(x, y) => 3,
        () if is_same(&x.root, &y.root) => 2,
        // Firefox puts a small "Firefox.exe" on the desktop that only starts the installed one.
        () if (x.is_loose_desktop_program() || y.is_loose_desktop_program()) && publishers() => 1,
        () => 0,
    }
}

// ---- What the registry knows -----------------------------------------------------------------------

struct Record<'a> {
    item: &'a Item,
    web_app: Option<String>,
    folder: Option<String>,
}

fn attach_registry<'a>(groups: &mut [Group<'a>], registry: &[&'a Item]) {
    let records: Vec<Record> = registry
        .iter()
        .map(|&item| Record {
            item,
            web_app: keys::web_app_id(item.candidate.arguments.as_deref()),
            folder: item
                .candidate
                .install_location
                .as_deref()
                .and_then(usable_folder),
        })
        .collect();
    let mut group_names: HashMap<&str, usize> = HashMap::new();
    for name in groups
        .iter()
        .filter(|g| g.kind().is_app_or_game())
        .flat_map(Group::name_bases)
    {
        *group_names.entry(name).or_default() += 1;
    }
    let mut record_names: HashMap<&str, usize> = HashMap::new();
    for record in registry {
        *record_names.entry(&record.name.base).or_default() += 1;
    }
    let is_only =
        |name: &str| group_names.get(name) == Some(&1) && record_names.get(name) == Some(&1);

    for group in groups {
        if group.package().is_some() || group.kind() == EntryKind::SystemTool {
            continue;
        }
        let bases = group.name_bases();
        let web_app = group
            .items
            .iter()
            .find_map(|i| keys::web_app_id(i.candidate.arguments.as_deref()));
        let is_web_app = web_app.is_some() || group.is_hosted();
        let mut best_score = 0;
        for record in &records {
            let score = if is_web_app || record.web_app.is_some() {
                if is_same(&record.web_app, &web_app) {
                    1000
                } else {
                    0
                }
            } else {
                registry_score(
                    group,
                    record,
                    bases.contains(record.item.name.base.as_str()),
                    is_only,
                )
            };
            // Some installers leave the entry of the version they replaced behind.
            let installed = |item: Option<&Item>| item.and_then(|i| i.candidate.installed_at);
            let is_newer = || {
                installed(group.registry)
                    .is_some_and(|known| installed(Some(record.item)) > Some(known))
            };
            if score > best_score || score == best_score && score > 0 && is_newer() {
                group.registry = Some(record.item);
                best_score = score;
            }
        }
        group.settle_name();
    }
}

fn registry_score(
    group: &Group,
    record: &Record,
    has_same_name: bool,
    is_only: impl Fn(&str) -> bool,
) -> usize {
    let bonus = if has_same_name { 50 } else { 0 }
        + if record.item.candidate.publisher.is_some() {
            5
        } else {
            0
        };
    let own_files = group
        .items
        .iter()
        .filter_map(|i| i.file.as_deref())
        .filter(|f| !paths::is_windows_path(f));
    for file in own_files {
        if record.item.file.as_deref() == Some(file) {
            return 500 + bonus;
        }
        if let Some(folder) = record
            .folder
            .as_deref()
            .filter(|folder| paths::is_below(file, folder))
        {
            return 100 + chars::length(folder).min(200) + bonus;
        }
    }
    let is_certain =
        has_same_name && group.kind().is_app_or_game() && is_only(&record.item.name.base);
    if is_certain { 10 } else { 0 }
}

/// Some installers register `C:\Program Files` or a drive root; that would claim everything.
fn usable_folder(folder: &str) -> Option<String> {
    paths::install_root_of_folder(folder).map(|_| paths::normalize(folder))
}

// ---- Guesses ---------------------------------------------------------------------------------------

/// Programs that were only found by looking into folders or the registry go when a shortcut, Store entry or game library already
/// leads to that product.
fn drop_covered_guesses(groups: Vec<Group>) -> Vec<Group> {
    let (mut guesses, mut kept): (Vec<_>, Vec<_>) = groups.into_iter().partition(Group::is_weak);
    // Registry before App Paths before folders, so the best guess for a product is the one that stays.
    guesses.sort_by(|a, b| Item::compare(a.launch(), b.launch()));
    let certain = kept.len();
    for guess in guesses {
        let is_known = |(i, known): (usize, &Group)| {
            (i >= certain || !known.is_helper())
                && (covers(known, &guess) || is_same_listing(known, &guess))
        };
        if !kept.iter().enumerate().any(is_known) {
            kept.push(guess);
        }
    }
    kept
}

fn covers(known: &Group, guess: &Group) -> bool {
    let is_below = |file: &Option<String>, folder: &Option<String>| match (file, folder) {
        (Some(file), Some(folder)) => paths::is_below(file, folder),
        _ => false,
    };
    guess.items.iter().filter(|g| g.file.is_some()).any(|g| {
        known.items.iter().any(|k| {
            is_below(&g.file, &k.location)
                || is_below(&k.file, &g.product)
                || is_below(&g.file, &k.product)
                // A folder scan offers one program per vendor folder, so any known program in there answers it.
                || g.candidate.source == Source::ProgramFolders && is_same(&g.root, &k.root)
        })
    })
}

/// The Store's "Copilot" and a copilotapp.exe by the same company would look like a duplicate to anyone.
fn is_same_listing(known: &Group, guess: &Group) -> bool {
    let (a, b) = (&known.name_item.name, &guess.name_item.name);
    if known.name_bases().is_disjoint(&guess.name_bases())
        || names::versions_conflict(a.version.as_deref(), b.version.as_deref())
    {
        return false;
    }
    let (a, b) = (known.publisher(), guess.publisher());
    a.is_none() || b.is_none() || publishers::same(a.as_deref(), b.as_deref())
}

// ---- Ids -------------------------------------------------------------------------------------------

struct Identity {
    id: String,
    /// `None` for an app that was not there before.
    first_seen: Option<Moment>,
    keys: Vec<String>,
}

fn assign_ids(groups: &[Group], previous: &Catalog) -> Vec<Identity> {
    let mut owners: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, entry) in previous.entries.iter().enumerate() {
        for key in &entry.keys {
            owners.entry(key).or_default().push(i);
        }
    }
    let keys: Vec<Vec<String>> = groups.iter().map(all_keys).collect();
    let mut matches: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    for (group, keys) in keys.iter().enumerate() {
        for key in keys {
            for &old in owners.get(key.as_str()).into_iter().flatten() {
                *matches.entry((group, old)).or_default() += 10 * keys::strength(key) + 1;
            }
        }
    }
    let mut matches: Vec<_> = matches.into_iter().collect();
    matches.sort_by(|&((g, a), x), &((h, b), y)| {
        let (a, b) = (&previous.entries[a], &previous.entries[b]);
        y.cmp(&x)
            .then_with(|| a.first_seen.cmp(&b.first_seen))
            .then_with(|| chars::compare(&a.id, &b.id))
            .then_with(|| chars::compare(&keys[g][0], &keys[h][0]))
    });

    let mut known: Vec<Option<&AppEntry>> = vec![None; groups.len()];
    let mut taken = HashSet::new();
    let mut used: HashSet<String> = HashSet::new();
    for ((group, old), _) in matches {
        if known[group].is_none() && taken.insert(old) {
            let entry = &previous.entries[old];
            known[group] = used.insert(entry.id.clone()).then_some(entry);
        }
    }

    // New ids come from the best key. Handing them out in the order of the keys makes even the rare clash end the same every time.
    let mut order: Vec<usize> = (0..groups.len()).filter(|&g| known[g].is_none()).collect();
    order.sort_by_cached_key(|&g| keys[g].join("\n").encode_utf16().collect::<Vec<u16>>());
    let mut fresh: HashMap<usize, String> = HashMap::new();
    for group in order {
        let numbered = (2..).map(|n: u32| short_id(&format!("{}#{n}", keys[group][0])));
        let mut ids = keys[group].iter().map(|key| short_id(key)).chain(numbered);
        fresh.insert(
            group,
            ids.find(|id| used.insert(id.clone())).unwrap_or_default(),
        );
    }

    let identity = |(group, keys): (usize, Vec<String>)| Identity {
        id: known[group]
            .map(|e| e.id.clone())
            .or_else(|| fresh.remove(&group))
            .unwrap_or_default(),
        first_seen: known[group].map(|e| e.first_seen),
        keys,
    };
    keys.into_iter().enumerate().map(identity).collect()
}

/// The best one first.
fn all_keys(group: &Group) -> Vec<String> {
    let mut keys: Vec<&String> = group.items.iter().flat_map(|i| &i.keys).collect();
    keys.sort_by(|a, b| chars::compare(a, b));
    keys.dedup();
    keys.sort_by_cached_key(|key| std::cmp::Reverse(keys::strength(key)));
    keys.into_iter().cloned().collect()
}

// ---- Names -----------------------------------------------------------------------------------------

fn choose_names(groups: &[Group]) -> Vec<String> {
    let full: Vec<String> = groups.iter().map(full_name).collect();
    let mut clean: Vec<String> = groups
        .iter()
        .zip(&full)
        .map(|(group, name)| shown_name(group, name))
        .collect();

    // "Cheat Engine (32-bit)" and "Cheat Engine (64-bit)" may only be shortened if that leaves them different.
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, name) in clean
        .iter()
        .enumerate()
        .filter(|&(i, _)| !groups[i].is_helper())
    {
        by_name.entry(chars::upper(name)).or_default().push(i);
    }
    for same in by_name.values() {
        if same
            .iter()
            .any(|&i| !chars::same_ignoring_case(&full[i], &full[same[0]]))
        {
            for &i in same {
                clean[i].clone_from(&full[i]);
            }
        }
    }
    clean
}

fn shown_name(group: &Group, full: &str) -> String {
    // Games keep every number, and a manual name is the user's own.
    let is_manual = group.name_item.candidate.source == Source::Manual;
    if is_manual || group.kind() != EntryKind::App {
        full.to_owned()
    } else {
        names::clean(full)
    }
}

fn full_name(group: &Group) -> String {
    let item = group.name_item;
    if item.candidate.source == Source::Manual {
        return item.candidate.name.trim().to_owned();
    }
    let mut name = names::strip_decorations(&item.candidate.name);
    // Without a shortcut the uninstall entry knows the product's name better than the file does.
    if item.name_rank >= 5 {
        let registry = group
            .registry
            .filter(|_| !group.launch().is_from_extra_folder);
        name = names::clean_all_versions(registry.map_or(&name, |r| &r.candidate.name));
    }

    // A file called "steam - Shortcut" should still read "Steam" if anything else knows the proper spelling.
    if name.contains(chars::is_letter) && !name.contains(chars::is_upper) {
        let folded = names::fold(&name);
        let better = group
            .items
            .iter()
            .chain(&group.registry)
            .map(|i| names::clean_all_versions(&i.candidate.name))
            .find(|n| n.contains(chars::is_upper) && names::fold(n) == folded);
        name = better.unwrap_or(name);
    }
    name
}

// ---- Building --------------------------------------------------------------------------------------

/// `None` cannot happen: nothing without a way to start it gets into a group.
fn build(group: &Group, identity: Identity, name: String, now: Moment) -> Option<AppEntry> {
    let candidates = || group.items.iter().map(|i| &i.candidate);
    let launch = &group.launch().candidate;
    let registry = group.registry.map(|r| &r.candidate);
    let (package, library) = (group.package(), group.library());
    // A shortcut to a Store app may name a browser as its file, one to a game steam.exe; that is not where the app lives.
    let with_file = || {
        group
            .items
            .iter()
            .find(|i| i.file.is_some())
            .map(|i| &i.candidate)
    };
    let target = package.or(library).or_else(with_file);
    let kind = library.unwrap_or(&group.name_item.candidate);
    let icon = Some(launch)
        .filter(|c| c.icon_path.is_some())
        .or(target.filter(|c| c.icon_path.is_some()))
        .or_else(|| group.find(|c| c.icon_path.is_some() && keys::file_path(c).is_none()));

    let mut origin_paths: Vec<String> = Vec::new();
    for origin in candidates().filter_map(|c| c.origin_path.as_ref()) {
        if !origin_paths
            .iter()
            .any(|known| chars::same_ignoring_case(known, origin))
        {
            origin_paths.push(origin.clone());
        }
    }
    let says_more = |text: &&String| !chars::same_ignoring_case(text, &name);
    Some(AppEntry {
        kind: kind.kind,
        kind_reason: kind.kind_reason.clone(),
        target_path: target.and_then(keys::file_path).map(str::to_owned),
        arguments: target.and_then(|c| c.arguments.clone()),
        working_directory: target.and_then(|c| c.working_directory.clone()),
        aumid: package
            .and_then(|c| c.aumid.clone())
            .or_else(|| candidates().find_map(|c| c.aumid.clone())),
        package_family_name: package.and_then(|c| c.package_family_name.clone()),
        publisher: group.publisher(),
        version: package
            .and_then(|c| c.version.clone())
            .or_else(|| registry?.version.clone())
            .or_else(|| candidates().find_map(|c| c.version.clone())),
        description: candidates()
            .find_map(|c| c.description.as_ref().filter(says_more))
            .cloned(),
        install_location: candidates()
            .find_map(|c| c.install_location.clone())
            .or_else(|| registry?.install_location.clone()),
        icon_path: icon.and_then(|c| c.icon_path.clone()),
        icon_index: icon.map_or(0, |c| c.icon_index),
        keys: identity.keys,
        origin_paths,
        sources: candidates()
            .chain(registry)
            .map(|c| c.source)
            .collect::<Sources>(),
        first_seen: identity.first_seen.unwrap_or(now),
        installed_at: package
            .and_then(|c| c.installed_at)
            .or_else(|| registry?.installed_at)
            .or_else(|| candidates().find_map(|c| c.installed_at)),
        ..AppEntry::new(identity.id, name.clone(), launch.launch.clone()?)
    })
}
