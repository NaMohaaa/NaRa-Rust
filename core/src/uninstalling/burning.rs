//! When the icon of an app may go up in flames: only if the app itself goes, not one of its shortcuts.

use super::{Leftover, LeftoverKind, Plan};
use crate::discovery::{is_under, same_path};

/// Before the chosen things are removed: whether the program will be gone if that works. `listed` is how many could be chosen.
pub fn will_go(
    plan: &Plan,
    chosen: &[Leftover],
    listed: usize,
    exists: impl Fn(&str) -> bool,
) -> bool {
    let Some(home) = home(plan) else {
        return plan.is_web_app && chosen.len() == listed;
    };
    let takes_it = |item: &Leftover| {
        matches!(
            item.kind,
            LeftoverKind::InstallFolder | LeftoverKind::ProgramFile
        ) && (same_path(home, &item.path) || is_under(home, &item.path))
    };
    !exists(home) || chosen.iter().any(takes_it)
}

/// Afterwards: whether it is gone.
pub fn is_gone(plan: &Plan, removed: usize, listed: usize, exists: impl Fn(&str) -> bool) -> bool {
    let is_gone = || home(plan).map_or(plan.is_web_app && removed == listed, |h| !exists(h));
    removed > 0 && is_gone()
}

/// What tells whether the app is there. `None` for what another program starts, and for games known only by name: their files may
/// well stay.
fn home(plan: &Plan) -> Option<&str> {
    let place = plan.program.as_deref().or(plan.folder.as_deref());
    place.filter(|_| !plan.is_hosted)
}
