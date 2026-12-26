//! Puts files and folders into the Recycle Bin through Explorer's own engine. It never deletes anything for good.

use crate::system::{FileOperation, Watcher, can_move_away, is_gone_for_good, is_there};
use nara_core::chars::{same_ignoring_case, upper};
use nara_core::log;
use nara_core::uninstalling::WhyStayed;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
    FOFX_RECYCLEONDELETE,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fate {
    /// With its place in the Recycle Bin, if Windows said so.
    Gone(Option<String>),
    Stays(WhyStayed),
}

/// Says why a path may not go, or `None`.
pub type Check = Rc<dyn Fn(&str) -> Option<WhyStayed>>;

#[derive(Debug, Default)]
pub struct Fates(HashMap<String, Fate>);

impl Fates {
    fn set(&mut self, path: &str, fate: Fate) {
        self.0.insert(upper(path), fate);
    }

    fn is_settled(&self, path: &str) -> bool {
        self.0.contains_key(&upper(path))
    }

    /// What was not there in the beginning has no fate of its own. The disk decides about it.
    pub fn take(&mut self, path: &str) -> Fate {
        let known = self.0.remove(&upper(path));
        known.unwrap_or_else(|| {
            if is_gone_for_good(path) {
                Fate::Gone(None)
            } else if is_there(path) {
                Fate::Stays(WhyStayed::NotAllowed)
            } else {
                Fate::Stays(WhyStayed::Changed)
            }
        })
    }
}

/// First what the user may delete alone, then the rest with one question for administrator rights. `check` is asked for each path
/// before it is handed to Windows, and again when Windows is about to remove it. `is_attended` tells whether somebody is there to
/// answer questions. Needs an [`Apartment`](crate::system::Apartment).
pub fn recycle(paths: &[String], check: &Check, owner: Option<isize>, is_attended: bool) -> Fates {
    let mut fates = Fates::default();
    let there = paths.iter().filter(|path| is_there(path));
    let (free, guarded): (Vec<_>, Vec<_>) = there.partition(|path| can_move_away(path));
    for (mut left, needs_admin) in [(free, false), (guarded, true)] {
        // One without a Recycle Bin ends the whole operation, so the others are started again without it.
        while !left.is_empty() {
            let before = left.len();
            run(&left, check, needs_admin, owner, is_attended, &mut fates);
            left.retain(|path| !fates.is_settled(path));
            if left.len() == before {
                for path in left.drain(..) {
                    fates.set(path, Fate::Stays(reason(path)));
                }
            }
        }
    }
    fates
}

fn run(
    paths: &[&String],
    check: &Check,
    needs_admin: bool,
    owner: Option<isize>,
    is_attended: bool,
    fates: &mut Fates,
) {
    // Windows asks before it destroys what is too big for the bin, although all other questions are off.
    let mut how = FOF_NOCONFIRMATION
        | FOF_ALLOWUNDO
        | FOF_NOERRORUI
        | FOF_WANTNUKEWARNING
        | FOFX_RECYCLEONDELETE;
    if !is_attended {
        how |= FOF_SILENT;
    }
    let guard = Rc::new(Guard {
        check: Rc::clone(check),
        places: RefCell::default(),
        stopped: RefCell::default(),
    });
    let operation = match FileOperation::new(how, needs_admin, owner, guard.clone()) {
        Ok(operation) => operation,
        Err(error) => {
            log::warn(format_args!("Windows does not remove files: {error}"));
            return;
        }
    };
    let mut queued = Vec::new();
    for path in paths {
        if let Some(why) = check(path) {
            fates.set(path, Fate::Stays(why));
        } else if let Err(error) = operation.remove(path) {
            log::warn(format_args!("Could not prepare removing {path}: {error}"));
            fates.set(path, Fate::Stays(WhyStayed::CannotBeOpened));
        } else {
            queued.push(path);
        }
    }
    if queued.is_empty() {
        return;
    }
    let was_stopped = operation.perform();
    let stopped = guard.stopped.borrow();
    // The disk has the last word.
    for path in queued {
        let fate = if is_gone_for_good(path) {
            Fate::Gone(guard.places.borrow_mut().remove(&upper(path)).flatten())
        } else if !is_there(path) {
            // Its drive went away meanwhile, with everything on it.
            Fate::Stays(WhyStayed::Changed)
        } else {
            Fate::Stays(match &*stopped {
                Some((at, why)) if same_ignoring_case(at, path) => *why,
                // It only had bad company, and gets another try.
                Some(_) => continue,
                None if was_stopped && needs_admin => WhyStayed::NoAdminRights,
                None if was_stopped => WhyStayed::Cancelled,
                None => reason(path),
            })
        };
        fates.set(path, fate);
    }
}

fn reason(path: &str) -> WhyStayed {
    if can_move_away(path) {
        WhyStayed::InUse
    } else {
        WhyStayed::NotAllowed
    }
}

/// Stands beside Windows while it works.
struct Guard {
    check: Check,
    places: RefCell<HashMap<String, Option<String>>>,
    /// The item that ended the operation: Windows was about to delete it for good, or it is no longer what was agreed to, for example
    /// because a link took its place while Windows asked for administrator rights.
    stopped: RefCell<Option<(String, WhyStayed)>>,
}

impl Watcher for Guard {
    fn may_remove(&self, path: &str, goes_to_bin: bool) -> bool {
        let no_bin = (!goes_to_bin).then_some(WhyStayed::NoBin);
        let Some(why) = (self.check)(path).or(no_bin) else {
            return true;
        };
        log::warn(format_args!("Stopped before removing {path}: {why:?}"));
        self.stopped.replace(Some((path.to_owned(), why)));
        false
    }

    fn removed(&self, path: &str, place: Option<String>) {
        self.places.borrow_mut().insert(upper(path), place);
    }
}
