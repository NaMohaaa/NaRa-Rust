//! Short messages: at the bottom of the window when it is open, next to the clock otherwise.

use crate::host::Host;
use crate::{tray, windows};
use nara_core::language::Value;
use nara_core::lock;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

type Work = Box<dyn FnOnce(&Arc<Host>) + Send>;

/// The page shows one at a time, and "Undo" of an older one is out of reach by then.
const KEPT: usize = 4;

#[derive(Default)]
pub struct Notices {
    waiting: Mutex<(u64, VecDeque<(u64, Work)>)>,
    /// What a click on the newest message next to the clock does.
    clicked: Mutex<Option<Work>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Info,
    Success,
    Error,
}

#[derive(Serialize)]
struct Notice<'a> {
    kind: Kind,
    text: &'a str,
    action: Option<(u64, &'a str)>,
}

impl Notices {
    fn keep(&self, work: Work) -> u64 {
        let (last, waiting) = &mut *lock(&self.waiting);
        *last += 1;
        waiting.push_back((*last, work));
        if waiting.len() > KEPT {
            waiting.pop_front();
        }
        *last
    }

    fn take(&self, id: u64) -> Option<Work> {
        let (_, waiting) = &mut *lock(&self.waiting);
        let at = waiting.iter().position(|(known, _)| *known == id)?;
        waiting.remove(at).map(|(_, work)| work)
    }
}

impl Host {
    pub fn inform(self: &Arc<Self>, text: String) {
        self.post(Kind::Info, &text, None);
    }

    pub fn succeed(self: &Arc<Self>, text: String) {
        self.post(Kind::Success, &text, None);
    }

    pub fn fail(self: &Arc<Self>, text: String) {
        self.post(Kind::Error, &text, None);
    }

    /// With a button.
    pub fn offer(
        self: &Arc<Self>,
        kind: Kind,
        text: &str,
        button: &str,
        work: impl FnOnce(&Arc<Self>) + Send + 'static,
    ) {
        self.post(kind, text, Some((button, Box::new(work))));
    }

    /// In the window that is just opening. It keeps the message until its page is there.
    pub fn announce(self: &Arc<Self>, kind: Kind, text: &str) {
        let action = None;
        self.tell("notice", Notice { kind, text, action });
    }

    /// While the window is closed only errors reach the user. The rest is not worth a disturbance.
    fn post(self: &Arc<Self>, kind: Kind, text: &str, action: Option<(&str, Work)>) {
        if windows::is_main_visible(self) {
            let action = action.map(|(button, work)| (self.notices.keep(work), button));
            self.tell("notice", Notice { kind, text, action });
        } else if kind == Kind::Error {
            self.notify("NaRa", text, windows::show_main);
        }
    }

    pub fn act_on_notice(self: &Arc<Self>, id: u64) {
        if let Some(work) = self.notices.take(id) {
            work(self);
        }
    }

    /// Next to the clock. Windows shows one at a time, so a click always belongs to the newest.
    pub fn notify(
        self: &Arc<Self>,
        title: &str,
        text: &str,
        clicked: impl FnOnce(&Arc<Self>) + Send + 'static,
    ) {
        *lock(&self.notices.clicked) = Some(Box::new(clicked));
        tray::show_message(self, title.to_owned(), text.to_owned());
    }

    pub fn on_message_clicked(self: &Arc<Self>) {
        match lock(&self.notices.clicked).take() {
            Some(work) => self.beside(work),
            None => windows::show_main(self),
        }
    }

    /// A text with one name in it.
    pub fn say(&self, english: &str, name: &str) -> String {
        self.language.fill(english, &[Value::Text(name)])
    }

    /// "Discord is hidden." for one, "3 apps are hidden." for more.
    pub fn say_of(&self, names: &[String], one: &str, many: &str) -> String {
        match names {
            [name] => self.say(one, name),
            _ => {
                let count = i64::try_from(names.len()).unwrap_or(i64::MAX);
                self.language.count(count, many, many, &[])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_works_once_and_only_the_newest_ones_do() {
        let notices = Notices::default();
        let ids: Vec<_> = (0..6).map(|_| notices.keep(Box::new(|_| {}))).collect();
        assert_eq!(ids, [1, 2, 3, 4, 5, 6]);
        assert!(notices.take(2).is_none());
        assert!(notices.take(3).is_some() && notices.take(6).is_some());
        assert!(notices.take(6).is_none());
    }
}
