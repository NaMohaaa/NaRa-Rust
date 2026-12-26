//! Asking for updates and fetching them.

#![allow(clippy::unwrap_used)]

mod data;
mod github;

use data::TestData;
use github::*;
use nara_core::Cancellation;
use nara_core::language::Language;
use nara_core::updates::*;
use serde_json::json;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const NAME: &str = "NaRa-Setup-1.2.0.exe";

type Reply = Box<dyn Fn() -> Result<Answer, WebError> + Send + Sync>;

struct World {
    data: TestData,
    github: Arc<FakeGitHub>,
    service: UpdateService,
    update: Update,
}

impl World {
    fn new() -> Self {
        let data = TestData::new();
        let github = Arc::new(FakeGitHub::default());
        github.on(API, || json_reply(&release("1.2.0")));
        github.on(&address_of("1.2.0"), || redirect(STORAGE));
        github.on(STORAGE, || body(setup()));
        let service = service(&data, &github, Version(1, 1, 0));
        let update = update("1.2.0");
        Self {
            data,
            github,
            service,
            update,
        }
    }

    fn folder(&self) -> PathBuf {
        self.data.paths.updates()
    }

    fn setup_file(&self) -> PathBuf {
        self.folder().join(NAME)
    }

    /// Apart from the note about the last check.
    fn files(&self) -> Vec<String> {
        let Ok(files) = fs::read_dir(self.folder()) else {
            return Vec::new();
        };
        let names = files.map(|f| f.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = names.filter(|f| f != "release.json").collect();
        names.sort();
        names
    }

    fn put(&self, name: &str, content: impl AsRef<[u8]>) {
        fs::create_dir_all(self.folder()).unwrap();
        fs::write(self.folder().join(name), content).unwrap();
    }

    fn check(&self) -> Result<Option<Update>, UpdateError> {
        self.service.check(&Cancellation::default())
    }

    fn download(&self) -> Result<(), UpdateError> {
        download(&self.service, &self.update)
    }

    fn known(&self) -> Option<Update> {
        self.service.load_known()
    }
}

fn service(data: &TestData, github: &Arc<FakeGitHub>, version: Version) -> UpdateService {
    let web = Arc::clone(github) as Arc<dyn Web>;
    let service = UpdateService::new(&data.paths, version, FEED, web);
    service.with_patience(Duration::from_secs(20))
}

fn open(world: &World, update: &Update) -> Result<Setup, UpdateError> {
    open_unless(world, update, &Cancellation::default())
}

fn open_unless(
    world: &World,
    update: &Update,
    cancellation: &Cancellation,
) -> Result<Setup, UpdateError> {
    // Without Windows the file cannot be asked where it is. Here nobody moves it while it is opened, so its path tells as well.
    let setup = world.setup_file();
    let real_path = |_: &fs::File| fs::canonicalize(&setup);
    world.service.open_setup(update, &real_path, cancellation)
}

fn download(service: &UpdateService, update: &Update) -> Result<(), UpdateError> {
    service.download(update, &|_| {}, &Cancellation::default())
}

/// Some bytes, and then nothing for longer than anybody waits here.
fn silent(start: &[u8]) -> Result<Answer, WebError> {
    let wait = || {
        thread::sleep(Duration::from_secs(5));
        Ok(0)
    };
    Ok(reply(200, Troubled(Some(start.to_vec()), wait)))
}

// ---- Asking -------------------------------------------------------------------------------------

#[test]
fn asks_once_and_says_only_its_name_and_version() {
    let world = World::new();
    assert_eq!(world.check(), Ok(Some(world.update.clone())));
    let headers = [
        "User-Agent: NaRa/1.1.0",
        "Accept: application/vnd.github+json",
    ];
    let request = (API.to_owned(), headers.map(String::from).to_vec());
    assert_eq!(*world.github.requests.lock().unwrap(), [request]);
}

#[test]
fn what_was_found_is_known_after_a_restart_without_asking() {
    let world = World::new();
    world.check().unwrap();
    world.github.requests.lock().unwrap().clear();
    let known = |version| service(&world.data, &world.github, version).load_known();
    assert_eq!(known(Version(1, 1, 0)), Some(world.update.clone()));
    assert_eq!(known(Version(1, 2, 0)), None);
    assert!(world.github.asked().is_empty());

    world.service.forget_known();
    assert_eq!(world.known(), None);
    world.put("release.json", "<html>");
    assert_eq!(world.known(), None);
    let half = with(release("1.2.0"), "body", json!("XX")).to_string();
    world.put("release.json", half.replace("XX", "\\ud800"));
    assert_eq!(world.known(), None);
}

#[test]
fn nothing_newer_forgets_what_was_known() {
    let preview = with(release("1.2.0"), "prerelease", json!(true));
    for answer in [release("1.1.0"), preview] {
        let world = World::new();
        world.put("release.json", release("1.2.0").to_string());
        world.github.on(API, move || json_reply(&answer));
        assert_eq!(world.check(), Ok(None));
        assert_eq!(world.known(), None);
    }
}

#[test]
fn no_release_is_no_update() {
    let world = World::new();
    world.github.on(API, || status(404));
    assert_eq!(world.check(), Ok(None));
}

#[test]
fn refusals_are_explained_and_keep_what_was_known() {
    for (answer, text) in [
        (403, "hour"),
        (429, "hour"),
        (500, "problem"),
        (503, "problem"),
        (302, "sign-in page"),
        (418, "sign-in page"),
    ] {
        let world = World::new();
        world.put("release.json", release("1.2.0").to_string());
        world.github.on(API, move || status(answer));
        let error = world.check().unwrap_err().text(Language::English);
        assert!(error.contains(text), "{answer}: {error}");
        assert_eq!(world.known(), Some(world.update.clone()));
    }
}

#[test]
fn something_else_than_an_answer_of_github() {
    let world = World::new();
    let page = b"<html><body>Welcome to the hotel</body></html>";
    world.github.on(API, || body(page.to_vec()));
    assert_eq!(world.check(), Err(UpdateError::NotGitHub));
    // An answer without end.
    world.github.on(API, || Ok(reply(200, io::repeat(b' '))));
    assert_eq!(world.check(), Err(UpdateError::NotGitHub));
    world.github.on(API, || Err(WebError::NotSecure));
    assert_eq!(world.check(), Err(UpdateError::NotGitHub));
}

#[test]
fn no_network() {
    let world = World::new();
    world.github.on(API, || Err(WebError::NoConnection));
    assert_eq!(world.check(), Err(UpdateError::NoConnection));
    let broken = || Err(io::Error::other("reset"));
    world.github.on(API, move || {
        Ok(reply(200, Troubled(Some(b"{".to_vec()), broken)))
    });
    assert_eq!(world.check(), Err(UpdateError::NoConnection));
}

#[test]
fn a_silent_server_is_given_up() {
    let world = World::new();
    let service = service(&world.data, &world.github, Version(1, 1, 0));
    let service = service.with_patience(Duration::from_millis(200));
    let check = || service.check(&Cancellation::default());
    world.github.on(API, || silent(b"{"));
    let start = Instant::now();
    assert_eq!(check(), Err(UpdateError::NoConnection));
    // Not even the beginning of an answer.
    world.github.on(API, || {
        thread::sleep(Duration::from_secs(5));
        status(200)
    });
    assert_eq!(check(), Err(UpdateError::NoConnection));
    assert!(start.elapsed() < Duration::from_secs(4));
}

// ---- Downloading --------------------------------------------------------------------------------

#[test]
fn downloads_checks_and_reuses_the_setup() {
    let world = World::new();
    world.put("NaRa-Setup-1.1.5.exe", "old");
    world.put("notes of the user.txt", "old");
    let seen = Mutex::new(Vec::new());
    let progress = |share| seen.lock().unwrap().push(share);
    let done = world
        .service
        .download(&world.update, &progress, &Cancellation::default());
    assert_eq!(done, Ok(()));
    assert_eq!(world.files(), [NAME, "notes of the user.txt"]);
    assert_eq!(fs::read(world.setup_file()).unwrap(), setup());
    let seen = seen.into_inner().unwrap();
    assert_eq!(seen.last(), Some(&1.0));
    assert!(seen.is_sorted());

    assert_eq!(world.download(), Ok(()));
    assert_eq!(world.github.count_of(STORAGE), 1);
}

#[test]
fn what_a_crash_left_behind_is_replaced() {
    let world = World::new();
    world.put("NaRa-Setup-1.2.0.exe.part", "half");
    world.put(NAME, "damaged");
    assert_eq!(world.download(), Ok(()));
    assert_eq!(world.files(), [NAME]);
    assert_eq!(fs::read(world.setup_file()).unwrap(), setup());
}

/// Any program can write to the data folder. NaRa must not lend its name to what it finds there.
#[test]
fn a_release_and_setup_that_were_planted_are_not_used() {
    let world = World::new();
    let planted = [1, 2, 3];
    let release = with_asset(release("9.0.0"), "size", json!(planted.len()));
    let digest = json!(format!("sha256:{}", sha256(&planted)));
    let release = with_asset(release, "digest", digest);
    world.put("release.json", release.to_string());
    world.put("NaRa-Setup-9.0.0.exe", planted);
    let known = world.known().unwrap();
    let error = download(&world.service, &known).unwrap_err();
    assert_eq!(error, UpdateError::Replaced);
    assert!(error.is_outdated());
    let opened = open(&world, &known);
    assert_eq!(opened.unwrap_err(), UpdateError::Replaced);
}

#[test]
fn a_release_that_was_taken_back_is_not_used_any_more() {
    let world = World::new();
    world.download().unwrap();
    world.github.on(API, || status(404));
    assert_eq!(world.check(), Ok(None));
    assert_eq!(world.download(), Err(UpdateError::Replaced));
    let opened = open(&world, &world.update);
    assert_eq!(opened.unwrap_err(), UpdateError::Replaced);
}

#[test]
fn what_an_earlier_session_found_is_confirmed_once() {
    let world = World::new();
    world.put("release.json", release("1.2.0").to_string());
    let corrected = with(release("1.2.0"), "body", json!("A corrected description"));
    world.github.on(API, move || json_reply(&corrected));
    let known = world.known().unwrap();
    assert_eq!(download(&world.service, &known), Ok(()));
    assert_eq!(download(&world.service, &known), Ok(()));
    assert_eq!(world.github.count_of(API), 1);

    world.github.on(API, || Err(WebError::NoConnection));
    let offline = service(&world.data, &world.github, Version(1, 1, 0));
    let error = download(&offline, &known).unwrap_err();
    assert!(!error.is_outdated());
    assert!(world.setup_file().exists());
}

#[test]
fn another_file_than_the_announced_one_is_never_kept() {
    let mut other = setup();
    other[299_999] ^= 1;
    let longer = [setup(), vec![0]].concat();
    let announced = longer.clone();
    let cases: [(&str, Reply); 5] = [
        ("one byte differs", Box::new(move || body(other.clone()))),
        ("too long", Box::new(move || body(longer.clone()))),
        (
            "announced as longer",
            Box::new(move || {
                let length = Some(announced.len() as u64);
                body(announced.clone()).map(|answer| Answer { length, ..answer })
            }),
        ),
        (
            "a web page",
            Box::new(|| {
                body(b"<html>".to_vec()).map(|answer| Answer {
                    length: Some(6),
                    ..answer
                })
            }),
        ),
        ("gone", Box::new(|| status(404))),
    ];
    for (what, answer) in cases {
        let world = World::new();
        world.github.on(STORAGE, answer);
        assert!(world.download().unwrap_err().is_outdated(), "{what}");
        assert!(world.files().is_empty(), "{what}");
    }
}

#[test]
fn never_reads_more_than_announced() {
    let world = World::new();
    let delivered = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&delivered);
    // Endless, so the test would not end if the size did not stop it.
    world.github.on(STORAGE, move || {
        let count = Arc::clone(&count);
        let more = move || {
            count.fetch_add(1, Ordering::Relaxed);
            Ok(1000)
        };
        Ok(reply(200, Troubled(None, more)))
    });
    assert_eq!(world.download(), Err(UpdateError::WrongFile));
    thread::sleep(Duration::from_millis(50));
    // A few parts may be on their way when the limit is reached.
    assert!((300..310).contains(&delivered.load(Ordering::Relaxed)));
}

