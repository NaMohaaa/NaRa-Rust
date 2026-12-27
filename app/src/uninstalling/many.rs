//! Several apps, one after the other, each with its own uninstaller and without questions where the app allows that. "Burn" also shows
//! what all of them left behind, in one list, and removes what is ticked there. It asks once before it begins, and what was cancelled
//! or did not work stays as it is and is named in the end.

use super::one::{LAST_FILES, Measuring, has_passed, set_space};
use super::words::{has_program_gone, heading, is_program_there, place};
use super::{AppRow, Line, Part, Session, Step, may_exist};
use crate::host::open_folder;
use nara_core::Cancellation;
use nara_core::diary::DiaryKind;
use nara_core::language::Value;
use nara_core::launching::LaunchError;
use nara_core::model::AppEntry;
use nara_core::uninstalling::{
    Batch, KeptApp, Leftover, Leftovers, Plan, Reclaimed, Removal, UninstallError, is_gone,
    seen_elsewhere,
};
use nara_windows::system::parent;
use nara_windows::uninstalling::{SpaceMeter, wait_for_windows_installer};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

/// An uninstaller that runs by itself and is still not done after this time waits for something nobody sees.
const PATIENCE: Duration = Duration::from_mins(10);
/// The second half of a double click was meant for the app before.
const DOUBLE_CLICK: Duration = Duration::from_millis(700);
const MOST_FIRES: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Outcome {
    /// Its turn has not come, and will not if the user stopped.
    Untouched,
    Gone,
    /// Windows no longer lists it, but it can still be started.
    ProgramStays,
    /// It has no uninstaller, or nothing on this PC tells whether it worked.
    Unknown,
    StillThere,
    Failed(Option<String>),
}

type Removing = Receiver<Result<(), UninstallError>>;

/// One of the apps, on its way through all steps.
struct Work<'a> {
    plan: &'a Plan,
    /// Whether anything tells that it is installed, and so that it is gone.
    can_be_seen: bool,
    outcome: Outcome,
    /// The removal of an app from the Store may outlast its turn: Windows can't be stopped halfway.
    removing: Option<Removing>,
    space: Option<SpaceMeter>,
    left: Leftovers,
    /// Its program was there when the leftovers were looked for.
    was_there: bool,
    removal: Removal,
}

/// How the turn of an app ends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Turn {
    Over,
    Next,
    Stop,
}

pub fn run(
    session: &Session,
    entries: &[(AppEntry, String)],
    is_burning: bool,
    has_changed: &mut bool,
) {
    let (host, uninstaller) = (session.host, &session.host.uninstaller);
    let which: Vec<_> = entries
        .iter()
        .map(|(entry, name)| (entry, name.as_str()))
        .collect();
    let text = match entries {
        [(_, name)] => session.say("Looking at {0}…", name),
        _ => session.count(entries.len(), "Looking at {0} app…", "Looking at {0} apps…"),
    };
    let catalog = host.catalog.current();
    let plans = session.busy(&text, None, || uninstaller.plans(&which, &catalog.entries));
    let batch = Batch::new(&plans, is_burning);
    if batch.plans.is_empty() {
        let kept = batch.kept.iter().map(|kept| {
            let why = kept.why.text(session.language);
            let values = [Value::Text(&kept.name), Value::Text(&why)];
            Part::Text {
                text: session.language.fill("{0}: {1}", &values),
            }
        });
        return session.tell(
            session.text("Nothing can be uninstalled here"),
            kept.collect(),
        );
    }
    // While the user reads the question: afterwards the apps take their size along.
    let sizes = batch.plans.iter().filter(|_| is_burning);
    let sizes: Vec<_> = sizes.map(|plan| Measuring::start(session, plan)).collect();
    if !confirm(session, &batch.plans, &batch.kept, is_burning) {
        return sizes.into_iter().for_each(Measuring::stop);
    }
    host.burning.set_working(true);
    let until = Instant::now() + Duration::from_millis(1500);
    let left = || until.saturating_duration_since(Instant::now());
    let mut spaces = sizes.into_iter().map(|size| size.finish(left()));
    let mut works: Vec<Work> = Vec::with_capacity(batch.plans.len());
    for &plan in &batch.plans {
        works.push(Work {
            plan,
            can_be_seen: false,
            outcome: Outcome::Untouched,
            removing: None,
            space: spaces.next().flatten(),
            left: Leftovers::default(),
            was_there: false,
            removal: Removal::default(),
        });
    }
    *has_changed = true;
    uninstall_all(session, &mut works, is_burning);
    if is_burning {
        remove_leftovers(session, &mut works);
    }
    look_again(&mut works);
    report(session, &works, is_burning);
}

