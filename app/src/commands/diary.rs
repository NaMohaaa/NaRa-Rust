use super::commands;
use crate::host::Host;
use nara_core::diary::query::{self, DiarySpan, DiaryTopic};
use nara_core::diary::{DiaryEntry, DiaryKind};
use nara_core::discovery::clean_all_versions;
use nara_core::language::Value;
use nara_core::model::Moment;
use nara_windows::system::clock_time;
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    days: Vec<Day>,
    count: String,
    since: String,
    has_entries: bool,
    empty_title: String,
    empty_text: String,
}

#[derive(Serialize)]
pub struct Day {
    name: String,
    rows: Vec<Row>,
}

#[derive(Serialize)]
pub struct Row {
    name: String,
    glyph: &'static str,
    kind: &'static str,
    what: String,
    time: String,
    /// The app, if it is still there.
    app: Option<String>,
    /// What to look for in "Get apps", for one that is gone.
    again: Option<String>,
}

fn glyph(kind: DiaryKind) -> (&'static str, &'static str) {
    match kind {
        DiaryKind::Added => ("\u{E710}", "added"),
        DiaryKind::Updated => ("\u{E895}", "updated"),
        DiaryKind::Removed => ("\u{E74D}", "removed"),
        _ => ("\u{E7E8}", "startup"),
    }
}

fn what(host: &Host, entry: &DiaryEntry, since: Option<Moment>) -> String {
    let language = host.language;
    let with_version = |text: &str| {
        let text = language.text(text);
        match &entry.to_version {
            None => text.to_owned(),
            Some(version) => {
                let version = language.fill("Version {0}", &[Value::Text(version)]);
                language.fill("{0} · {1}", &[Value::Text(text), Value::Text(&version)])
            }
        }
    };
    match entry.kind {
        // Windows moves its date forward when an app is updated, so of the time before the diary nobody can say which it was.
        DiaryKind::Added if entry.day_only && since.is_some_and(|since| entry.when < since) => {
            language.text("Installed or updated").to_owned()
        }
        DiaryKind::Added if entry.by_nara => with_version("Installed with NaRa"),
        DiaryKind::Added => with_version("New on this PC"),
        DiaryKind::Updated => match (&entry.from_version, &entry.to_version) {
            (Some(from), Some(to)) => language.fill(
                "Updated from {0} to {1}",
                &[Value::Text(from), Value::Text(to)],
            ),
            _ => with_version("Updated"),
        },
        DiaryKind::Removed if entry.by_nara => language.text("Removed with NaRa").to_owned(),
        DiaryKind::Removed => language.text("Removed from this PC").to_owned(),
        DiaryKind::StartsWithWindows => language.text("Now starts with Windows").to_owned(),
        _ => language.text("No longer starts with Windows").to_owned(),
    }
}

/// What happened while NaRa was closed only has a limit: "after 20 December".
fn time(host: &Host, entry: &DiaryEntry) -> String {
    if entry.day_only {
        return String::new();
    }
    let Some(after) = entry.after.map(Moment::on_this_pc) else {
        return clock_time(entry.when.on_this_pc());
    };
    let after = if after.day() == entry.day() {
        clock_time(after)
    } else {
        host.language.day_and_month(after.day())
    };
    host.say("after {0}", &after)
}

fn row(host: &Host, entry: &DiaryEntry, since: Option<Moment>) -> Row {
    let is_removed = entry.kind == DiaryKind::Removed;
    // A removed one is only looked for by its id: another version may have the same name.
    let known = entry
        .app_id
        .as_deref()
        .filter(|id| host.with_app(id, |_| ()).is_some());
    let known = known.map(str::to_owned);
    let by_name = || host.names().find(&entry.name).map(str::to_owned);
    let (glyph, kind) = glyph(entry.kind);
    Row {
        name: entry.name.clone(),
        glyph,
        kind,
        what: what(host, entry, since),
        time: time(host, entry),
        app: known.or_else(|| by_name().filter(|_| !is_removed)),
        again: is_removed.then(|| clean_all_versions(&entry.name)),
    }
}

fn topic(name: &str) -> DiaryTopic {
    match name {
        "added" => DiaryTopic::Added,
        "updated" => DiaryTopic::Updated,
        "removed" => DiaryTopic::Removed,
        "startup" => DiaryTopic::Startup,
        _ => DiaryTopic::All,
    }
}

fn span(name: &str) -> DiarySpan {
    match name {
        "today" => DiarySpan::Today,
        "threeDays" => DiarySpan::ThreeDays,
        "week" => DiarySpan::Week,
        "month" => DiarySpan::Month,
        _ => DiarySpan::Any,
    }
}

commands! {
    fn diary(host, topic_name: String, span_name: String, text: String) -> Page {
        let language = host.language;
        let data = host.diary.data();
        let today = Moment::now().on_this_pc().day();
        let text = text.trim();
        let entries = query::select(&data.entries, topic(&topic_name), span(&span_name), text, today);
        let mut days: Vec<Day> = Vec::new();
        let mut last = None;
        for entry in &entries {
            if last != Some(entry.day()) {
                last = Some(entry.day());
                days.push(Day { name: language.day_heading(entry.day(), today), rows: Vec::new() });
            }
            if let Some(day) = days.last_mut() {
                day.rows.push(row(host, entry, data.since));
            }
        }
        let has_entries = !data.entries.is_empty();
        let (title, about) = if !has_entries {
            ("Nothing has changed yet", "When an app is added, updated or removed, you will find it here.")
        } else if text.is_empty() {
            ("No changes here", "Nothing like this happened in the time you chose.")
        } else {
            ("", "Try part of the name, or a longer time.")
        };
        let since = data.since.map(|since| {
            let day = since.on_this_pc().day();
            let date = format!("{} {}", language.day_and_month(day), day.year());
            host.say("NaRa has kept this diary since {0}. Anything older is what Windows remembers.", &date)
        });
        Page {
            count: language.count(i64::try_from(entries.len()).unwrap_or(i64::MAX), "{0} change", "{0} changes", &[]),
            days,
            since: since.unwrap_or_default(),
            has_entries,
            empty_title: if title.is_empty() { host.nothing_found(text) } else { language.text(title).to_owned() },
            empty_text: language.text(about).to_owned(),
        }
    }

    fn diary_clear(host) { host.diary.clear(); }
}
