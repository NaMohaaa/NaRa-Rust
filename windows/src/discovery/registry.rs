use super::listing::{is_file, is_folder};
use super::program_files::inspect;
use super::scanner::{THOROUGH, list};
use super::{Found, State, go_on};
use crate::system::{Hive, Key, as_path, parent};
use nara_core::Cancellation;
use nara_core::catalog::{AppSource, ScanOptions};
use nara_core::chars::{ends_ignoring_case, same_ignoring_case, starts_ignoring_case};
use nara_core::discovery::{
    Digest, ExeFacts, NameKey, PROGRAM_FILES_THRESHOLD, clean_publisher, exe_keys, file_name,
    file_stem, fold, install_root, install_root_of_folder, is_never_an_app, is_windows_path, score,
    web_app_id,
};
use nara_core::model::{AppCandidate, LaunchKind, LaunchSpec, Moment, Source};
use nara_core::pattern::Pattern;
use time::macros::format_description;
use time::{Date, Time};

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

/// The keys behind "Installed apps".
pub const UNINSTALL_KEYS: [(Hive, &str); 3] = [
    (Hive::LocalMachine, UNINSTALL),
    (Hive::LocalMachine, UNINSTALL_32),
    (Hive::CurrentUser, UNINSTALL),
];

/// The list of installed programs. Mostly it adds publisher, version and date to what others find. It makes an entry of its own only
/// when it leads to a program that is clearly the app.
pub struct Registry;

/// Every record that can be opened, with its name.
fn records() -> impl Iterator<Item = (Key, String)> {
    let keys = UNINSTALL_KEYS.into_iter();
    let keys = keys.filter_map(|(hive, path)| Key::open(hive, path));
    keys.flat_map(|key| {
        let names = key.sub_key_names().into_iter();
        names.filter_map(move |name| Some((key.sub_key(&name)?, name)))
    })
}

impl AppSource for Registry {
    fn kind(&self) -> Source {
        Source::Registry
    }

    fn fingerprint(&self, _: &ScanOptions, cancellation: &Cancellation) -> State {
        let mut digest = Digest::default();
        for (key, name) in records() {
            go_on(cancellation)?;
            digest = digest
                .text(Some(&name))
                .number(key.last_write().cast_signed());
            // The registry does not change when the program itself turns up later or is deleted by hand.
            if let (Some(icon), _) = icon_file(key.text("DisplayIcon").as_deref()) {
                digest = digest.number(is_file(&icon).into());
            }
        }
        Ok(Some(digest.finish()))
    }

