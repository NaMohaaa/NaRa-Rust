use super::{Update, UpdateError, Version};
use crate::language::{Language, Value};
use crate::log;
use crate::model::{Clock, Moment};
use crate::storage::SettingsService;
use crate::sync::{Cancellation, Listeners, lock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Not during the start: that belongs to the user.
pub const FIRST_LOOK: Duration = Duration::from_mins(3);
/// How often to see whether a check is due. Short, because a timer of a day would lose count while the PC sleeps.
pub const LOOK_EVERY: Duration = Duration::from_mins(30);

const HOUR: i64 = 3600;
const CHECK_EVERY: i64 = 24 * HOUR;
const LONGEST_PAUSE: i64 = 4 * HOUR;

/// Asks for new versions.
pub trait Source: Send + Sync {
    /// The version that runs.
    fn current(&self) -> Version;

    /// What an earlier check found, without going online. `None` when that is not newer than this version.
    fn load_known(&self) -> Option<Update>;

    fn forget_known(&self);

    /// `None` when there is nothing newer.
    fn check(&self, cancellation: &Cancellation) -> Result<Option<Update>, UpdateError>;
}

#[derive(Default)]
struct State {
    found: Option<Arc<Update>>,
    /// Why the last check that the user asked for failed. The automatic one fails silently.
    error: Option<UpdateError>,
    /// When the last check failed, and how many seconds to wait after that.
    failed: Option<(Moment, i64)>,
    /// The version that could not be installed, and when. For a day NaRa can be used without it, or until its next start.
    excused: Option<(Version, Moment)>,
}

/// Knows whether an update is waiting and when to ask again. Listeners are called on whichever thread did the work.
pub struct Monitor {
    source: Arc<dyn Source>,
    settings: Arc<SettingsService>,
    clock: Clock,
    state: Mutex<State>,
    is_checking: AtomicBool,
    listeners: Listeners<()>,
}

/// Ends the check whatever happens in it.
struct Checking<'a>(&'a Monitor);

impl Drop for Checking<'_> {
    fn drop(&mut self) {
        self.0.is_checking.store(false, Ordering::Release);
        self.0.tell();
    }
}

impl Monitor {
    pub fn new(source: Arc<dyn Source>, settings: Arc<SettingsService>, clock: Clock) -> Self {
        Self {
            source,
            settings,
            clock,
            state: Mutex::default(),
            is_checking: AtomicBool::new(false),
            listeners: Listeners::new("updates"),
        }
    }

    pub fn on_change(&self, listener: impl Fn() + Send + Sync + 'static) {
        self.listeners.add(move |_| listener());
    }

    pub fn found(&self) -> Option<Arc<Update>> {
        lock(&self.state).found.clone()
    }

    /// The update that NaRa cannot be used without. None for whoever has switched the checks off: they decide by themselves.
    pub fn required(&self) -> Option<Arc<Update>> {
        if !self.settings.current().update_check {
            return None;
        }
        let now = (self.clock)();
        let state = lock(&self.state);
        let found = state.found.as_ref()?;
        let is_excused = state.excused.is_some_and(|(version, at)| {
            version == found.version && (now - at).abs().whole_seconds() < CHECK_EVERY
        });
        (!is_excused).then(|| Arc::clone(found))
    }

    /// Lets the user go on without the update. Only after it has failed: nobody may be locked out by a missing connection, a full
    /// drive or a virus scanner.
    pub fn excuse(&self) {
        let now = (self.clock)();
        {
            let mut state = lock(&self.state);
            let Some(version) = state.found.as_ref().map(|found| found.version) else {
                return;
            };
            state.excused = Some((version, now));
        }
        self.tell();
    }

    pub fn error(&self) -> Option<UpdateError> {
        lock(&self.state).error
    }

    pub fn is_checking(&self) -> bool {
        self.is_checking.load(Ordering::Acquire)
    }

    fn tell(&self) {
        self.listeners.tell(Arc::default);
    }

    /// Picks up what an earlier session found.
    pub fn restore(&self) {
        if self.found().is_some() {
            return;
        }
        if let Some(known) = self.source.load_known() {
            lock(&self.state).found = Some(Arc::new(known));
            self.tell();
        }
    }