#[test]
fn a_download_that_ends_early_can_be_tried_again() {
    let world = World::new();
    let troubles: [fn() -> Result<Answer, WebError>; 4] = [
        || body(setup()[..1000].to_vec()),
        || {
            let broken = || Err(io::Error::other("reset"));
            Ok(reply(200, Troubled(Some(vec![1, 2, 3]), broken)))
        },
        || Err(WebError::NoConnection),
        || status(502),
    ];
    for trouble in troubles {
        world.github.on(STORAGE, trouble);
        assert!(!world.download().unwrap_err().is_outdated());
        assert!(world.files().is_empty());
    }
    world.github.on(STORAGE, || body(setup()));
    assert_eq!(world.download(), Ok(()));
    assert_eq!(world.files(), [NAME]);
}

#[test]
fn a_download_that_stalls_is_given_up() {
    let world = World::new();
    let service = service(&world.data, &world.github, Version(1, 1, 0));
    let service = service.with_patience(Duration::from_millis(200));
    world.github.on(STORAGE, || silent(&[1, 2, 3]));
    let error = download(&service, &world.update).unwrap_err();
    assert_eq!(error, UpdateError::Interrupted);
    assert!(world.files().is_empty());
}

#[test]
fn cancelling_leaves_nothing_behind() {
    let world = World::new();
    let cancellation = Arc::new(Cancellation::default());
    let to_cancel = Arc::clone(&cancellation);
    world.github.on(STORAGE, move || {
        let cancellation = Arc::clone(&to_cancel);
        let cancel = move || {
            cancellation.cancel();
            thread::sleep(Duration::from_secs(5));
            Ok(0)
        };
        Ok(reply(200, Troubled(Some(vec![1, 2, 3]), cancel)))
    });
    let start = Instant::now();
    let done = world
        .service
        .download(&world.update, &|_| {}, &cancellation);
    assert_eq!(done, Err(UpdateError::Cancelled));
    assert!(start.elapsed() < Duration::from_secs(4));
    assert!(world.files().is_empty());
}

