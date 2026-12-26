#![allow(clippy::unwrap_used)]

use super::*;
use crate::testing::TestFolder;
use std::fs;
use windows::Win32::System::Registry::{HKEY, RegCloseKey, RegCreateKeyW, RegDeleteTreeW};
use windows::core::HSTRING;

const LONG: Duration = Duration::from_secs(10);

struct Events(Receiver<Sources>);

impl Events {
    fn next(&self) -> Sources {
        self.0.recv_timeout(LONG).unwrap()
    }

    /// One action can cause several events. Waits for all of them, and forgets them.
    fn settle(&self) {
        while self.0.recv_timeout(Duration::from_millis(150)).is_ok() {}
    }

    fn are_none_for(&self, milliseconds: u64) -> bool {
        let time = Duration::from_millis(milliseconds);
        self.0.recv_timeout(time) == Err(RecvTimeoutError::Timeout)
    }
}

struct Watching {
    events: Events,
    stop: Arc<Event>,
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.stop.set();
    }
}

fn watching(make: impl FnOnce() -> Box<dyn Watch> + Send + 'static) -> Watching {
    let ((signal, events), (ready, is_ready)) = (mpsc::channel(), mpsc::channel());
    let stop = Arc::new(Event::lasting().unwrap());
    let stopped = Arc::clone(&stop);
    thread::spawn(move || {
        let mut watches = [make()];
        ready.send(()).unwrap();
        listen(&mut watches, &stopped, &signal);
    });
    is_ready.recv().unwrap();
    let events = Events(events);
    Watching { events, stop }
}

fn watching_folder(folder: &str, is_deep: bool, interest: Interest) -> Watching {
    let place = Place {
        folder: folder.to_owned(),
        is_deep,
        interest,
        sources: Source::Desktop.into(),
    };
    watching(move || Box::new(FolderWatch::new(place)))
}

/// What has been told, one after the other, and where to signal.
fn calmed(quiet: u64, limit: u64) -> (Sender<Sources>, Events) {
    let (signal, signals) = mpsc::channel();
    let (told, events) = mpsc::channel();
    let patience = Patience {
        quiet: Duration::from_millis(quiet),
        limit: Duration::from_millis(limit),
    };
    thread::spawn(move || calm(&signals, patience, |sources| told.send(sources).unwrap()));
    (signal, Events(events))
}

#[test]
fn burst_becomes_one_event_with_all_sources() {
    // Long enough that a busy PC does not pause for as long between two signals: that would rightly be two events.
    let (signal, events) = calmed(1500, 30_000);
    for number in 0..20 {
        let source = if number % 2 == 0 {
            Source::StartMenu
        } else {
            Source::Registry
        };
        signal.send(source.into()).unwrap();
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        events.next(),
        Sources::from(Source::StartMenu) | Source::Registry
    );
    assert!(events.are_none_for(2000));
}

#[test]
fn endless_changes_are_reported_in_between() {
    let (signal, events) = calmed(5000, 300);
    let noise = thread::spawn(move || {
        for _ in 0..100 {
            signal.send(Source::Desktop.into()).unwrap();
            thread::sleep(Duration::from_millis(20));
        }
    });
    // Would never come if only silence counted.
    events.next();
    events.next();
    noise.join().unwrap();
}

#[test]
fn shortcut_created_renamed_and_deleted_is_noticed() {
    let folder = TestFolder::new();
    let watching = watching_folder(folder.path(), true, Interest::Everything);
    let events = &watching.events;
    folder.file(r"sub\App.lnk");
    assert_eq!(events.next(), Source::Desktop.into());
    events.settle();
    let (old, new) = (folder.at(r"sub\App.lnk"), folder.at(r"sub\Renamed.lnk"));
    fs::rename(old, &new).unwrap();
    events.next();
    events.settle();
    fs::remove_file(new).unwrap();
    events.next();
}

#[test]
fn changed_content_of_other_files_is_ignored() {
    let folder = TestFolder::new();
    folder.file("desktop.ini");
    let watching = watching_folder(folder.path(), false, Interest::Everything);
    folder.write("desktop.ini", b"more");
    assert!(watching.events.are_none_for(300));
}

#[test]
fn program_folders_only_report_folders() {
    let folder = TestFolder::new();
    let watching = watching_folder(folder.path(), false, Interest::Folders);
    folder.file("file.exe");
    assert!(watching.events.are_none_for(300));
    folder.folder("New app");
    watching.events.next();
}

#[test]
fn folder_that_appears_later_is_picked_up() {
    let folder = TestFolder::new();
    let watching = watching_folder(&folder.at(r"later\deeper"), false, Interest::Everything);
    folder.folder(r"later\deeper");
    watching.events.next();
    watching.events.settle();
    folder.file(r"later\deeper\a.lnk");
    watching.events.next();
}