fn confirm(session: &Session, plans: &[&Plan], kept: &[KeptApp], is_burning: bool) -> bool {
    let first = "NaRa starts their own uninstallers one after the other. Those that can do it alone do; the others open their window. Windows may ask for permission each time.";
    let mut parts = vec![session.paragraph(first)];
    if is_burning {
        parts.push(session.paragraph(
            "After that it shows what they left behind, and removes only what you tick.",
        ));
    }
    let rows = plans.iter().map(|plan| row(plan, about(session, plan)));
    parts.push(Part::Apps {
        rows: rows.collect(),
        now: None,
    });
    if plans.iter().any(|plan| plan.package_family.is_some()) {
        parts.push(
            session.note("Apps from the Microsoft Store lose their settings and data for good."),
        );
    }
    for kept in kept {
        let why = kept.why.text(session.language);
        let values = [Value::Text(&kept.name), Value::Text(&why)];
        parts.push(Part::Note {
            text: session.language.fill("{0} stays: {1}", &values),
        });
    }
    let title = match plans {
        [plan] if !is_burning => session.say("Uninstall {0}?", &plan.name),
        _ if is_burning => session.count(plans.len(), "Burn {0} app?", "Burn {0} apps?"),
        _ => session.count(plans.len(), "Uninstall {0} app?", "Uninstall {0} apps?"),
    };
    session.question(
        title,
        parts,
        session.text(if is_burning { "Burn" } else { "Uninstall" }),
    )
}

fn row(plan: &Plan, state: String) -> AppRow {
    AppRow {
        id: plan.entry.id.clone(),
        name: plan.name.clone(),
        state,
    }
}

/// What the user may not expect from its name.
fn about(session: &Session, plan: &Plan) -> String {
    let mut parts: Vec<String> = session.other_name(plan).into_iter().collect();
    if !plan.together.is_empty() {
        let text = "These belong to it and go too: {0}.";
        parts.push(session.say(text, &session.listed(&plan.together)));
    }
    if plan.package_family.is_none() && plan.command.is_none() {
        parts.push(session.text(if plan.is_hosted {
            "Another program starts it. Only its shortcuts can go."
        } else {
            "No working uninstaller. NaRa looks for its files."
        }));
    }
    parts.extend(seen_elsewhere(plan).map(|why| why.text(session.language)));
    parts.join(" ")
}

fn state(session: &Session, outcome: &Outcome, is_burning: bool) -> String {
    match outcome {
        Outcome::Failed(Some(why)) => why.clone(),
        Outcome::Gone => session.text("Uninstalled"),
        Outcome::ProgramStays => {
            session.text("Windows no longer lists it, but its program is still there")
        }
        Outcome::Unknown if is_burning => session.text("NaRa looks for its files afterwards"),
        Outcome::Unknown => session.text("NaRa can't tell whether it is gone"),
        Outcome::StillThere => {
            session.text("Still installed: its uninstaller was cancelled or didn't finish")
        }
        Outcome::Failed(None) => session.text("Its uninstaller didn't start"),
        Outcome::Untouched => session.text("Not touched"),
    }
}

impl Work<'_> {
    /// As soon as it starts: it may be gone long after its turn, and the diary looks by itself meanwhile. What stays is never noted
    /// there.
    fn note(&self, session: &Session) {
        session
            .host
            .diary
            .note_own_work(&self.plan.entry.name, DiaryKind::Removed);
    }

    fn take_result(&mut self, session: &Session, patience: Duration) -> bool {
        let result = self
            .removing
            .as_ref()
            .map(|removing| removing.recv_timeout(patience));
        let Some(Ok(result)) = result else {
            return false;
        };
        self.removing = None;
        self.outcome = match result {
            Ok(()) => Outcome::Gone,
            Err(error) => Outcome::Failed(error.text(session.language)),
        };
        true
    }
}

// ---- One after the other -------------------------------------------------------------------------