#[test]
fn redirects_elsewhere_are_not_followed() {
    for address in [
        "https://example.com/NaRa-Setup-1.2.0.exe",
        "http://release-assets.githubusercontent.com/setup",
        "//example.com/setup",
    ] {
        let world = World::new();
        world
            .github
            .on(&address_of("1.2.0"), move || redirect(address));
        assert_eq!(world.download(), Err(UpdateError::NotGitHub));
        assert_eq!(world.github.asked(), [API, &address_of("1.2.0")]);
    }
}

#[test]
fn later_redirects_are_checked_too_and_do_not_go_on_for_ever() {
    let world = World::new();
    world
        .github
        .on(STORAGE, || redirect("https://example.com/x"));
    assert_eq!(world.download(), Err(UpdateError::NotGitHub));
    // The release, its file, the storage.
    assert_eq!(world.github.asked().len(), 3);

    world.github.requests.lock().unwrap().clear();
    // Relative, to itself.
    world.github.on(STORAGE, || redirect("/setup?token=1"));
    assert_eq!(world.download(), Err(UpdateError::NotGitHub));
    assert!((3..=10).contains(&world.github.asked().len()));
}

#[test]
fn a_place_that_cannot_be_written_to() {
    let world = World::new();
    fs::write(world.folder(), "a file where the folder should be").unwrap();
    assert_eq!(world.download(), Err(UpdateError::CannotSave));
}

