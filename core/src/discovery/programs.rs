//! Picks the program a person would start out of a folder full of them. Reads no files.

use super::{classifier, names, paths};
use crate::chars;
use crate::pattern::Pattern;
use std::cmp::Reverse;

/// Program Files: something an installer put there on purpose.
pub const PROGRAM_FILES_THRESHOLD: f64 = 6.0;
/// AppData is full of caches and updaters, so the bar is higher and the program must carry the folder's name.
pub const APP_DATA_THRESHOLD: f64 = 8.0;
/// A folder the user asked NaRa to look into: any windowed program with an icon will do.
pub const EXTRA_FOLDER_THRESHOLD: f64 = 0.0;

/// What a program file says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExeFacts {
    pub path: String,
    pub size: u64,
    /// False for console programs and drivers.
    pub is_gui: bool,
    pub has_icon: bool,
    pub product_name: Option<String>,
    pub file_description: Option<String>,
    pub company_name: Option<String>,
    pub version: Option<String>,
}

/// A program file with the names of the folders it was found in, outermost first.
#[derive(Clone, Debug)]
pub struct ProgramFile {
    pub path: String,
    pub size: u64,
    pub folders: Vec<String>,
}

pub(super) fn is_installer(file_name: &str) -> bool {
    INSTALLER_FILE.is_match(file_name)
}

/// File names of uninstallers, installers, helpers, updaters, services, runtimes and command line tools.
pub fn is_never_an_app(file_name: &str) -> bool {
    classifier::is_uninstaller_file(file_name)
        || is_installer(file_name)
        || AUXILIARY_FILE.is_match(file_name)
        || INTERPRETER.is_match(file_name)
}

/// "lghub_agent.exe" is a helper, but "Agent.exe" in a folder called Agent is the app itself.
fn looks_like_helper(file_name: &str, folders: &[String]) -> bool {
    let stem = || names::fold(paths::file_stem(file_name));
    DOUBTFUL_FILE.is_match(file_name) && !folders.iter().any(|f| names::fold(f) == stem())
}

/// How convincing the program is as the main app of the folders (outermost first). `None` means "not an app at all".
pub fn score(exe: &ExeFacts, folders: &[String]) -> Option<f64> {
    let file = paths::file_name(&exe.path);
    let says_helper =
        |text: &Option<String>| text.as_deref().is_some_and(|t| AUXILIARY_TEXT.is_match(t));
    if !exe.is_gui
        || is_never_an_app(file)
        || looks_like_helper(file, folders)
        || says_helper(&exe.file_description)
        || says_helper(&exe.product_name)
    {
        return None;
    }
    // Keep BEST_WITHOUT_NAME in step with these numbers.
    let points = |text: &Option<String>, worth: f64| {
        if chars::is_blank(text.as_deref()) {
            0.0
        } else {
            worth
        }
    };
    let icon = if exe.has_icon { 2.0 } else { -3.0 };
    let texts = points(&exe.product_name, 1.0)
        + points(&exe.file_description, 1.0)
        + points(&exe.company_name, 0.5);
    Some(icon + texts + name_score(exe, folders))
}

const BEST_WITHOUT_NAME: f64 = 2.0 + 1.0 + 1.0 + 0.5 + 2.0 + 1.5;

/// The most a file could score going by its name alone, assuming the best about its contents.
fn best_possible_score(program: &ProgramFile) -> f64 {
    let stem = paths::file_stem(&program.path);
    let names = program
        .folders
        .iter()
        .map(|folder| similarity(Some(stem), folder));
    BEST_WITHOUT_NAME + 5.0 * names.fold(0.0, f64::max)
}

/// 0 when nothing about the program resembles the folder it is in.
fn name_score(exe: &ExeFacts, folders: &[String]) -> f64 {
    let stem = paths::file_stem(&exe.path);
    let (mut file, mut text) = (0.0_f64, 0.0_f64);
    for folder in folders {
        file = file.max(5.0 * similarity(Some(stem), folder));
        let (product, description) = (exe.product_name.as_deref(), exe.file_description.as_deref());
        text = text.max(2.0 * similarity(product, folder) + 1.5 * similarity(description, folder));
    }
    file + text
}

