//! A small text file that only grows to 512 KB and has one predecessor. Logging never fails.

use crate::model::Moment;
use crate::sync::lock;
use std::fmt::Display;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use time::format_description::StaticFormatDescription;
use time::macros::format_description;

const MOST_BYTES: u64 = 512 * 1024;

const TIME: StaticFormatDescription =
    format_description!("[year]-[month]-[day] [hour]:[minute]:[second].[subsecond digits:3]");

static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Until this is called, nothing is written.
pub fn init(folder: &Path) {
    *lock(&FILE) = fs::create_dir_all(folder)
        .ok()
        .map(|()| folder.join("nexus.log"));
}

pub fn info(message: impl Display) {
    write("INF", &message);
}

pub fn warn(message: impl Display) {
    write("WRN", &message);
}

pub fn error(message: impl Display) {
    write("ERR", &message);
}

fn write(level: &str, message: &dyn Display) {
    let file = lock(&FILE);
    let Some(file) = file.as_deref() else {
        return;
    };
    let thread = std::thread::current().id();
    let now = Moment::now().wall().format(TIME).unwrap_or_default();
    let line = format!("{now} {level} [{thread:?}] {message}");
    // A full disk or a locked file: dropping a line is fine.
    let _ = append(file, &line);
}

/// The size is checked for every line: NaRa runs for weeks, and an error that repeats must not fill the disk meanwhile.
pub fn append(file: &Path, line: &str) -> io::Result<()> {
    if fs::metadata(file).is_ok_and(|m| m.len() > MOST_BYTES) {
        // If somebody has it open: better no line than no limit.
        fs::rename(file, file.with_extension("old.log"))?;
    }
    let mut log = OpenOptions::new().create(true).append(true).open(file)?;
    writeln!(log, "{line}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::Listeners;
    use std::sync::Arc;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_line_has_its_time_in_columns_and_the_reason_of_a_failure() {
        let folder = std::env::temp_dir().join(format!("nara-log-{}", std::process::id()));
        init(&folder);
        let listeners = Listeners::new("settings");
        listeners.add(|number: &Arc<i32>| panic!("the reason is {number}"));
        listeners.tell(|| Arc::new(7));
        *lock(&FILE) = None;
        let log = fs::read_to_string(folder.join("nexus.log")).unwrap();
        fs::remove_dir_all(folder).unwrap();
        let line = log.lines().find(|l| l.contains("listener")).unwrap();
        let time = Moment::parse(&line[..23].replace(' ', "T"));
        assert!(time.is_some() && line[23..].starts_with(" ERR ["), "{line}");
        assert!(
            line.ends_with("] A settings listener failed: the reason is 7"),
            "{line}"
        );
    }
}
