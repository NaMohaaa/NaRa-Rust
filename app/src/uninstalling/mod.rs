//! Uninstalls apps, step by step. Each step is shown as a dialog, and closing any of them stops there. All of it happens here, so it
//! goes on when the window is closed; the page only draws the step and sends back what was chosen.

mod many;
mod one;
mod words;

use crate::host::Host;
use nara_core::language::Language;
use nara_core::model::AppEntry;
use nara_core::{lock, log};
use nara_windows::system::is_gone_for_good;
use serde::{Deserialize, Serialize};
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Quick work shows nothing.
const SHOWN_AFTER: Duration = Duration::from_millis(300);

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// The same one means the same dialog, with something new in it.
    id: u64,
    title: String,
    parts: Vec<Part>,
    /// The button that goes on. `None`: there is nothing but to close it.
    confirm: Option<String>,
    /// `None`: it cannot be closed.
    cancel: Option<String>,
    /// Enter goes on. Otherwise it closes, or does nothing while something runs.
    is_confirm_first: bool,
    /// The dialog stays after an answer and takes the next one. Otherwise the first counts, and what comes after it is too late.
    stays: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Part {
    Text {
        text: String,
    },
    Note {
        text: String,
    },
    /// With the icon that burns meanwhile, if the app itself goes.
    Waiting {
        text: String,
        burning: Option<String>,
    },
    Progress {
        text: String,
        done: usize,
        all: usize,
    },
    Apps {
        rows: Vec<AppRow>,
        now: Option<usize>,
    },
    Picks {
        groups: Vec<Group>,
    },
    Lines {
        lines: Vec<Line>,
    },
    /// The icons burn down next to the text, and when only ash is left, the space they gave back is written there.
    Ash {
        apps: Vec<String>,
        text: Option<String>,
        space: Option<String>,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct AppRow {
    id: String,
    name: String,
    state: String,
}

/// What is left of one app.
#[derive(Clone, Debug, Serialize)]
pub struct Group {
    /// Only when there are several.
    name: Option<String>,
    items: Vec<Pick>,
    notes: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pick {
    label: String,
    place: String,
    size: Option<String>,
    is_ticked: bool,
    /// The program itself. What is of use only as long as it is there goes or stays with it.
    is_home: bool,
    follows: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "text", rename_all = "camelCase")]
pub enum Line {
    Heading(String),
    Note(String),
    Path(String),
}

#[derive(Clone, Debug, Deserialize)]
pub struct Answer {
    step: u64,
    /// The button that goes on was pressed, not the other one.
    confirm: bool,
    /// Places in the list of picks, counted through all groups.
    #[serde(default)]
    ticks: Vec<usize>,
}

/// One uninstallation at a time, whether it is of one app or of several.
#[derive(Default)]
pub struct Sessions {
    state: Mutex<State>,
    answered: Condvar,
}

#[derive(Default)]
struct State {
    is_open: bool,
    /// From the user's yes until there is nothing left but to read.
    is_working: bool,
    last: u64,
    /// The last step that was answered.
    answered: u64,
    step: Option<Step>,
    answer: Option<Answer>,
}

impl Sessions {
    /// Whether quitting now would break something off. That includes the list of what is left: the app itself is gone by then, so
    /// nobody could ask for that list again.
    pub fn is_busy(&self) -> bool {
        lock(&self.state).is_working
    }

    fn set_working(&self, is_working: bool) {
        lock(&self.state).is_working = is_working;
    }

    /// Also while a question is asked, or the report is read.
    pub fn is_open(&self) -> bool {
        lock(&self.state).is_open
    }

    pub fn current(&self) -> Option<Step> {
        lock(&self.state).step.clone()
    }

    /// Only an answer to the step that is shown counts.
    pub fn answer(&self, answer: Answer) {
        let mut state = lock(&self.state);
        let was_answered = state.answered == answer.step;
        if state
            .step
            .as_ref()
            .is_some_and(|step| step.id == answer.step && (step.stays || !was_answered))
        {
            state.answered = answer.step;
            state.answer = Some(answer);
            self.answered.notify_all();
        }
    }

    fn begin(&self) -> bool {
        !std::mem::replace(&mut lock(&self.state).is_open, true)
    }

    fn end(&self) {
        let mut state = lock(&self.state);
        state.is_open = false;
        state.is_working = false;
        state.step = None;
        state.answer = None;
    }

    fn show(&self, mut step: Step) -> Step {
        let mut state = lock(&self.state);
        state.last += 1;
        step.id = state.last;
        state.answer = None;
        state.step = Some(step.clone());
        step
    }

    fn change(&self, id: u64, change: impl FnOnce(&mut Step)) -> Option<Step> {
        let mut state = lock(&self.state);
        let step = state.step.as_mut().filter(|step| step.id == id)?;
        change(step);
        Some(step.clone())
    }

    fn wait(&self, longest: Option<Duration>) -> Option<Answer> {
        let mut state = lock(&self.state);
        let until = longest.map(|longest| Instant::now() + longest);
        loop {
            if let Some(answer) = state.answer.take() {
                return Some(answer);
            }
            state = match until {
                None => self
                    .answered
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner),
                Some(until) => {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return None;
                    }
                    self.answered
                        .wait_timeout(state, left)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
            };
        }
    }
}

/// A finished path through the steps. Leaving is always possible, so nothing is wrong when it ends early.
struct Session<'a> {
    host: &'a Arc<Host>,
    language: Language,
}