/// 1 for the same name, 0.8 for an acronym, less for partial overlap, 0 for unrelated.
fn similarity(name: Option<&str>, other: &str) -> f64 {
    let Some(name) = name.filter(|n| !chars::is_blank(Some(n)) && !chars::is_blank(Some(other)))
    else {
        return 0.0;
    };
    let (a, b) = (
        names::NameKey::of(name).base,
        names::NameKey::of(other).base,
    );
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    if names::is_acronym(name, other) || names::is_acronym(other, name) {
        return 0.8;
    }
    let (inner, outer) = if chars::length(&a) < chars::length(&b) {
        (a, b)
    } else {
        (b, a)
    };
    let (short, long) = (chars::length(&inner) as f64, chars::length(&outer) as f64);
    if short >= 3.0 && outer.starts_with(&inner) {
        return f64::max(0.3, 0.8 * short / long);
    }
    if short >= 4.0 && outer.contains(&inner) {
        return 0.6 * short / long;
    }
    0.0
}

/// The best program at or above the threshold. The order of the programs does not matter. Files are read best name first, and
/// those that cannot win any more are never opened: opening is what takes the time on a first scan.
pub fn pick_best(
    programs: impl IntoIterator<Item = ProgramFile>,
    mut read: impl FnMut(&str) -> Option<ExeFacts>,
    threshold: f64,
    needs_name_match: bool,
) -> Option<ExeFacts> {
    let mut ranked: Vec<_> = programs
        .into_iter()
        .filter(|p| !is_never_an_app(paths::file_name(&p.path)))
        .map(|p| (best_possible_score(&p), paths::normalize(&p.path), p))
        .collect();
    // Among equals the larger file comes first, so it goes to the real program rather than to the stub that launches it.
    ranked.sort_by(|(x, a_path, a), (y, b_path, b)| {
        y.total_cmp(x)
            .then_with(|| Reverse(a.size).cmp(&Reverse(b.size)))
            .then_with(|| chars::compare(a_path, b_path))
    });

    let mut best: Option<(f64, ExeFacts)> = None;
    for (limit, _, program) in ranked {
        let beats = |score: f64| {
            score >= threshold && best.as_ref().is_none_or(|(highest, _)| score > *highest)
        };
        if !beats(limit) || needs_name_match && limit <= BEST_WITHOUT_NAME {
            break;
        }
        let Some(exe) = read(&program.path) else {
            continue;
        };
        let score = score(&exe, &program.folders).filter(|&s| beats(s));
        if let Some(score) =
            score.filter(|_| !needs_name_match || name_score(&exe, &program.folders) >= 4.0)
        {
            best = Some((score, exe));
        }
    }
    best.map(|(_, exe)| exe)
}

/// The nicest name there is for a program that no shortcut describes.
pub fn display_name(exe: &ExeFacts, folder: Option<&str>) -> String {
    let stem = paths::file_stem(&exe.path);
    let key = names::fold(stem);
    let description = presentable(exe.file_description.as_deref());
    let product = presentable(exe.product_name.as_deref());

    for text in [&description, &product].into_iter().flatten() {
        if names::fold(text) == key {
            return text.clone();
        }
    }
    // Members of a suite: product "Microsoft Office", description "Microsoft Excel", file excel.exe.
    if let (Some(description), Some(product)) = (&description, &product)
        && chars::length(&key) >= 4
        && names::fold(description).contains(&key)
        && !names::fold(product).contains(&key)
    {
        return description.clone();
    }
    if let Some(folder) = folder.filter(|f| !paths::is_structural_folder(f))
        && (names::is_acronym(stem, folder)
            || names::NameKey::of(folder).base == names::NameKey::of(stem).base)
    {
        return folder.to_owned();
    }
    // "app.exe" without version info says nothing; the folder at least was named by somebody.
    let named_by_somebody = || {
        folder
            .filter(|_| PLACEHOLDER_TEXT.is_match(stem))
            .unwrap_or(stem)
            .to_owned()
    };
    product.or(description).unwrap_or_else(named_by_somebody)
}