    fn scan(&self, _: &ScanOptions, cancellation: &Cancellation) -> Found {
        let mut found = Vec::new();
        for (key, name) in records() {
            go_on(cancellation)?;
            if let Some(record) = Record::read(&key, &name) {
                found.push(record.into_candidate(cancellation)?);
            }
        }
        Ok(found)
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Record {
    pub(super) key: String,
    pub(super) name: String,
    pub(super) publisher: Option<String>,
    pub(super) version: Option<String>,
    pub(super) location: Option<String>,
    pub(super) icon: Option<String>,
    pub(super) icon_index: i32,
    pub(super) uninstall: Option<String>,
    pub(super) installed_at: Option<Moment>,
    pub(super) is_hidden: bool,
}

impl Record {
    fn read(key: &Key, key_name: &str) -> Option<Self> {
        // Games come from Steam's own files, which also know what is only half downloaded.
        if starts_ignoring_case(key_name, "Steam App ") {
            return None;
        }
        let name = key.text("DisplayName")?;
        // An update of something else.
        if key.text("ParentKeyName").is_some() || key.text("ReleaseType").is_some() {
            return None;
        }
        let (icon, icon_index) = icon_file(key.text("DisplayIcon").as_deref());
        let is_hidden = key.number("SystemComponent").is_some_and(|n| n != 0);
        let location = key.text("InstallLocation").and_then(|l| as_path(&l));
        let location = location.map(|l| l.trim_end_matches('\\').to_owned());
        let location = location.filter(|l| l.chars().count() > 3);
        if is_hidden && location.is_none() && icon.is_none() {
            return None;
        }
        Some(Self {
            key: key.path().to_owned(),
            name,
            publisher: clean_publisher(key.text("Publisher").as_deref()),
            version: key.text("DisplayVersion"),
            location,
            icon,
            icon_index,
            uninstall: key.text("UninstallString"),
            installed_at: key.text("InstallDate").and_then(|d| date(&d)),
            is_hidden,
        })
    }

    pub(super) fn into_candidate(
        self,
        cancellation: &Cancellation,
    ) -> Result<AppCandidate, String> {
        let icon = self.icon.as_deref();
        let program = icon.filter(|icon| ends_ignoring_case(icon, ".exe"));
        let folder = self.location.clone();
        let folder = folder.or_else(|| self.folder_of_uninstaller());
        let main = if self.is_hidden || PLUMBING.is_match(&self.name) {
            None
        } else {
            self.find_program(program, folder.as_deref(), cancellation)?
        };
        let web_app = web_app_id(self.uninstall.as_deref());
        let candidate = AppCandidate {
            origin_path: Some(self.key),
            // Even without an entry of its own this connects the record with the shortcut that starts the same file.
            target_path: program.map(String::from),
            arguments: web_app.map(|id| format!("--app-id={id}")),
            publisher: self.publisher,
            version: self.version,
            install_location: folder,
            icon_index: self.icon_index,
            installed_at: self.installed_at,
            uninstall_key: uninstall_key(self.uninstall.as_deref()),
            enrich_only: main.is_none(),
            icon_path: self.icon,
            ..AppCandidate::new(Source::Registry, self.name)
        };
        let Some(main) = main else {
            return Ok(candidate);
        };
        let working_directory = parent(&main.path);
        Ok(AppCandidate {
            launch: Some(LaunchSpec {
                working_directory: working_directory.clone(),
                ..LaunchSpec::new(LaunchKind::ShellItem, &main.path)
            }),
            working_directory,
            publisher: candidate.publisher.or(main.company_name),
            description: main.file_description,
            target_path: Some(main.path),
            ..candidate
        })
    }

    /// The program of the app, if the record leaves no doubt which one that is.
    fn find_program(
        &self,
        icon: Option<&str>,
        folder: Option<&str>,
        cancellation: &Cancellation,
    ) -> Result<Option<ExeFacts>, String> {
        let uninstall = self.uninstall.as_deref();
        if web_app_id(uninstall).is_some() {
            return Ok(None);
        }
        // "Desinstalar.exe" is easy and "fmclean.exe" is not, but what Windows starts to remove an app is no app. With arguments it
        // can well be: "Foo.exe /uninstall".
        let key = uninstall_key(uninstall);
        let own_name = NameKey::of(&self.name).base;
        let is_uninstaller = |path: &str| {
            key.as_ref() == exe_keys(path, None).first() && fold(file_stem(path)) != own_name
        };
        let own_folder = folder.map(|f| file_name(f).to_owned());
        let names: Vec<_> = own_folder.into_iter().chain([self.name.clone()]).collect();
        let icon = icon.filter(|icon| {
            !is_uninstaller(icon) && !is_windows_path(icon) && !SHARED_FOLDER.is_match(icon)
        });
        let facts = icon.and_then(inspect);
        if let Some(facts) = facts.filter(|facts| score(facts, &names).is_some()) {
            return Ok(Some(facts));
        }
        let folder = folder.filter(|folder| {
            install_root_of_folder(folder).is_some()
                && !is_windows_path(&format!(r"{folder}\"))
                && is_folder(folder)
        });
        let Some(folder) = folder else {
            return Ok(None);
        };
        let programs = list(folder, THOROUGH, cancellation)?.into_iter();
        let mut programs = programs
            .filter(|p| !is_never_an_app(file_name(&p.path)) && !is_uninstaller(&p.path))
            .filter_map(|p| {
                let folders = [p.folders.to_vec(), vec![self.name.clone()]].concat();
                let facts = inspect(&p.path)?;
                (score(&facts, &folders)? >= PROGRAM_FILES_THRESHOLD).then_some(facts)
            });
        let first = programs.next();
        Ok(first.filter(|_| programs.next().is_none()))
    }

    /// Many installers name no folder, but put their uninstaller beside the program.
    fn folder_of_uninstaller(&self) -> Option<String> {
        let uninstaller = self.uninstall.as_deref().and_then(program_of);
        let files = [self.icon.clone(), uninstaller];
        files.into_iter().flatten().find_map(|file| {
            let is_shared = is_windows_path(&file)
                || install_root(&file).is_none()
                || SHARED_FOLDER.is_match(&file);
            (!is_shared).then(|| parent(&file)).flatten()
        })
    }
}

/// The program and arguments that remove an app, in the form of the key of a program.
fn uninstall_key(command: Option<&str>) -> Option<String> {
    let command = command?.trim();
    let (program, arguments) = split(command)?;
    // Qt's tool also adds and updates parts, and developers look for it.
    let is_tool = same_ignoring_case(file_name(&program), "maintenancetool.exe");
    if is_windows_path(&program) || is_tool {
        return None;
    }
    exe_keys(&program, Some(arguments)).into_iter().next()
}

/// The program of an uninstall command, whether or not it is there.
pub fn program_of(command: &str) -> Option<String> {
    split(command.trim()).map(|(program, _)| program)
}

/// The program of a command, and what stands behind it.
pub fn split(command: &str) -> Option<(String, &str)> {
    if let Some(rest) = command.strip_prefix('"') {
        let (program, arguments) = rest.split_once('"')?;
        return Some((as_path(program)?, arguments));
    }
    let end = EXE.first_place(command)?.end;
    let (program, arguments) = command.split_at(end);
    Some((as_path(program).filter(|_| end > 4)?, arguments))
}

/// Takes `C:\App\app.exe,0` apart. Copes with quotes, slashes and negative numbers.
pub fn icon_file(value: Option<&str>) -> (Option<String>, i32) {
    let text = value.unwrap_or("").trim();
    let numbered = text.rsplit_once(',').filter(|(path, _)| path.len() > 2);
    let numbered = numbered.and_then(|(path, number)| Some((path, parse_number(number)?)));
    let (path, index) = numbered.unwrap_or((text, 0));
    match as_path(path) {
        Some(path) => (Some(path), index),
        None => (None, 0),
    }
}

/// Spaces in front are fine, behind it they are not.
pub fn parse_number(text: &str) -> Option<i32> {
    text.trim_start().parse().ok()
}

/// `20240131`, at the beginning of that day.
fn date(text: &str) -> Option<Moment> {
    let is_plain = text.len() == 8 && text.bytes().all(|b| b.is_ascii_digit());
    let format = format_description!("[year][month][day]");
    let date = Date::parse(text, format).ok().filter(|_| is_plain)?;
    (date.year() > 1995).then(|| Moment::local(date.with_time(Time::MIDNIGHT)))
}

static EXE: Pattern = Pattern::new(&[r"\.exe"]);
static PLUMBING: Pattern = Pattern::new(&[
    r"\b(?:redistributables?|runtime|sdk|drivers?|hotfix|update for|service pack|language pack|targeting pack|host fx|\.net host|",
    r"webview2?|click-to-run|extensibility|prerequisites|common components|components?|maintenance service|auto updater|physx|vulkan|",
    r"openal|anti-?cheat|vanguard|chipset|health check|bootstrapper|telemetry|shared framework)\b",
]);
static SHARED_FOLDER: Pattern = Pattern::new(&[
    r"\\(?:package cache|installshield installation information|common files|installer2?|clicktorun|nvidia corporation\\installer2)\\",
]);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_patterns_compile() {
        assert!(
            [&EXE, &PLUMBING, &SHARED_FOLDER]
                .iter()
                .all(|p| p.compiles())
        );
    }

    #[test]
    fn icons_are_taken_apart() {
        let read = |text| {
            let (path, index) = icon_file(Some(text));
            (path.unwrap_or_default(), index)
        };
        let expected = |path: &str, index| (path.to_owned(), index);
        assert_eq!(read(r"C:\App\app.exe,0"), expected(r"C:\App\app.exe", 0));
        assert_eq!(
            read("\"C:/App/app.exe\",-101"),
            expected(r"C:\App\app.exe", -101)
        );
        assert_eq!(read(r"C:\A,B\app.exe"), expected(r"C:\A,B\app.exe", 0));
        assert_eq!(read(r"C:\App\app.exe, 3"), expected(r"C:\App\app.exe", 3));
        for text in ["", " ", "app.exe,1", ",1"] {
            assert_eq!(read(text), expected("", 0), "{text}");
        }
        assert_eq!(icon_file(None), (None, 0));
    }

    #[test]
    fn uninstall_commands_lead_to_their_program() {
        let app = Some(r"C:\Program Files\App\u.exe".to_owned());
        assert_eq!(program_of("\"C:\\Program Files\\App\\u.exe\" /S"), app);
        assert_eq!(program_of(r" C:\Program Files\App\u.exe /S "), app);
        for text in [
            "",
            "\"",
            "\"\"",
            ".exe",
            "MsiExec.exe /X{1}",
            "steam://uninstall/1",
        ] {
            assert_eq!(program_of(text), None, "{text}");
        }
        let key = |text| uninstall_key(Some(text));
        assert_eq!(
            key("\"C:\\App\\u.exe\""),
            exe_keys(r"C:\App\u.exe", None).into_iter().next()
        );
        assert_ne!(key("\"C:\\App\\u.exe\" /uninstall"), key(r"C:\App\u.exe"));
        assert_eq!(key(r"C:\Windows\System32\msiexec.exe /X{1}"), None);
        assert_eq!(key(r"C:\Qt\MaintenanceTool.exe"), None);
    }

    #[test]
    fn dates_are_days_of_this_place() {
        let day = date("20240131").map(|m| m.wall().date().to_string());
        assert_eq!(day.as_deref(), Some("2024-01-31"));
        for text in [
            "",
            "19800101",
            "2024-1-3",
            "20241301",
            "2024013",
            "202401311",
            "+2024013",
        ] {
            assert_eq!(date(text), None, "{text}");
        }
    }
}
