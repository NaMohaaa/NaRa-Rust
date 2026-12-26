use super::{UninstallRecord, canonical};
use crate::chars::{self, is_blank, same_ignoring_case};
use crate::discovery::{file_name, file_name_without_extension};
use crate::pattern::Pattern;

/// An uninstall command taken apart into what the shell needs: a program and its arguments, or an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub target: String,
    pub arguments: Option<String>,
    pub is_address: bool,
}

/// With "/qn" it could not ask for permission, and would fail without a word.
const UNASKED: &str = " /passive /norestart";

type FileExists<'a> = &'a dyn Fn(&str) -> bool;

impl Command {
    pub fn new(target: impl Into<String>, arguments: Option<&str>) -> Self {
        Self {
            target: target.into(),
            arguments: arguments.map(String::from),
            is_address: false,
        }
    }

    pub fn address(target: impl Into<String>) -> Self {
        Self {
            target: target.into(),
            arguments: None,
            is_address: true,
        }
    }

    /// `None` when the text names no program that is there. A bare "MsiExec.exe" is taken from the system folder, and only from
    /// there.
    pub fn parse(text: &str, system_folder: &str, file_exists: FileExists) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() || text.contains(char::is_control) || is_too_long(text) {
            return None;
        }
        if ADDRESS.is_match(text) {
            let is_safe = LAUNCHER.is_match(text) && !text.contains([' ', '"']);
            return is_safe.then(|| Self::address(text));
        }
        let (program, arguments) = split(text, system_folder, file_exists)?;
        if same_ignoring_case(file_name_without_extension(&program), "msiexec") {
            product_code(arguments)?;
            // "/I" opens the page to change the app; "/X" removes it.
            let arguments = INSTALL_SWITCH.replace_first(arguments, "/X");
            let program = in_folder(system_folder, "msiexec.exe");
            return Some(Self::new(program, Some(&arguments)));
        }
        let arguments = (!arguments.is_empty()).then_some(arguments);
        Some(Self::new(program, arguments))
    }

    /// The same command, told not to ask, if the app has a way for that; otherwise the visible one. Windows can still ask for
    /// permission, and nothing restarts the PC.
    pub fn quiet(
        &self,
        record: &UninstallRecord,
        system_folder: &str,
        file_exists: FileExists,
    ) -> Self {
        let with = |command: &Self, arguments: String| Self {
            arguments: Some(arguments),
            ..command.clone()
        };
        let arguments_of = |command: &Self| command.arguments.clone().unwrap_or_default();
        if self.is_windows_installer() {
            return with(self, arguments_of(self) + UNASKED);
        }
        let quiet = record.quiet_uninstall_string.as_deref();
        let quiet = quiet.and_then(|text| Self::parse(text, system_folder, file_exists));
        let Some(quiet) = quiet.filter(|command| !command.is_address) else {
            return self.clone();
        };
        let arguments = arguments_of(&quiet);
        if quiet.is_windows_installer() {
            let code = product_code(&arguments).unwrap_or_default();
            return with(&quiet, format!("/X{code}{UNASKED}"));
        }
        // Inno Setup restarts Windows in the end when it wants to and was told to be very silent.
        let is_inno = chars::ends_ignoring_case(record.key_name(), "_is1");
        if is_inno && !chars::contains_ignoring_case(&arguments, "/NORESTART") {
            let arguments = format!("{arguments} /NORESTART");
            return with(&quiet, arguments.trim().to_owned());
        }
        quiet
    }

    pub fn is_windows_installer(&self) -> bool {
        !self.is_address && same_ignoring_case(file_name(&self.target), "msiexec.exe")
    }
}

/// The product a Windows Installer command is about.
pub fn product_code(text: &str) -> Option<String> {
    PRODUCT_CODE.find(text).map(str::to_ascii_uppercase)
}

/// The program a command starts, whether or not it exists. `None` for bare names and addresses.
pub fn program_of(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || is_too_long(text) || ADDRESS.is_match(text) {
        return None;
    }
    let program = match quoted(text) {
        Some((program, _)) => program?,
        None => PROGRAM_END
            .first_place(text)
            .map_or(text, |place| &text[..place.end]),
    };
    canonical(program)
}

