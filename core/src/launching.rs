//! What can go wrong when an app is started, in sentences that say what to do.

use crate::discovery::file_name;
use crate::language::{Language, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchError {
    /// The user said no at the question of Windows. Nothing to report.
    Cancelled,
    NoProgram,
    Missing(String),
    /// No longer in the Apps folder, or not yet.
    NotRegistered,
    NotAnAddress(String),
    /// Nothing opens addresses with this scheme.
    NoHandler(String),
    UnknownPlace(String),
    NoAppsFolder,
    Windows {
        code: u32,
        /// What the user wanted to open: a path, the name of an app or an address.
        subject: String,
        as_admin: bool,
        /// What Windows says about the code, in its own language.
        reason: Option<String>,
    },
}

impl LaunchError {
    /// From an error of Windows, as a plain number or as an HRESULT.
    pub fn windows(code: u32, subject: &str, as_admin: bool, reason: Option<String>) -> Self {
        // An HRESULT that carries a plain number.
        let is_wrapped = code >> 31 == 1 && (code >> 16) & 0x1FFF == 7;
        match if is_wrapped { code & 0xFFFF } else { code } {
            1223 | 0x8027_0000 | 0x8000_4004 => Self::Cancelled,
            2 | 3 => Self::Missing(subject.to_owned()),
            code => Self::Windows {
                code,
                subject: subject.to_owned(),
                as_admin,
                reason,
            },
        }
    }

    /// `None` when there is nothing to say.
    pub fn text(&self, language: Language) -> Option<String> {
        let with = |text: &str, value: &str| language.fill(text, &[Value::Text(value)]);
        Some(match self {
            Self::Cancelled => return None,
            Self::NoProgram => language.text("This entry has no program to start.").into(),
            Self::Missing(path) => language.fill(
                "The program this entry points to no longer exists: {0}",
                &[Value::Text(path)],
            ),
            Self::NotRegistered => language
                .text("This app is no longer installed, or Windows has not finished registering it.")
                .into(),
            Self::NotAnAddress(text) => language.fill(
                "\"{0}\" is not an address Windows can open.",
                &[Value::Text(text)],
            ),
            Self::NoHandler(scheme) => language.fill(
                "No installed app handles {0}: links. The program this entry belongs to may have been removed.",
                &[Value::Text(scheme)],
            ),
            Self::UnknownPlace(name) => {
                language.fill("NaRa does not know where {0} is stored.", &[Value::Text(name)])
            }
            Self::NoAppsFolder => language.text("Windows could not open the Apps folder.").into(),
            Self::Windows {
                code,
                subject,
                as_admin,
                reason,
            } => {
                let subject = subject.as_str();
                let name = match file_name(subject.trim_end_matches('\\')) {
                    "" => subject,
                    name => name,
                };
                match sentence(*code, *as_admin) {
                    Some((text, true)) => with(text, subject),
                    Some((text, false)) => with(text, name),
                    None => {
                        let start = language.fill("{0} did not start.", &[Value::Text(name)]);
                        let reason = match reason {
                            Some(reason) => {
                                language.fill("Windows says: {0}", &[Value::Text(reason)])
                            }
                            None => {
                                let code = if code >> 31 == 1 {
                                    format!("0x{code:08X}")
                                } else {
                                    code.to_string()
                                };
                                language.fill(
                                    "Windows gave no reason (code {0}).",
                                    &[Value::Text(&code)],
                                )
                            }
                        };
                        format!("{start} {reason}")
                    }
                }
            }
        })
    }
}

/// The sentence for a code, and whether it wants the whole path rather than the name.
#[rustfmt::skip]
fn sentence(code: u32, as_admin: bool) -> Option<(&'static str, bool)> {
    Some(match code {
        15 | 21 | 1005 | 1167 => ("The drive that holds {0} is not ready.", true),
        53 | 64 | 67 | 1203 | 1231 | 1232 => ("The network location of {0} cannot be reached right now.", true),
        5 => ("Windows blocked {0}: this account is not allowed to open it.", false),
        32 | 33 => ("{0} is in use by another program. Try again in a moment.", false),
        11 | 191..=193 => ("{0} is damaged or is not a program Windows can run.", false),
        216 => ("{0} was made for a different kind of PC, or is damaged.", false),
        225 | 226 => ("Windows blocked {0}: the virus protection reported it as harmful.", false),
        577 | 4551 => ("Windows blocked {0}: it is not signed by a publisher this PC trusts.", false),
        740 => ("{0} needs administrator rights. Use \"Run as administrator\".", false),
        1259 | 1260 => ("Windows blocked {0}: a policy on this PC does not allow it.", false),
        1392 | 1393 => ("{0} is damaged and cannot be read.", false),
        1155 if as_admin => ("{0} cannot be run as administrator.", false),
        1155..=1157 => ("No installed app can open {0}.", false),
        8 | 14 | 1455 => ("There is not enough free memory to start {0}.", false),
        14001 => ("{0} is missing a component it needs. Reinstalling it usually helps.", false),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn text(code: u32) -> Option<String> {
        LaunchError::windows(code, r"C:\x\app.exe", false, None).text(Language::English)
    }

    #[test]
    fn saying_no_to_uac_is_not_an_error() {
        for code in [1223, 0x8007_04C7, 0x8027_0000, 0x8000_4004] {
            assert_eq!(text(code), None);
        }
    }

    #[test]
    fn errors_read_like_sentences() {
        for (code, start) in [
            (5, "Windows blocked app.exe"),
            (0x8007_0005, "Windows blocked app.exe"),
            (225, "Windows blocked app.exe"),
            (1260, "Windows blocked app.exe"),
            (740, "app.exe needs administrator rights"),
            (1155, "No installed app can open app.exe"),
            (21, r"The drive that holds C:\x\app.exe is not ready."),
            (
                99999,
                "app.exe did not start. Windows gave no reason (code 99999).",
            ),
            (
                0x8BAD_F00D,
                "app.exe did not start. Windows gave no reason (code 0x8BADF00D).",
            ),
        ] {
            let text = text(code).unwrap();
            assert!(text.starts_with(start), "{text}");
        }
        let reason = Some("Because.".to_owned());
        let error = LaunchError::windows(99999, "steam://run/1", true, reason);
        let text = error.text(Language::English).unwrap();
        assert_eq!(text, "1 did not start. Windows says: Because.");
    }

    #[test]
    fn every_sentence_is_translated() {
        for code in 0..15000 {
            for as_admin in [false, true] {
                if let Some((english, _)) = sentence(code, as_admin) {
                    assert_ne!(Language::Arabic.text(english), english);
                }
            }
        }
    }
}
