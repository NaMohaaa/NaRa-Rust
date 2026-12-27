//! What the command line asks for.

use nara_core::{chars, packs};
use std::path::{Path, absolute};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Windows starts NaRa at sign-in.
    pub autostart: bool,
    pub minimized: bool,
    pub search: bool,
    pub settings: bool,
    pub rescan: bool,
    pub quit: bool,
    /// The setup has just replaced NaRa, or tried to.
    pub updated: bool,
    /// Full path of a pack to look at.
    pub pack: Option<String>,
}

impl Options {
    /// Unknown arguments are ignored. Paths are relative to `folder`, where the caller is.
    pub fn parse<S: AsRef<str>>(arguments: impl IntoIterator<Item = S>, folder: &Path) -> Self {
        let mut options = Self::default();
        for argument in arguments {
            let argument = argument.as_ref();
            match chars::lower(argument.trim_start_matches(['-', '/'])).as_str() {
                "autostart" => options.autostart = true,
                "minimized" => options.minimized = true,
                "search" => options.search = true,
                "settings" => options.settings = true,
                "rescan" => options.rescan = true,
                "quit" => options.quit = true,
                "updated" => options.updated = true,
                _ if packs::is_pack(argument) => {
                    options.pack = absolute(folder.join(argument))
                        .ok()
                        .and_then(|path| path.into_os_string().into_string().ok());
                }
                _ => {}
            }
        }
        options
    }

    /// Somebody who opens a pack wants to see it.
    pub fn starts_hidden(&self, start_minimized: bool, is_desktop: bool) -> bool {
        self.pack.is_none() && (self.minimized || self.autostart && start_minimized && !is_desktop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Options {
        Options::parse(arguments, Path::new(r"C:\Here"))
    }

    #[test]
    fn dashes_slashes_and_case_do_not_matter() {
        for text in ["search", "--search", "/SEARCH", "---Search"] {
            assert!(parse(&[text]).search, "{text}");
        }
        let all = parse(&[
            "--autostart",
            "--minimized",
            "--settings",
            "--rescan",
            "--quit",
            "--updated",
        ]);
        assert!(all.autostart && all.minimized && all.settings);
        assert!(all.rescan && all.quit && all.updated);
        assert_eq!(parse(&["--unknown", "notes.txt", ""]), Options::default());
    }

    #[test]
    fn a_pack_is_found_from_where_the_caller_is_and_the_last_one_wins() {
        let pack = |arguments: &[&str]| parse(arguments).pack;
        assert_eq!(
            pack(&["Games.NaRaPack"]).as_deref(),
            Some(r"C:\Here\Games.NaRaPack")
        );
        assert_eq!(
            pack(&[r"D:\a.narapack", r"D:\b.narapack"]).as_deref(),
            Some(r"D:\b.narapack")
        );
    }

    #[test]
    fn it_starts_hidden_only_when_nobody_wants_to_see_it() {
        assert!(!parse(&[]).starts_hidden(true, false));
        assert!(parse(&["--minimized"]).starts_hidden(false, true));
        assert!(parse(&["--autostart"]).starts_hidden(true, false));
        assert!(!parse(&["--autostart"]).starts_hidden(false, false));
        assert!(!parse(&["--autostart"]).starts_hidden(true, true));
        assert!(!parse(&["--minimized", r"D:\a.narapack"]).starts_hidden(true, false));
    }
}
