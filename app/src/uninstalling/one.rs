//! One app, thoroughly: its own uninstaller first, then what it left behind. Once the app itself goes, its icon burns: while things
//! are removed, and down to ash in the report. It never holds up the work, and what could not be removed is said first.

use super::words::{heading, is_program_there, place};
use super::{Line, Part, Session, Step, may_exist};
use crate::host::open_folder;
use nara_core::Cancellation;
use nara_core::diary::DiaryKind;
use nara_core::language::Value;
use nara_core::launching::LaunchError;
use nara_core::model::AppEntry;
use nara_core::uninstalling::{Plan, Removal, UninstallError, is_gone, seen_elsewhere, will_go};
use nara_windows::uninstalling::SpaceMeter;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const LOOK_EVERY: Duration = Duration::from_secs(1);
/// The record goes before the last files do.
pub const LAST_FILES: Duration = Duration::from_millis(2500);

pub fn run(session: &Session, entry: &AppEntry, name: &str, has_changed: &mut bool) {
    let (host, uninstaller) = (session.host, &session.host.uninstaller);
    // Even finding the places to stay away from reads several disks, one of which may be asleep.
    let catalog = host.catalog.current();
    let mut plans = session.busy(&session.say("Looking at {0}…", name), None, || {
        uninstaller.plans(&[(entry, name)], &catalog.entries)
    });
    let Some(plan) = plans.pop() else { return };
    if let Some(refusal) = plan.refusal {
        let title = session.say("{0} can't be uninstalled here", &plan.name);
        let text = refusal.text(session.language).to_owned();
        return session.tell(title, vec![Part::Text { text }]);
    }
    // While the user reads the question. Afterwards its uninstaller takes things away, so what is not measured by then stays unknown.
    let space = Measuring::start(session, &plan);
    if !confirm(session, &plan) {
        return space.stop();
    }
    host.burning.set_working(true);
    let space = space.finish(Duration::from_secs(1));
    *has_changed = true;
    let work = Work {
        session,
        plan: &plan,
        space,
    };
    if plan.package_family.is_some() {
        work.remove_store_app();
    } else if work.run_uninstaller() {
        if plan.command.is_some() && !uninstaller.is_still_installed(&plan) {
            work.note_gone();
        }
        work.remove_leftovers();
    }
}

/// How much an app takes up, looked up beside everything else.
pub struct Measuring {
    is_too_late: Arc<Cancellation>,
    found: std::sync::mpsc::Receiver<Option<SpaceMeter>>,
}

impl Measuring {
    pub fn start(session: &Session, plan: &Plan) -> Self {
        let (tell, found) = std::sync::mpsc::channel();
        let is_too_late = Arc::new(Cancellation::default());
        let (stop, plan) = (Arc::clone(&is_too_late), plan.clone());
        session.host.beside(move |host| {
            let _ = tell.send(SpaceMeter::start(&host.uninstaller, &plan, &stop));
        });
        Self { is_too_late, found }
    }

    pub fn stop(self) {
        self.is_too_late.cancel();
    }

    pub fn finish(self, patience: Duration) -> Option<SpaceMeter> {
        let found = self.found.recv_timeout(patience).ok().flatten();
        self.is_too_late.cancel();
        found
    }
}

fn confirm(session: &Session, plan: &Plan) -> bool {
    let name = &plan.name;
    let has_no_uninstaller = plan.package_family.is_none() && plan.command.is_none();
    let mut texts = Vec::new();
    let mut button = "Uninstall";
    if plan.package_family.is_some() {
        texts.push(session.say(
            "Windows removes {0} from your account, together with its settings and data. This can't be undone, but you can install the app again.",
            name,
        ));
    } else if plan.command.is_some() {
        texts.push(session.say(
            "NaRa starts {0}'s own uninstaller first. After that it shows what was left behind, and removes only what you tick.",
            name,
        ));
    } else if plan.is_hosted {
        button = "Look for its shortcuts";
        texts.push(session.say(
            "{0} is started by another program and has no uninstaller of its own. NaRa can remove its shortcuts and leaves the other program alone.",
            name,
        ));
    } else {
        button = "Look for its files";
        texts.push(session.say(
            "{0} has no working uninstaller. NaRa can look for its files and remove what you tick.",
            name,
        ));
        texts.extend(seen_elsewhere(plan).map(|why| why.text(session.language)));
    }
    texts.extend(session.other_name(plan));
    if !plan.together.is_empty() {
        let text = if has_no_uninstaller {
            "These belong to the same program: {0}."
        } else {
            "These belong to it and go too: {0}."
        };
        texts.push(session.say(text, &session.listed(&plan.together)));
    }
    let parts = texts.into_iter().map(|text| Part::Text { text }).collect();
    session.question(
        session.say("Uninstall {0}?", name),
        parts,
        session.text(button),
    )
}