// ---- Before the start ---------------------------------------------------------------------------

#[test]
fn the_checked_file_cannot_be_exchanged_while_it_is_open() {
    let world = World::new();
    world.download().unwrap();
    let file = world.setup_file();
    let open = open(&world, &world.update).unwrap();
    assert_eq!(open.path(), fs::canonicalize(&file).unwrap());
    assert!(fs::write(&file, "evil").is_err());
    assert!(fs::remove_file(&file).is_err());
    assert!(fs::rename(&file, file.with_extension("old")).is_err());
    let folder = world.folder();
    assert!(fs::rename(&folder, folder.with_extension("2")).is_err());
    assert_eq!(fs::read(&file).unwrap(), setup());
    drop(open);
    fs::remove_file(&file).unwrap();
}

#[test]
fn a_file_that_was_changed_or_taken_is_not_opened() {
    let world = World::new();
    world.check().unwrap();
    let open = || open(&world, &world.update).map(drop);
    assert_eq!(open(), Err(UpdateError::CannotOpen));
    let mut changed = setup();
    changed[5] ^= 1;
    world.put(NAME, changed);
    assert_eq!(open(), Err(UpdateError::ChangedHere));
    // Not held open afterwards.
    fs::remove_file(world.setup_file()).unwrap();
}

/// Whoever can write to the folder could lead it somewhere else between the check and the start.
#[cfg(windows)]
#[test]
fn the_checked_file_is_started_wherever_the_folder_leads() {
    let world = World::new();
    let (real, link) = (world.data.folder.join("real"), world.folder());
    let lead_to = |folder: &PathBuf| {
        let _ = fs::remove_dir(&link);
        fs::create_dir_all(folder).unwrap();
        let mklink = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&link, folder])
            .output();
        assert!(mklink.unwrap().status.success());
    };
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    lead_to(&real);
    world.download().unwrap();
    let setup_file = open(&world, &world.update).unwrap();
    let evil = world.data.folder.join("evil");
    lead_to(&evil);
    fs::write(evil.join(NAME), "evil").unwrap();
    assert_eq!(fs::read(world.setup_file()).unwrap(), b"evil");
    assert_eq!(fs::read(setup_file.path()).unwrap(), setup());
    drop(setup_file);
    fs::remove_dir(&link).unwrap();
}

