//! Which releases count, what their text becomes, and when to ask.

#![allow(clippy::unwrap_used)]

mod data;
mod github;

use data::{TestData, at};
use github::*;
use nara_core::Cancellation;
use nara_core::language::Language;
use nara_core::model::{Moment, Settings};
use nara_core::storage::SettingsService;
use nara_core::updates::*;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use time::macros::datetime;

fn parse(release: &Value, current: Version) -> Option<Update> {
    FEED.parse(release.to_string().as_bytes(), current).unwrap()
}

// ---- Releases -----------------------------------------------------------------------------------

#[test]
fn a_newer_release_is_an_update() {
    let release = with(release("1.2.0"), "body", json!("## New\n- One"));
    let update = parse(&release, Version(1, 1, 0)).unwrap();
    assert_eq!(update.version.to_string(), "1.2.0");
    assert_eq!(update.file_name, "NaRa-Setup-1.2.0.exe");
    assert_eq!(update.address.as_str(), address_of("1.2.0"));
    assert_eq!(update.size, 300_000);
    assert_eq!(update.sha256.len(), 64);
    assert_eq!(update.notes, "New\n• One");
}

#[test]
fn only_a_higher_version_counts() {
    for (current, released, is_update) in [
        ("1.1.0", "1.1.1", true),
        ("1.9.0", "1.10.0", true), // as numbers, not as text
        ("1.10.0", "1.9.0", false),
        ("1.1.0", "1.1.0", false),
        ("1.1.0", "1.0.9", false),
        ("1.1.0", "2.0.0", true),
    ] {
        let update = parse(&release(released), Version::parse(current).unwrap());
        assert_eq!(update.is_some(), is_update, "{current} {released}");
    }
}

#[test]
fn version_tags() {
    for (tag, version) in [
        ("v1.2.0", Some("1.2.0")),
        ("1.2.0", Some("1.2.0")),
        ("v1.2", None),
        ("v1.2.0.4", None),
        ("v1.2.0-beta", None),
        ("v1.2.0\n", None),
        ("v1.2.0/../..", None),
        ("v-1.2.0", None),
        ("v99999999999.0.0", None),
        ("nightly", None),
        ("v١.٢.٠", None),
        ("", None),
    ] {
        let parsed = Version::parse(tag).map(|v| v.to_string());
        assert_eq!(parsed.as_deref(), version, "{tag}");
    }
}

#[test]
fn releases_that_cannot_be_trusted_or_used_are_ignored() {
    let good = || release("1.2.0");
    for release in [
        with(good(), "draft", json!(true)),
        with(good(), "prerelease", json!(true)),
        with(good(), "tag_name", json!("latest")),
        with_asset(good(), "name", json!("NaRa-Setup-1.3.0.exe")),
        with_asset(good(), "digest", json!("")),
        with_asset(
            good(),
            "digest",
            json!("md5:d41d8cd98f00b204e9800998ecf8427e"),
        ),
        with_asset(good(), "digest", json!("sha256:abcd")),
        with_asset(good(), "digest", json!(5)),
        with_asset(good(), "size", json!(0)),
        with_asset(good(), "size", json!(-1)),
        with_asset(good(), "size", json!(1.5)),
        with_asset(good(), "size", json!("1")),
        with_asset(good(), "size", json!(LARGEST_SETUP + 1)),
        json!({ "tag_name": "v1.2.0" }),
        json!({ "tag_name": "v1.2.0", "assets": [1, null, "x"] }),
    ] {
        assert_eq!(parse(&release, Version(1, 1, 0)), None, "{release}");
    }
}

