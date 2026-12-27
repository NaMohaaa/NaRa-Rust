//! The words for what is found, what goes and what stays.

use super::{Group, Line, Part, Pick, Session, Step, may_exist};
use nara_core::Cancellation;
use nara_core::chars::same_ignoring_case;
use nara_core::language::Value;
use nara_core::uninstalling::{
    Leftover, LeftoverKind, Leftovers, Mention, Plan, RemovedItem, bytes_text,
};
use nara_windows::uninstalling::folder_size;
use std::thread;
use std::time::Duration;

/// So many names are read; more are only counted.
const MOST_NAMES: usize = 8;
const SIZE_PATIENCE: Duration = Duration::from_secs(10);
/// Sizes are looked up by so many at once.
const COUNTERS: usize = 3;

pub fn place(item: &Leftover) -> String {
    match &item.value_name {
        None => item.path.clone(),
        Some(value) => format!("{}\\{value}", item.path),
    }
}

impl Session<'_> {
    pub(super) fn paragraph(&self, english: &str) -> Part {
        Part::Text {
            text: self.text(english),
        }
    }

    pub(super) fn note(&self, english: &str) -> Part {
        Part::Note {
            text: self.text(english),
        }
    }

    pub(super) fn label(&self, item: &Leftover) -> String {
        let label = self.language.text(match item.kind {
            LeftoverKind::InstallFolder => "Program folder",
            LeftoverKind::ProgramFile => "Program file",
            LeftoverKind::Shortcut => "Shortcut",
            LeftoverKind::UninstallRecord => "Entry in Windows' list of installed apps",
            LeftoverKind::AppPath => "Registry entry that lets Windows find the program",
            LeftoverKind::RunEntry => "Registry entry that starts it with Windows",
            LeftoverKind::DataFolder => "Data folder",
            LeftoverKind::SoftwareKey => "Settings in the registry",
        });
        if item.may_hold_user_data {
            self.say("{0}, may contain your settings, saves or documents", label)
        } else {
            label.to_owned()
        }
    }

    /// "A, B, C and 3 more". Not simply joined: each name keeps its own direction in Arabic.
    pub(super) fn listed(&self, names: &[String]) -> String {
        let mut some = names.iter().take(MOST_NAMES);
        let first = some.next().cloned().unwrap_or_default();
        let list = some.fold(first, |all, name| {
            self.language
                .fill("{0}, {1}", &[Value::Text(&all), Value::Text(name)])
        });
        let more = names.len().saturating_sub(MOST_NAMES);
        if more == 0 {
            return list;
        }
        let more = i64::try_from(more).unwrap_or(i64::MAX);
        self.language.count(
            more,
            "{1} and {0} more",
            "{1} and {0} more",
            &[Value::Text(&list)],
        )
    }

    pub(super) fn mentions(&self, mentions: &[Mention]) -> Option<String> {
        let names: Vec<_> = mentions
            .iter()
            .map(|mention| mention.text(self.language))
            .collect();
        let text = "Windows still has {0}, which starts something from the removed folder. NaRa leaves that alone.";
        (!names.is_empty()).then(|| self.say(text, &self.listed(&names)))
    }

    /// "{0}: {1}." for something that did not go.
    pub(super) fn stayed(&self, removed: &RemovedItem) -> Option<String> {
        let why = removed.why_stayed?.text(self.language);
        Some(self.language.fill(
            "{0}: {1}.",
            &[Value::Text(&place(&removed.item)), Value::Text(why)],
        ))
    }

    /// Where the files are now, if any went.
    pub(super) fn whereabouts<'a>(
        &self,
        gone: impl Iterator<Item = &'a RemovedItem>,
    ) -> Option<Part> {
        let files: Vec<_> = gone
            .filter(|r| r.why_stayed.is_none() && !r.item.kind.is_registry())
            .collect();
        if files.is_empty() {
            return None;
        }
        // Windows asks before it deletes what is too big for the Recycle Bin, and the user may have said yes.
        let is_unsure = files.iter().any(|removed| removed.in_bin.is_none());
        Some(self.paragraph(if is_unsure {
            "Files are in the Recycle Bin, unless Windows asked you to delete something for good. You can restore them there until you empty it."
        } else {
            "Files are in the Recycle Bin. You can restore them there until you empty it."
        }))
    }

    pub(super) fn backup(&self, folder: &str) -> Part {
        let text =
            "The registry entries are saved in {0}. Open a file there to put its entry back.";
        Part::Text {
            text: self.say(text, folder),
        }
    }

    /// The last dialog, with a button for the saved entries of the registry.
    pub(super) fn report(&self, title: String, parts: Vec<Part>, backup: Option<&str>) -> Step {
        Step {
            title,
            parts,
            confirm: backup.map(|_| self.text("Open backup folder")),
            cancel: Some(self.text("Close")),
            ..Step::default()
        }
    }

    /// In Windows "Configure Java" is removed by removing all of Java.
    pub(super) fn other_name(&self, plan: &Plan) -> Option<String> {
        use nara_core::discovery::NameKey;
        let listed = plan.records.first()?.name.as_deref()?;
        let is_other = NameKey::of(listed).base != NameKey::of(&plan.name).base;
        is_other.then(|| {
            self.say(
                "In Windows it belongs to “{0}”. All of that is uninstalled.",
                listed,
            )
        })
    }

    // ---- What is left ----------------------------------------------------------------------------

    /// Shows what is left of one app, or of several one below the other. Returns what was ticked of each, in the same order. `None`
    /// when the user wants nothing removed.
    pub(super) fn pick(&self, apps: &[(&Plan, &Leftovers)]) -> Option<Vec<Vec<Leftover>>> {
        let is_one = apps.len() == 1;
        let notes = |left: &Leftovers| -> Vec<String> {
            left.notes
                .iter()
                .map(|note| note.text(self.language))
                .collect()
        };
        let groups = apps.iter().map(|(plan, left)| Group {
            name: (!is_one).then(|| plan.name.clone()),
            notes: if is_one { Vec::new() } else { notes(left) },
            items: left.items.iter().map(|item| self.pick_of(item)).collect(),
        });
        let saved = format!(
            "{}\\Removed apps",
            crate::actions::documents_name(self.host)
        );
        let text = match apps {
            [(plan, _)] => {
                let values = [Value::Text(&plan.name), Value::Text(&saved)];
                let text = "This is what NaRa found of {0}. Files go to the Recycle Bin. Registry entries are saved in {1} before they are removed.";
                self.language.fill(text, &values)
            }
            _ => self.say(
                "This is what NaRa found of these apps. Files go to the Recycle Bin. Registry entries are saved in {0} before they are removed.",
                &saved,
            ),
        };
        let mut parts = vec![
            Part::Text { text },
            Part::Picks {
                groups: groups.collect(),
            },
        ];
        if apps
            .iter()
            .any(|(_, left)| left.items.iter().any(|item| item.may_hold_user_data))
        {
            parts.push(self.note(
                "Tick what may hold your settings, saves or documents only if you no longer need them.",
            ));
        }
        if let [(_, left)] = apps {
            parts.extend(notes(left).into_iter().map(|text| Part::Note { text }));
        }
        let title = match apps {
            [(plan, _)] => self.say("What is left of {0}", &plan.name),
            _ => self.text("What is left of them"),
        };
        // The page counts what is ticked, and says so on the button.
        let id = self.show(Step {
            title,
            parts,
            confirm: Some(self.text("Remove")),
            cancel: Some(self.text("Cancel")),
            ..Step::default()
        });
        let all: Vec<&Leftover> = apps.iter().flat_map(|(_, left)| &left.items).collect();
        let answer = self.while_measuring(id, &all, || self.wait_for(id));
        if !answer.confirm {
            return None;
        }
        let mut at = 0;
        let mut chosen = Vec::with_capacity(apps.len());
        for (_, left) in apps {
            let mine = left.items.iter().enumerate();
            let mine = mine.filter(|(i, _)| answer.ticks.contains(&(at + i)));
            chosen.push(mine.map(|(_, item)| item.clone()).collect::<Vec<_>>());
            at += left.items.len();
        }
        chosen
            .iter()
            .any(|chosen| !chosen.is_empty())
            .then_some(chosen)
    }

    fn pick_of(&self, item: &Leftover) -> Pick {
        let is_home = matches!(
            item.kind,
            LeftoverKind::InstallFolder | LeftoverKind::ProgramFile
        );
        Pick {
            label: self.label(item),
            place: place(item),
            size: None,
            is_ticked: item.is_ticked,
            is_home,
            follows: !item.kind.is_folder() && !item.may_hold_user_data,
        }
    }

    /// The sizes come one after the other, while the user already reads.
    fn while_measuring<T>(&self, id: u64, all: &[&Leftover], wait: impl FnOnce() -> T) -> T {
        let has_size =
            |item: &Leftover| item.kind.is_folder() || item.kind == LeftoverKind::ProgramFile;
        let files: Vec<_> = all
            .iter()
            .enumerate()
            .filter(|(_, item)| has_size(item))
            .collect();
        let is_over = Cancellation::default();
        thread::scope(|scope| {
            for counter in 0..COUNTERS.min(files.len()) {
                let (files, is_over) = (&files, &is_over);
                scope.spawn(move || {
                    for (at, item) in files.iter().skip(counter).step_by(COUNTERS) {
                        let (bytes, is_all) = folder_size(&item.path, SIZE_PATIENCE, is_over);
                        if is_over.is_cancelled() {
                            return;
                        }
                        let bytes = bytes_text(bytes, self.language);
                        let size = if is_all {
                            bytes
                        } else {
                            self.say("more than {0}", &bytes)
                        };
                        self.change(id, |step| set_size(step, *at, size));
                    }
                });
            }
            let answer = wait();
            is_over.cancel();
            answer
        })
    }

    /// Whether nothing runs any more from what is about to be removed.
    pub(super) fn close_programs(&self, chosen: &[Leftover]) -> bool {
        let uninstaller = &self.host.uninstaller;
        let running = uninstaller.running(chosen);
        if running.is_empty() {
            return true;
        }
        let names = distinct(running.into_iter().map(|program| program.name));
        let text = "They run from what you are about to remove: {0}. Save your work in them. NaRa asks them to close, and ends the ones that don't.";
        let parts = vec![Part::Text {
            text: self.say(text, &self.listed(&names)),
        }];
        let title = self.text("Close these programs first?");
        if !self.question(title, parts, self.text("Close and remove")) {
            return false;
        }
        let patience = Duration::from_secs(8);
        let stubborn = self.busy(self.language.text("Closing programs…"), None, || {
            uninstaller.close(chosen, patience)
        });
        if stubborn.is_empty() {
            return true;
        }
        let names = distinct(stubborn.into_iter().map(|program| program.name));
        let text = "{0} could not be closed. Restart Windows, then choose “Burn it (force uninstall)” again.";
        let parts = vec![Part::Text {
            text: self.say(text, &self.listed(&names)),
        }];
        self.tell(self.text("Nothing was removed"), parts);
        false
    }
}

fn set_size(step: &mut Step, mut at: usize, size: String) {
    for part in &mut step.parts {
        let Part::Picks { groups } = part else {
            continue;
        };
        for group in groups {
            if let Some(pick) = group.items.get_mut(at) {
                pick.size = Some(size);
                return;
            }
            at -= group.items.len();
        }
    }
}

fn distinct(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for name in names {
        if !all.iter().any(|known| same_ignoring_case(known, &name)) {
            all.push(name);
        }
    }
    all
}

pub fn is_program_there(plan: &Plan) -> bool {
    !plan.is_hosted
        && plan
            .program
            .as_deref()
            .is_some_and(|program| std::path::Path::new(program).exists())
}

pub fn has_program_gone(plan: &Plan) -> bool {
    plan.program
        .as_deref()
        .is_some_and(|program| !may_exist(program))
}

pub fn heading(text: String) -> Line {
    Line::Heading(text)
}