/// The dialog that shows how far it is, and its two buttons: "Next app" ends the turn of the one that is running, "Stop" ends all.
struct Watch<'a> {
    session: &'a Session<'a>,
    step: u64,
    turn: Instant,
    is_stopped: bool,
}

impl Watch<'_> {
    fn set(&self, at: usize, state: String) {
        self.session.change(self.step, |step| {
            for part in &mut step.parts {
                if let Part::Apps { rows, now } = part {
                    *now = Some(at);
                    rows[at].state = state;
                    return;
                }
            }
        });
    }

    /// Waits so long, or until a button is pressed. The answer to one press is taken, and the dialog stays.
    fn wait(&mut self, time: Duration) -> Turn {
        let until = Instant::now() + time;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.session.host.burning.wait(Some(left)) {
                None => return Turn::Over,
                Some(answer) if !answer.confirm => {
                    self.is_stopped = true;
                    return Turn::Stop;
                }
                Some(_) if has_passed(self.turn, DOUBLE_CLICK) => return Turn::Next,
                Some(_) => {}
            }
        }
    }
}

fn uninstall_all(session: &Session, works: &mut [Work], is_burning: bool) {
    let uninstaller = &session.host.uninstaller;
    let waiting = session.text("Waiting");
    let rows = works
        .iter()
        .map(|work| row(work.plan, waiting.clone()))
        .collect();
    let all = works.len();
    let step = session.show(Step {
        title: session.text(if is_burning {
            "Burning your apps"
        } else {
            "Uninstalling your apps"
        }),
        parts: vec![
            Part::Progress {
                text: String::new(),
                done: 0,
                all,
            },
            Part::Apps { rows, now: None },
        ],
        confirm: Some(session.text("Next app")),
        cancel: Some(session.text("Stop")),
        stays: true,
        ..Step::default()
    });
    // Known before anything starts: one of them may take another along.
    for work in works.iter_mut() {
        work.can_be_seen = uninstaller.is_still_installed(work.plan);
    }
    let mut watch = Watch {
        session,
        step,
        turn: Instant::now(),
        is_stopped: false,
    };
    for (at, work) in works.iter_mut().enumerate() {
        if watch.is_stopped || watch.wait(Duration::ZERO) == Turn::Stop {
            break;
        }
        let number = |n: usize| Value::Number(i64::try_from(n).unwrap_or(i64::MAX));
        let values = [number(at + 1), number(all), Value::Text(&work.plan.name)];
        let now = session.language.fill("{0} of {1}: {2}", &values);
        session.change(step, |step| {
            if let Some(Part::Progress { text, done, .. }) = step.parts.first_mut() {
                *text = now;
                *done = at;
            }
        });
        watch.set(at, session.text("Uninstalling…"));
        watch.turn = Instant::now();
        uninstall(&mut watch, at, work);
        watch.set(at, state(session, &work.outcome, is_burning));
    }
    // Some needed longer than the user or NaRa waited, and one may have taken another along.
    for work in works {
        if work.outcome == Outcome::StillThere {
            work.take_result(session, Duration::ZERO);
        }
        let is_seen = work.can_be_seen && work.outcome != Outcome::Gone;
        if is_seen && !uninstaller.is_still_installed(work.plan) {
            work.outcome = Outcome::Gone;
            work.note(session);
        }
    }
}

