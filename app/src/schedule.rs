//! Things to do later, all on one sleeping thread. Between two of them nothing runs.

use nara_core::{lock, log};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

type Work = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct State {
    waiting: HashMap<&'static str, (Instant, Work)>,
    is_closed: bool,
}

/// There is at most one plan of each name: a newer one replaces it.
#[derive(Clone, Default)]
pub struct Schedule(Arc<(Mutex<State>, Condvar)>);

impl Schedule {
    pub fn start() -> Self {
        let schedule = Self::default();
        let shared = Arc::clone(&schedule.0);
        thread::spawn(move || run(&shared));
        schedule
    }

    /// The work gets a thread of its own, so it may take as long as it likes.
    pub fn after(&self, name: &'static str, delay: Duration, work: impl FnOnce() + Send + 'static) {
        let mut state = lock(&self.0.0);
        if !state.is_closed {
            state
                .waiting
                .insert(name, (Instant::now() + delay, Box::new(work)));
            self.0.1.notify_one();
        }
    }

    pub fn cancel(&self, name: &'static str) {
        lock(&self.0.0).waiting.remove(name);
    }

    pub fn close(&self) {
        let mut state = lock(&self.0.0);
        state.is_closed = true;
        state.waiting.clear();
        self.0.1.notify_one();
    }
}

fn run((state, news): &(Mutex<State>, Condvar)) {
    let mut state = lock(state);
    while !state.is_closed {
        let next = state.waiting.iter().min_by_key(|(_, (when, _))| *when);
        let next = next.map(|(&name, &(when, _))| (name, when));
        let now = Instant::now();
        state = match next {
            None => news
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            Some((_, when)) if when > now => {
                let waited = news.wait_timeout(state, when - now);
                waited.unwrap_or_else(|poisoned| poisoned.into_inner()).0
            }
            Some((name, _)) => {
                if let Some((_, work)) = state.waiting.remove(name)
                    && let Err(error) = thread::Builder::new().name(name.into()).spawn(work)
                {
                    log::error(format_args!("{name}: {error}"));
                }
                state
            }
        };
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use std::sync::mpsc;

    #[test]
    fn the_newest_plan_of_a_name_counts_and_the_soonest_comes_first() {
        let schedule = Schedule::start();
        let (tell, told) = mpsc::channel();
        let say = |word: &'static str| {
            let tell = tell.clone();
            move || tell.send(word).unwrap()
        };
        schedule.after("a", Duration::from_secs(60), say("never"));
        schedule.after("b", Duration::from_millis(80), say("second"));
        schedule.after("a", Duration::from_millis(10), say("first"));
        schedule.after("c", Duration::from_millis(30), say("cancelled"));
        schedule.cancel("c");
        let patience = Duration::from_secs(5);
        assert_eq!(told.recv_timeout(patience).unwrap(), "first");
        assert_eq!(told.recv_timeout(patience).unwrap(), "second");
        schedule.close();
        schedule.after("d", Duration::ZERO, say("closed"));
        assert!(told.recv_timeout(Duration::from_millis(50)).is_err());
    }
}
