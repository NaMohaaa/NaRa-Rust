use super::commands;
use crate::uninstalling::{self, Answer};

commands! {
    /// Asks first, and goes on from there by itself.
    fn uninstall(host, ids: Vec<String>, burn: bool) { uninstalling::start(host, &ids, burn); }

    fn uninstall_answer(host, answer: Answer) { host.burning.answer(answer); }
}