impl Session<'_> {
    fn text(&self, english: &str) -> String {
        self.language.text(english).to_owned()
    }

    fn say(&self, english: &str, name: &str) -> String {
        self.host.say(english, name)
    }

    fn count(&self, count: usize, one: &str, many: &str) -> String {
        self.language
            .count(i64::try_from(count).unwrap_or(i64::MAX), one, many, &[])
    }

    fn show(&self, step: Step) -> u64 {
        let step = self.host.burning.show(step);
        self.host.tell("uninstall", &step);
        step.id
    }

    fn change(&self, id: u64, change: impl FnOnce(&mut Step)) {
        if let Some(step) = self.host.burning.change(id, change) {
            self.host.tell("uninstall", &step);
        }
    }

    /// Shows a step and waits for whatever the user decides.
    fn ask(&self, step: Step) -> Answer {
        let id = self.show(step);
        self.wait_for(id)
    }

    fn wait_for(&self, id: u64) -> Answer {
        let none = Answer {
            step: id,
            confirm: false,
            ticks: Vec::new(),
        };
        self.host.burning.wait(None).unwrap_or(none)
    }

    /// A question with two buttons. The safe one is the first.
    fn question(&self, title: String, parts: Vec<Part>, confirm: String) -> bool {
        let step = Step {
            title,
            parts,
            confirm: Some(confirm),
            cancel: Some(self.text("Cancel")),
            ..Step::default()
        };
        self.ask(step).confirm
    }

    /// The last thing there is to say.
    fn tell(&self, title: String, parts: Vec<Part>) {
        self.host.burning.set_working(false);
        self.ask(Step {
            title,
            parts,
            cancel: Some(self.text("Close")),
            ..Step::default()
        });
    }

    /// Shows that something is going on while the work runs. It cannot be closed: the window must not be usable while files are on
    /// their way out.
    fn busy<T: Send>(
        &self,
        text: &str,
        burning: Option<&str>,
        work: impl FnOnce() -> T + Send,
    ) -> T {
        thread::scope(|scope| {
            let worker = scope.spawn(work);
            let begun = Instant::now();
            while !worker.is_finished() && begun.elapsed() < SHOWN_AFTER {
                thread::sleep(Duration::from_millis(10));
            }
            if !worker.is_finished() {
                self.show(Step {
                    title: self.text("One moment"),
                    parts: vec![Part::Waiting {
                        text: text.to_owned(),
                        burning: burning.map(str::to_owned),
                    }],
                    ..Step::default()
                });
            }
            worker
                .join()
                .unwrap_or_else(|problem| panic::resume_unwind(problem))
        })
    }
}