    /// With the time of the check: "1.1.0 is the newest" would not be true, and the next check should not wait a day.
    pub fn forget(&self) {
        self.source.forget_known();
        {
            let mut state = lock(&self.state);
            state.error = None;
            state.found = None;
        }
        self.settings.update(|s| s.last_update_check = None);
        self.tell();
    }

    /// Call it now and then. Asks GitHub if a day has passed, and says whether that found an update.
    pub fn check_if_due(&self, cancellation: &Cancellation) -> bool {
        self.is_due() && self.check(false, cancellation)
    }

    pub fn check_now(&self, cancellation: &Cancellation) {
        self.check(true, cancellation);
    }

    /// The update that has not been announced yet, once. After that every start of NaRa stays quiet about it.
    pub fn take_announcement(&self) -> Option<Arc<Update>> {
        let update = self.found()?;
        let version = update.version.to_string();
        if self.settings.current().announced_update.as_ref() == Some(&version) {
            return None;
        }
        self.settings.update(|s| s.announced_update = Some(version));
        Some(update)
    }

    /// One line for the settings page.
    pub fn status(&self, language: Language) -> String {
        if self.is_checking() {
            return language.text("Asking GitHub…").to_owned();
        }
        if let Some(error) = self.error() {
            return error.text(language);
        }
        if let Some(found) = self.found() {
            let version = found.version.to_string();
            return language.fill("Version {0} is ready.", &[Value::Text(&version)]);
        }
        let version = self.source.current().to_string();
        let version = Value::Text(&version);
        let Some(last) = self.settings.current().last_update_check else {
            return language.fill("This is version {0}.", &[version]);
        };
        let wall = last.on_this_pc().wall();
        let time = format!("{:02}:{:02}", wall.hour(), wall.minute());
        let time = Value::Text(&time);
        let today = (self.clock)().day();
        if wall.date() == today {
            return language.fill(
                "Version {0} is the newest. Checked today, {1}.",
                &[version, time],
            );
        }
        if Some(wall.date()) == today.previous_day() {
            return language.fill(
                "Version {0} is the newest. Checked yesterday, {1}.",
                &[version, time],
            );
        }
        let date = language.day_and_month(wall.date());
        language.fill(
            "Version {0} is the newest. Checked {1}, {2}.",
            &[version, Value::Text(&date), time],
        )
    }

    fn is_due(&self) -> bool {
        let settings = self.settings.current();
        // The distance in either direction, so a clock that was wrong for a while cannot stop the checks for years.
        let now = (self.clock)();
        let is_past = |time, seconds| (now - time).abs().whole_seconds() >= seconds;
        settings.update_check
            && settings
                .last_update_check
                .is_none_or(|last| is_past(last, CHECK_EVERY))
            && lock(&self.state)
                .failed
                .is_none_or(|(at, pause)| is_past(at, pause))
    }

    fn check(&self, by_user: bool, cancellation: &Cancellation) -> bool {
        if self.is_checking.swap(true, Ordering::AcqRel) {
            return false;
        }
        let _checking = Checking(self);
        if by_user {
            lock(&self.state).error = None;
        }
        self.tell();
        match self.source.check(cancellation) {
            Ok(update) => {
                // Switched off while GitHub was answering.
                if !by_user && !self.settings.current().update_check {
                    self.source.forget_known();
                    return false;
                }
                let name = update.as_ref().map(|u| u.version.to_string());
                {
                    let mut state = lock(&self.state);
                    *state = State {
                        found: update.map(Arc::new),
                        excused: state.excused,
                        ..State::default()
                    };
                }
                let now = (self.clock)();
                self.settings.update(|s| s.last_update_check = Some(now));
                let news = name.as_deref().unwrap_or("nothing newer");
                log::info(format_args!("Update check: {news}"));
                name.is_some()
            }
            Err(UpdateError::Cancelled) => false,
            Err(error) => {
                let mut state = lock(&self.state);
                // An hour, two, four: soon enough for a laptop that was offline, and never a burden for GitHub.
                let pause = state.failed.map_or(HOUR, |(_, pause)| pause * 2);
                state.failed = Some(((self.clock)(), pause.min(LONGEST_PAUSE)));
                if by_user {
                    state.error = Some(error);
                }
                log::warn(format_args!("Update check: {error:?}"));
                false
            }
        }
    }
}