/// Windows starts nothing longer, and any program can write a record that is.
fn is_too_long(text: &str) -> bool {
    chars::length(text) > 32_767
}

/// What stands between the quotes at the beginning, and what comes after them. The inner `None`: there is no second quote, or
/// nothing before it.
fn quoted(text: &str) -> Option<(Option<&str>, &str)> {
    let rest = text.strip_prefix('"')?;
    Some(match rest.split_once('"') {
        Some((program, after)) if !program.is_empty() => (Some(program), after),
        _ => (None, ""),
    })
}

fn split<'a>(
    text: &'a str,
    system_folder: &str,
    file_exists: FileExists,
) -> Option<(String, &'a str)> {
    let locate = |program| locate(program, system_folder, file_exists);
    if let Some((program, after)) = quoted(text) {
        return Some((locate(program?)?, after.trim()));
    }
    // "C:\Program Files\App\uninstall.exe /S": without quotes, only the disk can tell where the path ends.
    for candidate in boundaries(text) {
        if let Some(found) = locate(candidate) {
            return Some((found, text[candidate.len()..].trim()));
        }
    }
    let word = text.split(' ').next().filter(|word| !word.contains('\\'))?;
    Some((locate(word)?, text[word.len()..].trim()))
}

fn boundaries(text: &str) -> impl Iterator<Item = &str> {
    PROGRAM_END
        .places(text)
        .into_iter()
        .map(|place| &text[..place.end])
}

fn locate(program: &str, system_folder: &str, file_exists: FileExists) -> Option<String> {
    // A bare name would be searched for in folders anyone can write to. Windows' own programs are the only ones registered like that.
    let path = if program.contains(['\\', '/']) {
        canonical(program)
    } else {
        let has_extension = program
            .rfind('.')
            .is_some_and(|dot| dot + 1 < program.len());
        let ending = if has_extension { "" } else { ".exe" };
        canonical(&in_folder(system_folder, &format!("{program}{ending}")))
    };
    path.filter(|path| file_exists(path))
}

fn in_folder(folder: &str, name: &str) -> String {
    format!("{}\\{name}", folder.trim_end_matches('\\'))
}

/// Kept here for the rules that only have a record.
pub(super) fn is_same(a: Option<&str>, b: Option<&str>) -> bool {
    !is_blank(a)
        && a.zip(b)
            .is_some_and(|(a, b)| same_ignoring_case(a.trim(), b.trim()))
}

static ADDRESS: Pattern = Pattern::new(&[r"^[a-z][a-z0-9+.\-]+://\S"]);
/// Programs that install games and other apps, and take them away again. Windows opens `file:`, `search-ms:` and others as well, but
/// they lead to a program that was not checked, or to somebody's server.
static LAUNCHER: Pattern = Pattern::new(&[
    r"^(?:steam|com\.epicgames\.launcher|uplay|ubisoft|origin2?|link2ea|battlenet|blizzard|goggalaxy|amazon-games|itch|itchio|",
    r"heroic|legendary|playnite|rockstar|riotclient|roblox|roblox-player|minecraft|xbox|ms-xbl-[a-z0-9]+|oculus|itunes|bethesdanet|",
    r"wargaming|gaijin|nxl|gamejolt|humble)://",
]);
static PROGRAM_END: Pattern = Pattern::new(&[r"\.(?:exe|com|bat|cmd)(?=\s|$)"]);
static PRODUCT_CODE: Pattern = Pattern::new(&[r"\{[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\}"]);
static INSTALL_SWITCH: Pattern = Pattern::new(&[r"[/-]i(?=\s*\{)"]);

#[cfg(test)]
pub const PATTERNS: &[&Pattern] = &[
    &ADDRESS,
    &LAUNCHER,
    &PROGRAM_END,
    &PRODUCT_CODE,
    &INSTALL_SWITCH,
];