fn presentable(text: Option<&str>) -> Option<String> {
    let clean = names::clean_all_versions(text.filter(|t| !chars::is_blank(Some(t)))?);
    ((2..=60).contains(&chars::length(&clean)) && !PLACEHOLDER_TEXT.is_match(&clean))
        .then_some(clean)
}

static INSTALLER_FILE: Pattern = Pattern::new(&[
    r"^(?:setup|install|installer|.*[ _\-.]setup(?:[ _\-.].*)?|setup[ _\-.].*|.*installer.*|.*install|install[ _\-].*|\w+setup(?:[ _\-]?x?(?:64|86|32))?|autorun|(?:.*[ _\-])?bootstrap(?:per)?)\.(?:exe|msi)$",
]);
static AUXILIARY_FILE: Pattern = Pattern::new(&[
    r"update(?:r|s|32|64)?(?:[ _\-.\d]|\.exe$)|updater|^up(?:grade|date)|patcher|crash|bugreport|bug_report|errorreport|sendrpt|senddmp|dumper",
    r"|helper|service|svc\d*\.exe$|daemon|broker|watchdog|monitorhost|handler|elevat|adminproxy",
    r"|redist|dxsetup|dxwebsetup|directx|dotnet|oalinst|physx|ndp\d",
    r"|telemetry|feedback|diagnos|unregister|licens|sysinfo|prereq|compat(?:ibility)?[ _\-]?(?:tool|check)",
    r"|notif(?:y|ier|ication)|tray(?:icon|menu)?\.exe$|splash|injector|native[ _\-]?messag|webview|subprocess|renderer",
    "|anti-?cheat|battleye|beservice|vanguard|denuvo",
    r"|^7z[ar]?\.exe$|^git(?:k|-gui|-cmd)\.exe$|^(?:ffmpeg|ffprobe|ffplay|curl|wget|aria2c?|yt-dlp|openssl|adb|fastboot|protoc|sqlite3|devcon|dpinst.*|certutil|makensis|nssm|srvany|gswin.*|qt.*designer|assistant|linguist|qml.*)\.exe$",
    r"|(?:^|[ _\-.])(?:cli|cmd|console|tests?|debug|unittest|server|host|worker|engine)\.exe$",
]);
static DOUBTFUL_FILE: Pattern = Pattern::new(&[
    "agent|proxy|container|repair|cleanup|register|activat|migrat|overlay|hook|(?<!down|up)loader|stub|shim|wrapper",
]);
static INTERPRETER: Pattern = Pattern::new(&[
    r"^(?:python|pythonw|py|pyw|pip|node|npm|java|javaw|javaws|ruby|rubyw|perl|wperl|php|php-win|lua|luajit|bash|sh|git|dotnet|chrome_proxy|chrome_pwa_launcher|chromedriver|msedgedriver|geckodriver)[\d.\-]*\.exe$",
]);
static AUXILIARY_TEXT: Pattern = Pattern::new(&[
    r"\b(?:uninstall(?:er)?|setup|installer|installation|install manager|updater|update service|redistributable|crash ?(?:pad|report\w*|handler)|helper|service|redist|anti-?cheat|self-extract\w*|command[ -]line|splash ?screen)\b",
]);
static PLACEHOLDER_TEXT: Pattern = Pattern::new(&[
    r"^(?:application|app|program|product ?name|todo.*|<.*>|electron|setup|launcher|main|default|unknown|microsoft® windows® operating system|.*[\\/].*|.*\.(?:dll|tmp))$",
]);

#[cfg(test)]
pub const PATTERNS: &[&Pattern] = &[
    &INSTALLER_FILE,
    &AUXILIARY_FILE,
    &DOUBTFUL_FILE,
    &INTERPRETER,
    &AUXILIARY_TEXT,
    &PLACEHOLDER_TEXT,
];