#[test]
fn downloads_come_from_this_repository_only() {
    for address in [
        "http://github.com/NaMohaaa/NEXUS/releases/download/v1.2.0/NaRa-Setup-1.2.0.exe",
        "https://github.com/Someone/NaRa/releases/download/v1.2.0/NaRa-Setup-1.2.0.exe",
        "https://github.com/NaMohaaa/NEXUS/releases/download/../../../../Someone/x/NaRa-Setup-1.2.0.exe",
        "https://github.com/NaMohaaa/NEXUS/releases/download/v1.0.0/NaRa-Setup-1.2.0.exe",
        "https://github.com.example.com/NaMohaaa/NEXUS/releases/download/v1.2.0/NaRa-Setup-1.2.0.exe",
        "https://github.com@example.com/NaMohaaa/NEXUS/releases/download/v1.2.0/NaRa-Setup-1.2.0.exe",
        "https://github.com:444/NaMohaaa/NEXUS/releases/download/v1.2.0/NaRa-Setup-1.2.0.exe",
        "file:///C:/NaRa-Setup-1.2.0.exe",
        "",
    ] {
        let release = with_asset(release("1.2.0"), "browser_download_url", json!(address));
        assert_eq!(parse(&release, Version(1, 1, 0)), None, "{address}");
    }
}

#[test]
fn what_is_no_release_at_all_is_an_error() {
    for answer in [
        "[]",
        "null",
        "{}",
        "{\"tag_name\":5}",
        "{\"tag_name\":\"\\ud800\"}", // half a character
        "<html>Sign in</html>",
        "",
    ] {
        let parsed = FEED.parse(answer.as_bytes(), Version(1, 1, 0));
        assert_eq!(parsed, Err(UpdateError::NotGitHub), "{answer}");
    }
}

// ---- Their text ---------------------------------------------------------------------------------

