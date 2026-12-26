//! Keeps what the user chose at the right apps when what is found on the PC changes underneath it.

use super::rules::{is_pristine, referenced_ids, unique, unique_by};
use crate::chars;
use crate::log;
use crate::model::{AppEntry, AppUserData, LibraryData};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

pub fn reconcile(data: &mut LibraryData, entries: &[AppEntry]) {
    let moves = find_moves(data, entries);
    if !moves.is_empty() {
        apply_moves(data, &moves);
    }
    refresh(data, entries);
}

/// From the old id to the new one, for what belongs to an app that has another id now.
pub fn find_moves(data: &LibraryData, entries: &[AppEntry]) -> HashMap<String, String> {
    let mut moves = HashMap::new();
    let present: HashSet<_> = entries.iter().map(|e| e.id.as_str()).collect();

    // Two leftovers can have the same key. The one with choices of the user goes first, then the one that was used last.
    let mut leftovers: Vec<_> = data
        .apps
        .iter()
        .filter(|(id, _)| !present.contains(id.as_str()))
        .collect();
    leftovers.sort_by_key(|(_, user)| {
        (
            is_pristine(user),
            Reverse(user.last_launched.unwrap_or_default()),
        )
    });
    let mut by_key = HashMap::new();
    for (id, user) in leftovers {
        for key in &user.keys {
            by_key.entry(chars::upper(key)).or_insert(id);
        }
    }
    if by_key.is_empty() {
        return moves;
    }

    for entry in entries {
        if data
            .apps
            .get(&entry.id)
            .is_some_and(|user| !is_pristine(user))
        {
            continue;
        }
        let mut old_ids = entry
            .keys
            .iter()
            .filter_map(|key| by_key.get(&chars::upper(key)));
        if let Some(old) = old_ids.find(|old| !moves.contains_key(**old)) {
            moves.insert(String::clone(old), entry.id.clone());
        }
    }
    moves
}

fn apply_moves(data: &mut LibraryData, moves: &HashMap<String, String>) {
    let old_ids: Vec<_> = data
        .apps
        .keys()
        .filter(|id| moves.contains_key(*id))
        .cloned()
        .collect();
    for old in old_ids {
        if let (Some((place, _, user)), Some(new)) =
            (data.apps.shift_remove_full(&old), moves.get(&old))
        {
            log::info(format_args!("User data of {old} now belongs to {new}"));
            // In its place, because the first of several equal ones is preferred the next time.
            match data.apps.get_mut(new) {
                Some(known) => *known = user,
                None => drop(data.apps.shift_insert(place, new.clone(), user)),
            }
        }
    }
    let rename = |ids: &mut Vec<String>| {
        if ids.iter().any(|id| moves.contains_key(id)) {
            let renamed = ids.iter().map(|id| moves.get(id).unwrap_or(id));
            *ids = unique_by(renamed, |id| *id).cloned().collect();
        }
    };
    rename(&mut data.favorite_order);
    rename(&mut data.custom_order);
    data.collections
        .iter_mut()
        .for_each(|c| rename(&mut c.app_ids));
}

/// Notes down the names and keys of installed apps that the user touched. What belongs to absent ones stays as it is.
fn refresh(data: &mut LibraryData, entries: &[AppEntry]) {
    let referenced: HashSet<String> = referenced_ids(data).into_iter().map(String::from).collect();
    // Before anything is added: what is only noted down now is wanted.
    data.apps
        .retain(|id, user| referenced.contains(id) || !is_pristine(user));
    for entry in entries {
        if data.apps.contains_key(&entry.id) || referenced.contains(&entry.id) {
            let user: &mut AppUserData = data.apps.entry(entry.id.clone()).or_default();
            user.keys = unique(&entry.keys);
            user.last_known_name = Some(entry.name.clone());
        }
    }
}