struct Work<'a> {
    session: &'a Session<'a>,
    plan: &'a Plan,
    space: Option<SpaceMeter>,
}

impl Work<'_> {
    /// For the PC diary, as soon as the app is gone. The report may stay open for long.
    fn note_gone(&self) {
        self.session
            .host
            .diary
            .note_own_work(&self.plan.entry.name, DiaryKind::Removed);
    }

    fn id(&self) -> &str {
        &self.plan.entry.id
    }

    fn remove_store_app(&self) {
        let (session, plan) = (self.session, self.plan);
        let uninstaller = &session.host.uninstaller;
        let text = session.say("Uninstalling {0}…", &plan.name);
        let result = session.busy(&text, Some(self.id()), || {
            uninstaller.remove_store_app(plan)
        });
        if let Err(error) = result {
            let title = session.say("{0} was not uninstalled", &plan.name);
            let text = error.text(session.language).unwrap_or_default();
            return session.tell(title, vec![Part::Text { text }]);
        }
        self.note_gone();
        let text = session.text("Windows removed it together with its settings and data.");
        let step = Step {
            title: session.say("{0} is uninstalled", &plan.name),
            parts: vec![self.ash(text)],
            cancel: Some(session.text("Close")),
            ..Step::default()
        };
        self.show_ash(step, &Removal::default());
    }

    // ---- The app's own uninstaller ---------------------------------------------------------------

    /// Whether to go on and look for leftovers.
    fn run_uninstaller(&self) -> bool {
        let (session, plan) = (self.session, self.plan);
        let uninstaller = &session.host.uninstaller;
        if plan.command.is_none() {
            return true;
        }
        // Of some games nothing is known that could disappear. Then only the user can tell when it is done.
        let can_be_seen = uninstaller.is_still_installed(plan);
        match uninstaller.start_uninstaller(plan, false) {
            Ok(()) => {
                if !self.wait(can_be_seen) {
                    return false;
                }
            }
            Err(UninstallError::NotStarted(LaunchError::Cancelled)) => {}
            Err(error) => {
                let more = "NaRa can still look for the files of {0} and remove what you tick.";
                let why = error.text(session.language).unwrap_or_default();
                let text = format!("{why} {}", session.say(more, &plan.name));
                let title = session.text("The uninstaller didn't start");
                let button = session.text("Look for its files");
                return session.question(title, vec![Part::Text { text }], button);
            }
        }
        if !can_be_seen || !uninstaller.is_still_installed(plan) {
            return true;
        }
        let text = "Its uninstaller was cancelled or didn't finish. You can stop here, or remove the app by force: NaRa then shows its files, and removes what you tick.";
        session.question(
            session.say("{0} is still installed", &plan.name),
            vec![session.paragraph(text)],
            session.text("Remove by force"),
        )
    }

    fn wait(&self, can_be_seen: bool) -> bool {
        let (session, plan) = (self.session, self.plan);
        let text = session.text(if can_be_seen {
            "Follow the steps in its window. NaRa notices when it is done."
        } else {
            "Follow the steps in its window, and come back when it is done."
        });
        session.show(Step {
            title: session.say("Waiting for {0}'s uninstaller", &plan.name),
            parts: vec![Part::Waiting {
                text,
                burning: None,
            }],
            confirm: Some(session.text("Look for leftovers")),
            cancel: Some(session.text("Cancel")),
            ..Step::default()
        });
        let answers = &session.host.burning;
        loop {
            if let Some(answer) = answers.wait(can_be_seen.then_some(LOOK_EVERY)) {
                return answer.confirm;
            }
            if !session.host.uninstaller.is_still_installed(plan) {
                return answers
                    .wait(Some(LAST_FILES))
                    .is_none_or(|answer| answer.confirm);
            }
        }
    }

    // ---- What it left behind ---------------------------------------------------------------------

    fn remove_leftovers(&self) {
        let (session, plan) = (self.session, self.plan);
        let uninstaller = &session.host.uninstaller;
        let text = session.say("Looking for what {0} left behind…", &plan.name);
        let left = session.busy(&text, None, || uninstaller.leftovers(plan));
        if left.items.is_empty() {
            let is_clean = plan.command.is_some()
                && !uninstaller.is_still_installed(plan)
                && !is_program_there(plan);
            let (title, first) = if is_clean {
                let text = "{0} is uninstalled, and NaRa found nothing it left behind.";
                ("Nothing is left", self.ash(session.say(text, &plan.name)))
            } else {
                let text = "NaRa found nothing that certainly belongs to {0} alone, so it removed nothing.";
                (
                    "Nothing to remove",
                    Part::Text {
                        text: session.say(text, &plan.name),
                    },
                )
            };
            let notes = left.notes.iter().map(|note| Part::Note {
                text: note.text(session.language),
            });
            let step = Step {
                title: session.text(title),
                parts: std::iter::once(first).chain(notes).collect(),
                cancel: Some(session.text("Close")),
                ..Step::default()
            };
            return self.show_ash(step, &Removal::default());
        }
        let Some(chosen) = session.pick(&[(plan, &left)]).and_then(|mut all| all.pop()) else {
            return;
        };
        if !session.close_programs(&chosen) {
            return;
        }
        let owner = crate::windows::owner(session.host);
        let burns = will_go(plan, &chosen, left.items.len(), may_exist);
        let text = session.count(chosen.len(), "Removing {0} item…", "Removing {0} items…");
        let removal = session.busy(&text, burns.then(|| self.id()), || {
            uninstaller.remove(plan, &chosen, owner, true)
        });
        let removed = removal
            .items
            .iter()
            .filter(|item| item.why_stayed.is_none())
            .count();
        let is_gone = is_gone(plan, removed, left.items.len(), may_exist);
        if is_gone {
            self.note_gone();
        }
        self.report(&removal, is_gone);
    }

    fn report(&self, removal: &Removal, is_gone: bool) {
        let (session, plan) = (self.session, self.plan);
        let kept: Vec<_> = removal
            .items
            .iter()
            .filter_map(|item| session.stayed(item))
            .collect();
        let gone: Vec<_> = removal
            .items
            .iter()
            .filter(|item| item.why_stayed.is_none())
            .collect();
        let mut lines = Vec::new();
        if !kept.is_empty() {
            lines.push(heading(session.text("Still there")));
        }
        lines.extend(kept.iter().cloned().map(Line::Note));
        if !gone.is_empty() {
            lines.push(heading(session.text("Removed")));
        }
        lines.extend(gone.iter().map(|removed| Line::Path(place(&removed.item))));

        let mut parts = vec![Part::Lines { lines }];
        if is_gone && kept.is_empty() {
            parts.insert(0, self.ash(session.say("{0} is gone.", &plan.name)));
        } else if is_gone {
            // What is still there comes first.
            let text = "{0} itself is gone, but not everything of it.";
            parts.push(self.ash(session.say(text, &plan.name)));
        }
        parts.extend(session.whereabouts(gone.iter().copied()));
        let backup = removal.backup_folder.as_deref();
        parts.extend(backup.map(|folder| session.backup(folder)));
        parts.extend(
            session
                .mentions(&removal.mentions)
                .map(|text| Part::Note { text }),
        );

        let title = if kept.is_empty() {
            let count = i64::try_from(gone.len()).unwrap_or(i64::MAX);
            let name = [Value::Text(&plan.name)];
            let (one, many) = ("{0} item of {1} removed", "{0} items of {1} removed");
            session.language.count(count, one, many, &name)
        } else if gone.is_empty() {
            session.text("Nothing was removed")
        } else {
            let number = |n: usize| Value::Number(i64::try_from(n).unwrap_or(i64::MAX));
            let values = [number(gone.len()), number(removal.items.len())];
            session.language.fill("{0} of {1} things removed", &values)
        };
        self.show_ash(session.report(title, parts, backup), removal);
    }

    fn ash(&self, text: String) -> Part {
        Part::Ash {
            apps: vec![self.id().to_owned()],
            text: Some(text),
            space: None,
        }
    }

    /// The last step. Meanwhile it is worked out how much space there is now.
    fn show_ash(&self, step: Step, removal: &Removal) {
        let session = self.session;
        session.host.burning.set_working(false);
        let has_ash = step
            .parts
            .iter()
            .any(|part| matches!(part, Part::Ash { .. }));
        let id = session.show(step);
        let is_closed = Cancellation::default();
        let answer = thread::scope(|scope| {
            if let Some(space) = self.space.as_ref().filter(|_| has_ash) {
                scope.spawn(|| {
                    let space = space.finish(&removal.items, &is_closed);
                    if let Some(sentence) = space.and_then(|space| space.sentence(session.language))
                    {
                        session.change(id, |step| set_space(step, sentence));
                    }
                });
            }
            let answer = session.wait_for(id);
            is_closed.cancel();
            answer
        });
        if let Some(folder) = removal.backup_folder.as_deref().filter(|_| answer.confirm) {
            open_folder(folder);
        }
    }
}

pub fn set_space(step: &mut Step, sentence: String) {
    for part in &mut step.parts {
        if let Part::Ash { space, .. } = part {
            *space = Some(sentence);
            return;
        }
    }
}

/// Counts down without the clock on the wall, which somebody may set.
pub fn has_passed(since: Instant, time: Duration) -> bool {
    since.elapsed() >= time
}