fn uninstall(watch: &mut Watch, at: usize, work: &mut Work) {
    let session = watch.session;
    let uninstaller = &session.host.uninstaller;
    let plan = work.plan;
    if plan.package_family.is_some() {
        work.note(session);
        let (tell, removing) = channel();
        let plan = plan.clone();
        session.host.beside(move |host| {
            let _ = tell.send(host.uninstaller.remove_store_app(&plan));
        });
        work.outcome = Outcome::StillThere;
        work.removing = Some(removing);
        while !work.take_result(session, Duration::from_millis(100)) {
            if watch.wait(Duration::from_millis(100)) != Turn::Over {
                return;
            }
        }
        return;
    }
    if plan.command.is_none() {
        work.outcome = Outcome::Unknown;
        return;
    }
    if work.can_be_seen && !uninstaller.is_still_installed(plan) {
        work.outcome = Outcome::Gone;
        return work.note(session);
    }
    let is_alone = uninstaller.runs_by_itself(plan);
    if is_alone && !wait_for_installer(watch) {
        return;
    }
    match uninstaller.start_uninstaller(plan, true) {
        Ok(()) => work.note(session),
        Err(UninstallError::NotStarted(LaunchError::Cancelled)) => {
            work.outcome = Outcome::StillThere;
            return;
        }
        Err(error) => {
            work.outcome = Outcome::Failed(error.text(session.language));
            return;
        }
    }
    watch.set(
        at,
        session.text(if is_alone {
            "Uninstalling… If nothing happens, choose “Next app”."
        } else if work.can_be_seen {
            "Follow the steps in its window."
        } else {
            "Follow the steps in its window, then choose “Next app”."
        }),
    );
    let begun = Instant::now();
    while !(is_alone && has_passed(begun, PATIENCE)) {
        if watch.wait(Duration::from_secs(1)) != Turn::Over {
            break;
        }
        if work.can_be_seen && !uninstaller.is_still_installed(plan) {
            watch.wait(LAST_FILES);
            work.outcome = Outcome::Gone;
            return;
        }
    }
    work.outcome = if !work.can_be_seen {
        Outcome::Unknown
    } else if uninstaller.is_still_installed(plan) {
        Outcome::StillThere
    } else {
        Outcome::Gone
    };
}

/// Another installation that Windows is busy with. False when the turn is over.
fn wait_for_installer(watch: &mut Watch) -> bool {
    let is_over = Cancellation::default();
    thread::scope(|scope| {
        let waiting = scope.spawn(|| wait_for_windows_installer(&is_over));
        while !waiting.is_finished() {
            if watch.wait(Duration::from_millis(50)) != Turn::Over {
                is_over.cancel();
            }
        }
        waiting.join().unwrap_or(false) && !is_over.is_cancelled()
    })
}

// ---- What they left behind -----------------------------------------------------------------------

fn remove_leftovers(session: &Session, works: &mut [Work]) {
    let uninstaller = &session.host.uninstaller;
    // By force only what the user has been asked about by itself: whoever cancelled an uninstaller may have changed their mind.
    let mut through: Vec<&mut Work> = works
        .iter_mut()
        .filter(|w| {
            matches!(w.outcome, Outcome::Gone | Outcome::Unknown) && w.plan.package_family.is_none()
        })
        .collect();
    if through.is_empty() {
        return;
    }
    session.busy(
        session.language.text("Looking for what they left behind…"),
        None,
        || {
            let mut seen: Vec<Leftover> = Vec::new();
            for work in &mut through {
                work.was_there = is_program_there(work.plan);
                work.left = uninstaller.leftovers(work.plan);
                // Two apps of one maker can share a folder of settings. It is offered once.
                work.left
                    .items
                    .retain(|item| !seen.iter().any(|known| known.is_same_thing(item)));
                seen.extend(work.left.items.iter().cloned());
            }
        },
    );
    let some: Vec<_> = through
        .iter()
        .filter(|work| !work.left.items.is_empty())
        .collect();
    let offered: Vec<_> = some.iter().map(|work| (work.plan, &work.left)).collect();
    if offered.is_empty() {
        return;
    }
    let Some(chosen) = session.pick(&offered) else {
        return;
    };
    let together: Vec<Leftover> = chosen.iter().flatten().cloned().collect();
    if !session.close_programs(&together) {
        return;
    }
    let owner = crate::windows::owner(session.host);
    let text = session.count(together.len(), "Removing {0} item…", "Removing {0} items…");
    session.busy(&text, None, || {
        let mut chosen = chosen.into_iter();
        for work in through
            .iter_mut()
            .filter(|work| !work.left.items.is_empty())
        {
            let chosen = chosen.next().unwrap_or_default();
            if !chosen.is_empty() {
                work.removal = uninstaller.remove(work.plan, &chosen, owner, true);
            }
        }
    });
    for work in through
        .iter_mut()
        .filter(|work| work.outcome == Outcome::Unknown)
    {
        let removed = work
            .removal
            .items
            .iter()
            .filter(|item| item.why_stayed.is_none())
            .count();
        let is_gone = is_gone(work.plan, removed, work.left.items.len(), may_exist)
            // For one whose folder was listed under another app that shares it.
            || work.was_there && has_program_gone(work.plan);
        if is_gone {
            work.outcome = Outcome::Gone;
            work.note(session);
        }
    }
}