#[test]
fn a_whole_release_text_becomes_readable() {
    let source = "\
The **first** public version.

## Install

1. Download **NaRa-Setup-1.1.0.exe** below and run it.

### In detail
More about it.

## New since 1.0.0

- Finds `*.lnk` files, see [the guide](https://example.com/a_b_c)
  * Also _faster_
- [x] Follows contrast themes &amp; scaling

![Screenshot](https://example.com/x.png)
<!-- not for
the reader -->
## Is it the real file?

```
0123abcd
```";
    let expected = "The first public version.\n\nNew since 1.0.0\n\n• Finds *.lnk files, see the guide\n  • Also faster\n• Follows contrast themes & scaling";
    assert_eq!(notes_to_text(source), expected);
}

#[test]
fn pieces_of_a_release_text() {
    for (source, text) in [
        ("", ""),
        ("  \r\n ", ""),
        ("One\r\nTwo", "One\nTwo"),
        ("a\n\n\n\nb", "a\n\nb"),
        ("a\n---\nb", "a\n\nb"),
        ("### Title ###", "Title"),
        ("#hashtag", "#hashtag"),
        ("## INSTALL\nx\n# Rest\ny", "Rest\ny"),
        ("## Installing apps\nx", "Installing apps\nx"),
        (
            "some_file_name and 2 * 3 * 4",
            "some_file_name and 2 * 3 * 4",
        ),
        ("***very*** and __this__", "very and this"),
        ("<b>bold</b> a < b", "bold a < b"),
        ("x <!-- never closed", "x"),
        ("bell\u{7}", "bell"),
        ("**متصفح** جديد", "متصفح جديد"),
        (
            "&lt;b&gt; &#65;&#x42; &nothing; &amp",
            "<b> AB &nothing; &amp",
        ),
    ] {
        assert_eq!(notes_to_text(source), text, "{source}");
    }
}

#[test]
fn long_texts_end_somewhere() {
    let text = notes_to_text(&"- A line about something\n".repeat(5000));
    assert!((3000..=4100).contains(&text.chars().count()));
    assert!(text.ends_with('…'));
    let line = notes_to_text(&"x".repeat(100_000));
    assert!((3000..=4100).contains(&line.len()));
}

#[test]
fn strange_texts_do_not_keep_it_busy() {
    for piece in ["*", "[", "_a", "<a ", "# ", "- ", "**a ", "[a](", "<!--"] {
        let start = Instant::now();
        notes_to_text(&piece.repeat(50_000));
        assert!(start.elapsed() < Duration::from_secs(20), "{piece}");
    }
}

// ---- When to ask --------------------------------------------------------------------------------

type Reply = Box<dyn Fn() -> Result<Option<Update>, UpdateError> + Send + Sync>;

struct FakeSource {
    answer: Mutex<Reply>,
    known: Mutex<Option<Update>>,
    checks: AtomicUsize,
}

impl Source for FakeSource {
    fn current(&self) -> Version {
        Version(1, 1, 0)
    }
    fn load_known(&self) -> Option<Update> {
        self.known.lock().unwrap().clone()
    }
    fn forget_known(&self) {
        *self.known.lock().unwrap() = None;
    }
    fn check(&self, _: &Cancellation) -> Result<Option<Update>, UpdateError> {
        self.checks.fetch_add(1, Ordering::SeqCst);
        let answer = self.answer.lock().unwrap()()?;
        self.known.lock().unwrap().clone_from(&answer);
        Ok(answer)
    }
}

struct World {
    _data: TestData,
    now: Arc<Mutex<Moment>>,
    source: Arc<FakeSource>,
    settings: Arc<SettingsService>,
    monitor: Arc<Monitor>,
}

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;

fn found() -> Result<Option<Update>, UpdateError> {
    Ok(Some(update("1.2.0")))
}

impl World {
    fn new() -> Self {
        let data = TestData::new();
        let settings = Arc::new(data.settings());
        let now = Moment::local(datetime!(2026-12-25 14:05));
        let now = Arc::new(Mutex::new(now));
        let source = Arc::new(FakeSource {
            answer: Mutex::new(Box::new(|| Ok(None))),
            known: Mutex::default(),
            checks: AtomicUsize::new(0),
        });
        let monitor = monitor(&source, &settings, &now);
        Self {
            _data: data,
            now,
            source,
            settings,
            monitor,
        }
    }

    fn answer(
        &self,
        answer: impl Fn() -> Result<Option<Update>, UpdateError> + Send + Sync + 'static,
    ) {
        *self.source.answer.lock().unwrap() = Box::new(answer);
    }

    fn checks(&self) -> usize {
        self.source.checks.load(Ordering::SeqCst)
    }

    fn now(&self) -> Moment {
        *self.now.lock().unwrap()
    }

    fn later(&self, seconds: i64) {
        let wall = self.now().wall() + time::Duration::seconds(seconds);
        *self.now.lock().unwrap() = Moment::local(wall);
    }

    /// Lets the time pass the way the timer of the app sees it, and returns how often GitHub was asked meanwhile.
    fn pass(&self, seconds: i64) -> usize {
        let before = self.checks();
        let step = LOOK_EVERY.as_secs().cast_signed();
        for _ in 0..seconds / step {
            self.later(step);
            self.check_if_due();
        }
        self.checks() - before
    }

    fn check_if_due(&self) -> bool {
        self.monitor.check_if_due(&Cancellation::default())
    }

    fn check_now(&self) {
        self.monitor.check_now(&Cancellation::default());
    }

    fn status(&self) -> String {
        self.monitor.status(Language::English)
    }

    fn found(&self) -> Option<Update> {
        self.monitor.found().map(|u| (*u).clone())
    }

    fn watch(&self) -> Arc<Mutex<Vec<String>>> {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (to, monitor) = (Arc::clone(&seen), Arc::downgrade(&self.monitor));
        self.monitor.on_change(move || {
            let status = monitor.upgrade().unwrap().status(Language::English);
            to.lock().unwrap().push(status);
        });
        seen
    }
}

fn monitor(
    source: &Arc<FakeSource>,
    settings: &Arc<SettingsService>,
    now: &Arc<Mutex<Moment>>,
) -> Arc<Monitor> {
    let source = Arc::clone(source) as Arc<dyn Source>;
    let now = Arc::clone(now);
    let clock = Box::new(move || *now.lock().unwrap());
    Arc::new(Monitor::new(source, Arc::clone(settings), clock))
}

#[test]
fn asks_once_a_day() {
    let world = World::new();
    assert!(!world.check_if_due());
    assert_eq!(world.checks(), 1);
    assert_eq!(
        world.settings.current().last_update_check,
        Some(world.now())
    );
    assert_eq!(world.pass(DAY - HOUR / 2), 0);
    assert_eq!(world.pass(HOUR / 2), 1);
    assert_eq!(world.pass(7 * DAY), 7);

    // A restart does not count as a new day, and one look after a long sleep is enough.
    let again = monitor(&world.source, &world.settings, &world.now);
    let never = Cancellation::default();
    again.check_if_due(&never);
    assert_eq!(world.checks(), 9);
    world.later(40 * DAY);
    again.check_if_due(&never);
    again.check_if_due(&never);
    assert_eq!(world.checks(), 10);
}

#[test]
fn never_asks_by_itself_when_switched_off() {
    let world = World::new();
    world.settings.update(|s| s.update_check = false);
    assert_eq!(world.pass(3 * DAY), 0);
    world.check_now();
    assert_eq!(world.checks(), 1);
}

#[test]
fn switched_off_while_github_answers() {
    let world = World::new();
    let settings = Arc::clone(&world.settings);
    world.answer(move || {
        settings.update(|s| s.update_check = false);
        found()
    });
    assert!(!world.check_if_due());
    assert_eq!(world.found(), None);
    assert_eq!(world.source.load_known(), None);
}

#[test]
fn failures_are_silent_and_retried_with_growing_pauses() {
    let world = World::new();
    world.answer(|| Err(UpdateError::NoConnection));
    assert!(!world.check_if_due());
    assert_eq!(world.monitor.error(), None);
    assert_eq!(world.settings.current().last_update_check, None);
    assert_eq!(world.pass(HOUR), 1);
    assert_eq!(world.pass(HOUR * 3 / 2), 0);
    assert_eq!(world.pass(HOUR / 2), 1);
    assert_eq!(world.pass(DAY), 6);

    world.answer(found);
    assert_eq!(world.pass(6 * HOUR), 1);
    assert_eq!(world.found(), Some(update("1.2.0")));
}

#[test]
fn a_wrong_clock_does_not_stop_the_checks() {
    let world = World::new();
    let far = world.now().add_years(5);
    world.settings.update(|s| s.last_update_check = Some(far));
    world.check_if_due();
    assert_eq!(world.checks(), 1);

    world.answer(|| Err(UpdateError::NoConnection));
    let start = world.now();
    *world.now.lock().unwrap() = start.add_years(3);
    world.check_if_due();
    *world.now.lock().unwrap() = start.add_days(2);
    world.check_if_due();
    assert_eq!(world.checks(), 3);
}

#[test]
fn a_check_by_the_user_says_what_went_wrong() {
    let world = World::new();
    world.answer(|| Err(UpdateError::NoConnection));
    world.check_now();
    let expected = UpdateError::NoConnection.text(Language::English);
    assert_eq!(world.status(), expected);
    world.answer(|| Ok(None));
    world.check_now();
    assert_eq!(world.monitor.error(), None);
}

#[test]
fn a_check_that_panics_can_be_repeated() {
    let world = World::new();
    world.answer(|| panic!("broken"));
    let monitor = Arc::clone(&world.monitor);
    let check = move || monitor.check_now(&Cancellation::default());
    assert!(std::thread::spawn(check).join().is_err());
    assert!(!world.monitor.is_checking());
}

#[test]
fn a_failed_check_keeps_the_update_that_was_found() {
    let world = World::new();
    world.answer(found);
    world.check_now();
    world.answer(|| Err(UpdateError::NoConnection));
    world.later(DAY);
    assert!(!world.check_if_due());
    assert_eq!(world.found(), Some(update("1.2.0")));
}

#[test]
fn each_version_is_announced_once() {
    let world = World::new();
    assert!(world.monitor.take_announcement().is_none());
    world.answer(found);
    assert!(world.check_if_due());
    let announced = world.monitor.take_announcement().unwrap();
    assert_eq!(*announced, update("1.2.0"));
    assert!(world.monitor.take_announcement().is_none());

    let again = monitor(&world.source, &world.settings, &world.now);
    again.restore();
    assert_eq!(*again.found().unwrap(), update("1.2.0"));
    assert!(again.take_announcement().is_none());

    world.answer(|| Ok(Some(update("1.3.0"))));
    again.check_now(&Cancellation::default());
    assert_eq!(again.take_announcement().unwrap().version, Version(1, 3, 0));
}

#[test]
fn nara_cannot_be_used_without_an_update_that_was_found() {
    let world = World::new();
    assert!(world.monitor.required().is_none());
    world.answer(found);
    world.check_if_due();
    assert_eq!(*world.monitor.required().unwrap(), update("1.2.0"));

    // The next start knows it before it asks GitHub.
    let again = monitor(&world.source, &world.settings, &world.now);
    again.restore();
    assert_eq!(*again.required().unwrap(), update("1.2.0"));

    // It was withdrawn.
    world.answer(|| Ok(None));
    world.later(DAY);
    world.check_if_due();
    assert!(world.monitor.required().is_none());
}

#[test]
fn an_update_that_failed_locks_nobody_out() {
    let world = World::new();
    world.answer(found);
    world.check_if_due();
    let seen = world.watch();
    world.monitor.excuse();
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(world.monitor.required().is_none());
    assert!(world.found().is_some(), "it is still offered");

    // For a day, whatever is asked and answered meanwhile. After a wrong file NaRa forgets the update and soon finds it again.
    world.monitor.forget();
    assert!(world.pass(HOUR) > 0);
    assert_eq!(world.found(), Some(update("1.2.0")));
    assert!(world.monitor.required().is_none());
    world.later(DAY);
    assert!(world.monitor.required().is_some());

    // Another version may work.
    world.monitor.excuse();
    world.answer(|| Ok(Some(update("1.3.0"))));
    world.check_now();
    assert_eq!(*world.monitor.required().unwrap(), update("1.3.0"));

    // Without an update there is nothing to excuse.
    world.monitor.forget();
    world.monitor.excuse();
    world.check_now();
    assert!(world.monitor.required().is_some());
}

#[test]
fn whoever_switched_the_checks_off_decides_by_themselves() {
    let world = World::new();
    world.settings.update(|s| s.update_check = false);
    world.answer(found);
    world.check_now();
    assert!(world.found().is_some());
    assert!(world.monitor.required().is_none());
    world.settings.update(|s| s.update_check = true);
    assert!(world.monitor.required().is_some());
}

#[test]
fn after_the_switch_was_off_the_next_check_does_not_wait_a_day() {
    let world = World::new();
    world.answer(found);
    world.check_if_due();
    world.monitor.forget();
    assert!(world.check_if_due());
    assert_eq!(world.found(), Some(update("1.2.0")));
}

/// Otherwise "Check now" seems to do nothing while NaRa happens to ask by itself.
#[test]
fn an_automatic_check_is_visible_while_it_runs() {
    let world = World::new();
    let seen = world.watch();
    world.check_if_due();
    let expected = [
        "Asking GitHub…",
        "Version 1.1.0 is the newest. Checked today, 14:05.",
    ];
    assert_eq!(*seen.lock().unwrap(), expected);
}

#[test]
fn texts_for_the_settings_page() {
    let world = World::new();
    assert_eq!(world.status(), "This is version 1.1.0.");
    world.check_now();
    let newest = |when: &str| format!("Version 1.1.0 is the newest. Checked {when}, 14:05.");
    assert_eq!(world.status(), newest("today"));
    world.later(10 * HOUR);
    assert_eq!(world.status(), newest("yesterday"));
    world.later(3 * DAY);
    assert_eq!(world.status(), newest("25 December"));
    let arabic = world.monitor.status(Language::Arabic);
    assert!(arabic.contains("25 ديسمبر"), "{arabic}");
    world.answer(found);
    world.check_now();
    assert_eq!(world.status(), "Version 1.2.0 is ready.");
    world.monitor.forget();
    assert_eq!(world.found(), None);
    assert_eq!(world.source.load_known(), None);
    assert_eq!(world.status(), "This is version 1.1.0."); // not "the newest"
}

#[test]
fn only_a_version_can_have_been_announced() {
    let world = World::new();
    assert!(Settings::default().update_check);
    let announce = |text: &str| {
        let text = Some(text.to_owned());
        world.settings.update(|s| s.announced_update = text);
        world.settings.current().announced_update.clone()
    };
    assert_eq!(announce("1.2.0").as_deref(), Some("1.2.0"));
    assert_eq!(announce("nonsense"), None);
    assert!(at("2026-12-25T14:05:00Z") < world.now().add_days(2));
}