#[test]
fn deleted_and_recreated_folder_keeps_being_watched() {
    let folder = TestFolder::new();
    let shaky = folder.folder("shaky");
    let watching = watching_folder(&shaky, false, Interest::Everything);
    let events = &watching.events;
    fs::remove_dir(&shaky).unwrap();
    events.next();
    events.settle();
    fs::create_dir(&shaky).unwrap();
    events.next();
    events.settle();
    folder.file(r"shaky\a.lnk");
    events.next();
}

#[test]
fn more_changes_than_there_is_room_for_are_still_news() {
    let folder = TestFolder::new();
    let mut changes = FolderChanges::new(folder.path(), false, What::FilesAndFolders).unwrap();
    let name = "a".repeat(100);
    for number in 0..400 {
        folder.file(&format!("{name}{number}"));
    }
    // The first request was answered with the first file alone. The rest did not fit.
    assert_eq!(changes.changes().unwrap()[0].name, format!("{name}0"));
    assert!(changes.changes().is_err());
}

#[test]
fn folder_on_a_server_that_is_off_does_not_hold_up_the_caller() {
    let start = Instant::now();
    let mut watcher = ChangeWatcher::new(|_| {});
    watcher.start(&ScanOptions {
        extra_folders: vec![r"\\192.0.2.79\share\apps".into()],
        ..ScanOptions::default()
    });
    drop(watcher);
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
}

struct TestKey(HSTRING);

impl TestKey {
    fn make(name: &str) {
        let mut key = HKEY::default();
        // SAFETY: the texts live as long as the call, and the new key is closed at once.
        unsafe {
            RegCreateKeyW(
                crate::system::Hive::CurrentUser.handle(),
                &HSTRING::from(name),
                &mut key,
            )
            .ok()
            .unwrap();
            RegCloseKey(key).ok().unwrap();
        }
    }
}

impl Drop for TestKey {
    fn drop(&mut self) {
        // SAFETY: only the key that this test has made.
        let _ = unsafe { RegDeleteTreeW(crate::system::Hive::CurrentUser.handle(), &self.0) };
    }
}

#[test]
fn registry_changes_are_noticed_again_and_again() {
    let name = format!(r"Software\NaRa-Rust-Test-{}", std::process::id());
    TestKey::make(&name);
    let _key = TestKey(HSTRING::from(&name));
    let key = Key::open(crate::system::Hive::CurrentUser, &name).unwrap();
    let watching = watching(move || Box::new(KeyWatch::new(key).unwrap()));
    for number in 0..3 {
        TestKey::make(&format!(r"{name}\App{number}"));
        assert!(watching.events.next().has(Source::Registry));
        watching.events.settle();
    }
    drop(TestKey(HSTRING::from(format!(r"{name}\App1"))));
    watching.events.next();
}

/// Only the events of one source: other programs on this PC may change things at the same time.
fn watcher_of(source: Source, quiet: u64) -> (ChangeWatcher, Events) {
    let (told, events) = mpsc::channel();
    let patience = Patience {
        quiet: Duration::from_millis(quiet),
        limit: Duration::from_secs(5),
    };
    let tell = move |sources: Sources| {
        if sources.has(source) {
            let _ = told.send(sources);
        }
    };
    (ChangeWatcher::with_patience(tell, patience), Events(events))
}

#[test]
fn saving_a_document_on_the_desktop_is_no_reason_to_scan() {
    let folder = TestFolder::new();
    let (mut watcher, events) = watcher_of(Source::Desktop, 50);
    // Watched like the desktop.
    watcher.start(&ScanOptions {
        shortcut_archive: Some(folder.path().into()),
        ..ScanOptions::default()
    });
    fs::remove_file(folder.file("~$letter.docx")).unwrap();
    fs::rename(folder.file("letter.tmp"), folder.at("letter.docx")).unwrap();
    assert!(events.are_none_for(400));

    fs::rename(folder.file("tool.exe.crdownload"), folder.at("tool.exe")).unwrap();
    events.next();
    events.settle();
    fs::rename(folder.at("tool.exe"), folder.at("tool.old")).unwrap();
    events.next();
}

#[test]
fn watches_the_folders_of_its_options_until_stopped() {
    let folder = TestFolder::new();
    let (mut watcher, events) = watcher_of(Source::ProgramFolders, 100);
    let options = |folder: String| ScanOptions {
        extra_folders: vec![folder],
        ..ScanOptions::default()
    };
    let (first, second) = (folder.folder("first"), folder.folder("second"));
    watcher.start(&options(first));
    folder.file(r"first\a.exe");
    events.next();

    watcher.start(&options(second));
    folder.file(r"second\b.exe");
    events.next();
    events.settle();

    // Not even what has already changed.
    folder.file(r"second\c.exe");
    watcher.stop();
    folder.file(r"second\d.exe");
    assert!(events.are_none_for(400));
}