/// An uninstaller can take its entry from the list of Windows and still leave the program, such as when it is running. The last files
/// may also go a little after the entry does.
fn look_again(works: &mut [Work]) {
    let is_doubtful = |work: &Work| {
        work.outcome == Outcome::Gone && work.plan.command.is_some() && is_program_there(work.plan)
    };
    for _ in 0..12 {
        if !works.iter().any(is_doubtful) {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    for work in works.iter_mut().filter(|work| is_doubtful(work)) {
        work.outcome = Outcome::ProgramStays;
    }
}

// ---- The report ----------------------------------------------------------------------------------

fn report(session: &Session, works: &[Work], is_burning: bool) {
    let gone: Vec<_> = works
        .iter()
        .filter(|work| work.outcome == Outcome::Gone)
        .collect();
    let mut parts = Vec::new();
    if is_burning && !gone.is_empty() {
        let apps = gone
            .iter()
            .take(MOST_FIRES)
            .map(|work| work.plan.entry.id.clone())
            .collect();
        parts.push(Part::Ash {
            apps,
            text: None,
            space: None,
        });
    }
    let mut lines = Vec::new();
    // What is still there comes first.
    let (first, last): (Vec<_>, Vec<_>) =
        works.iter().partition(|work| work.outcome != Outcome::Gone);
    for work in first.into_iter().chain(last) {
        lines.push(heading(work.plan.name.clone()));
        lines.push(Line::Note(state(
            session,
            &work.outcome,
            is_burning && work.outcome != Outcome::Unknown,
        )));
        let removed = &work.removal;
        let stayed = removed.items.iter().filter_map(|item| session.stayed(item));
        lines.extend(stayed.map(|text| Line::Note(session.say("Still there: {0}", &text))));
        let paths = removed
            .items
            .iter()
            .filter(|item| item.why_stayed.is_none());
        lines.extend(paths.map(|item| Line::Path(place(&item.item))));
        lines.extend(session.mentions(&removed.mentions).map(Line::Note));
    }
    parts.push(Part::Lines { lines });
    if !is_burning && !gone.is_empty() {
        parts.push(session.note(
            "Some apps leave files behind. “Burn” finds those too, as long as the app is still there.",
        ));
    }
    let is_there = |work: &Work| matches!(work.outcome, Outcome::StillThere | Outcome::Failed(_));
    if is_burning && works.iter().any(is_there) {
        parts.push(session.paragraph("To remove one by force, burn it alone."));
    }
    parts.extend(session.whereabouts(works.iter().flat_map(|work| &work.removal.items)));
    let backups: Vec<_> = works
        .iter()
        .filter_map(|w| w.removal.backup_folder.as_deref())
        .collect();
    let backup = match backups.as_slice() {
        [] => None,
        [one] => Some((*one).to_owned()),
        [first, ..] => parent(first),
    };
    parts.extend(backup.as_deref().map(|folder| session.backup(folder)));

    let title = if gone.len() == works.len() {
        session.count(gone.len(), "{0} app is gone", "{0} apps are gone")
    } else if gone.is_empty() {
        session.text("No app was uninstalled")
    } else {
        let number = |n: usize| Value::Number(i64::try_from(n).unwrap_or(i64::MAX));
        let values = [number(gone.len()), number(works.len())];
        session.language.fill("{0} of {1} apps are gone", &values)
    };
    session.host.burning.set_working(false);
    let id = session.show(session.report(title, parts, backup.as_deref()));
    let is_closed = Cancellation::default();
    let meters: Vec<_> = gone
        .iter()
        .map(|w| (w.space.as_ref(), &w.removal.items))
        .collect();
    let answer = thread::scope(|scope| {
        if is_burning && !gone.is_empty() {
            scope.spawn(|| {
                let spaces = meters
                    .iter()
                    .map(|(space, removed)| space.as_ref()?.finish(removed, &is_closed));
                let spaces: Vec<Option<Reclaimed>> = spaces.collect();
                let sentence =
                    Reclaimed::sum(&spaces).and_then(|sum| sum.sentence(session.language));
                if let Some(sentence) = sentence {
                    session.change(id, |step| set_space(step, sentence));
                }
            });
        }
        let answer = session.wait_for(id);
        is_closed.cancel();
        answer
    });
    if let Some(folder) = backup.filter(|_| answer.confirm) {
        open_folder(&folder);
    }
}