#[test]
fn a_cancelled_download_never_says_that_it_is_done() {
    let world = World::new();
    world.download().unwrap();
    let cancelled = Cancellation::default();
    assert!(cancelled.cancel());
    assert!(!cancelled.cancel());
    let result = world.service.download(&world.update, &|_| {}, &cancelled);
    assert_eq!(result, Err(UpdateError::Cancelled));
    let opened = open_unless(&world, &world.update, &cancelled);
    assert_eq!(opened.unwrap_err(), UpdateError::Cancelled);
}

#[test]
fn a_second_download_can_be_cancelled_while_the_first_one_runs() {
    let world = World::new();
    world.github.on(STORAGE, || silent(&setup()[..10]));
    let first = Cancellation::default();
    thread::scope(|scope| {
        scope.spawn(|| world.service.download(&world.update, &|_| {}, &first));
        thread::sleep(Duration::from_millis(500));
        let second = Cancellation::default();
        second.cancel();
        let start = Instant::now();
        let result = world.service.download(&world.update, &|_| {}, &second);
        assert_eq!(result, Err(UpdateError::Cancelled));
        assert!(start.elapsed() < Duration::from_secs(2));
        first.cancel();
    });
}

#[test]
fn a_folder_with_the_name_of_a_setup_is_none() {
    let world = World::new();
    for name in ["NaRa-Setup-9.0.0.exe", "NaRa-Setup-1.0.0.exe"] {
        fs::create_dir_all(world.folder().join(name)).unwrap();
    }
    assert!(!world.service.has_newer_setup());
    world.service.remove_old_files();
    assert_eq!(world.files().len(), 2);
}

#[test]
fn old_files_go_and_everything_else_stays() {
    let world = World::new();
    world.service.remove_old_files(); // no folder yet
    assert!(!world.service.has_newer_setup());
    for name in [
        "NaRa-Setup-1.0.0.exe",
        "NEXUS-Setup-1.0.0.exe",
        "NaRa-Setup-1.1.0.exe",
        "NaRa-Setup-1.2.0.exe.part",
        "NaRa-Setup-x.exe",
        "NaRa-Setup-1.0.0.txt",
        "photo.exe",
    ] {
        world.put(name, "old");
    }
    assert!(!world.service.has_newer_setup());
    world.put(NAME, "old");
    world.put("release.json", "old");
    world.service.remove_old_files();
    assert_eq!(world.files(), ["NaRa-Setup-1.0.0.txt", NAME, "photo.exe"]);
    assert!(world.folder().join("release.json").exists());
    assert!(world.service.has_newer_setup());
}