/// Begins, unless one is on its way already. Then the page shows that one.
pub fn start(host: &Arc<Host>, ids: &[String], is_burning: bool) {
    // An installation and an uninstallation at once get into each other's way, and the setup of an update ends NaRa.
    match host.unless_updating(|| host.burning.begin()) {
        Some(true) => {}
        Some(false) => return host.tell("uninstall", host.burning.current()),
        None => return host.tell("open-update", ()),
    }
    let (ids, asked) = (ids.to_vec(), ids.len());
    host.beside(move |host| {
        let session = Session { host, language: host.language };
        let mut entries: Vec<(AppEntry, String)> = Vec::new();
        for id in ids {
            entries.extend(host.with_app(&id, |app| (app.entry.clone(), app.name().to_owned())));
        }
        log::info(format_args!("Asked to uninstall {} of {asked} apps", entries.len()));
        let mut has_changed = false;
        let work = AssertUnwindSafe(|| match entries.as_slice() {
            // It went while its menu was open. Whoever presses a button hears what became of it.
            [] => host.fail(session.text("What you chose is no longer on this PC.")),
            [(entry, name)] if is_burning => one::run(&session, entry, name, &mut has_changed),
            _ => many::run(&session, &entries, is_burning, &mut has_changed),
        });
        if panic::catch_unwind(work).is_err() {
            log::error("Uninstalling ended in the middle");
            host.fail(match entries.as_slice() {
                [(_, name)] if is_burning => host.say(
                    "Something went wrong while uninstalling {0}. Files that NaRa removed are in the Recycle Bin.",
                    name,
                ),
                _ => session.text(
                    "Something went wrong while uninstalling. Files that NaRa removed are in the Recycle Bin.",
                ),
            });
        }
        host.burning.end();
        host.tell("uninstall", ());
        host.tell_update();
        if has_changed {
            refresh(host, &entries);
        }
    });
}

fn refresh(host: &Arc<Host>, entries: &[(AppEntry, String)]) {
    // Added by hand and gone now: nothing else would take it out of the list.
    for (entry, _) in entries {
        let is_gone = entry.target_path.as_deref().is_some_and(is_gone_for_good);
        if is_gone {
            crate::actions::forget_manual(host, entry);
        }
    }
    crate::scanning::rescan(host, false);
}

/// What lies on a drive that is not connected is not gone.
fn may_exist(path: &str) -> bool {
    Path::new(path).exists() || !is_gone_for_good(path)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn answer(step: u64) -> Answer {
        Answer {
            step,
            confirm: true,
            ticks: vec![2],
        }
    }

    #[test]
    fn only_one_at_a_time() {
        let sessions = Sessions::default();
        assert!(sessions.begin() && !sessions.begin());
        sessions.end();
        assert!(sessions.begin());
    }

    #[test]
    fn an_answer_counts_for_its_own_step_only() {
        let sessions = Sessions::default();
        let first = sessions.show(Step::default()).id;
        sessions.answer(answer(first));
        let second = sessions.show(Step::default()).id;
        assert!(
            sessions.wait(Some(Duration::from_millis(1))).is_none(),
            "it was for the one before"
        );
        sessions.answer(answer(first));
        assert!(sessions.wait(Some(Duration::from_millis(1))).is_none());
        sessions.answer(answer(second));
        assert_eq!(sessions.wait(None).unwrap().ticks, [2]);
        sessions.answer(answer(second));
        assert!(
            sessions.wait(Some(Duration::from_millis(1))).is_none(),
            "it has been answered"
        );
        assert!(
            sessions.change(first, |_| ()).is_none(),
            "that dialog is gone"
        );
        assert!(
            sessions
                .change(second, |step| step.title = "New".into())
                .is_some()
        );
        assert_eq!(sessions.current().unwrap().title, "New");
    }

    #[test]
    fn it_is_busy_from_the_yes_until_the_report() {
        let sessions = Sessions::default();
        assert!(sessions.begin());
        sessions.show(Step::default());
        assert!(!sessions.is_busy(), "a question can wait for the next time");
        sessions.set_working(true);
        sessions.show(Step::default());
        assert!(sessions.is_busy(), "whatever is shown meanwhile");
        sessions.end();
        assert!(!sessions.is_busy() && !sessions.is_open());
    }
}
