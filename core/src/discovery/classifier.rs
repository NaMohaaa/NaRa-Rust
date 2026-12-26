//! Decides whether something in the Start menu is an app or one of the things around it: uninstallers, manuals, web links,
//! maintenance helpers, Windows' own tools. Names decide only where the target does not.

use super::{names, paths, programs};
use crate::chars;
use crate::model::{EntryKind, looks_like_uri};
use crate::pattern::Pattern;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Classification {
    pub kind: EntryKind,
    pub reason: Option<&'static str>,
}

/// What is known about an entry before it is classified. The target is a path or a URI.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClassifierInput<'a> {
    pub name: &'a str,
    pub target: Option<&'a str>,
    pub arguments: Option<&'a str>,
    pub aumid: Option<&'a str>,
    pub target_is_folder: bool,
}

const DOCUMENT_EXTENSIONS: [&str; 39] = [
    ".chm", ".hlp", ".pdf", ".txt", ".htm", ".html", ".mht", ".rtf", ".md", ".doc", ".docx",
    ".xls", ".xlsx", ".ppt", ".pptx", ".odt", ".csv", ".log", ".ini", ".cfg", ".xml", ".json",
    ".nfo", ".wri", ".epub", ".ps", ".xps", ".png", ".jpg", ".jpeg", ".gif", ".bmp", ".mp4",
    ".mp3", ".wav", ".zip", ".rar", ".7z", ".iso",
];

/// Programs in the Windows folder that people open for their own sake.
const EVERYDAY_WINDOWS_PROGRAMS: [&str; 9] = [
    "notepad.exe",
    "calc.exe",
    "mspaint.exe",
    "snippingtool.exe",
    "explorer.exe",
    "taskmgr.exe",
    "cmd.exe",
    "powershell.exe",
    "wt.exe",
];

/// Windows programs that run something else, so what they are given decides.
const HOSTS: [&str; 14] = [
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "wscript.exe",
    "cscript.exe",
    "mshta.exe",
    "rundll32.exe",
    "conhost.exe",
    "explorer.exe",
    "notepad.exe",
    "hh.exe",
    "write.exe",
    "wordpad.exe",
    "msiexec.exe",
];

const BROWSERS: [&str; 7] = [
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "iexplore.exe",
];

const SYSTEM_PACKAGES: [&str; 5] = [
    "microsoftwindows.client.",
    "microsoft.sechealthui",
    "microsoft.windows.controlpanel",
    "microsoft.windows.administrativetools",
    "microsoft.windows.shell.rundialog",
];

const GAME_PROTOCOLS: [&str; 11] = [
    "steam://rungameid/",
    "steam://run/",
    "steam://launch/",
    "battlenet://",
    "com.epicgames.launcher://apps/",
    "uplay://launch/",
    "origin2://game/",
    "origin://launchgame/",
    "link2ea://launchgame/",
    "goggalaxy://opengameview/",
    "amazon-games://play/",
];

const WEB_LINK: Classification = because(EntryKind::WebLink, "Web link");
const DOCUMENT: Classification = because(EntryKind::Document, "Document");
const FOLDER: Classification = because(EntryKind::Document, "Folder");
const UNINSTALLER: Classification = because(EntryKind::Uninstaller, "Uninstaller");
const SETUP_OR_REPAIR: Classification = because(EntryKind::Helper, "Setup or repair");
const WINDOWS_TOOL: Classification = because(EntryKind::SystemTool, "Windows tool");
const APP: Classification = Classification {
    kind: EntryKind::App,
    reason: None,
};
const GAME: Classification = Classification {
    kind: EntryKind::Game,
    reason: None,
};

const fn because(kind: EntryKind, reason: &'static str) -> Classification {
    Classification {
        kind,
        reason: Some(reason),
    }
}

pub fn classify(input: ClassifierInput) -> Classification {
    let name = names::strip_decorations(input.name);
    let target = input.target.map(str::trim).filter(|t| !t.is_empty());
    let arguments = input.arguments.unwrap_or("");

    if let Some(uri) = target.filter(|t| looks_like_uri(t)) {
        return classify_uri(uri);
    }
    if input.target_is_folder {
        return FOLDER;
    }

    let path = target.map(paths::normalize);
    let path = path.as_deref();
    let file = path.map_or("", paths::file_name);
    let extension = paths::extension(file);

    if extension == ".url" {
        return WEB_LINK;
    }
    if DOCUMENT_EXTENSIONS.contains(&extension.as_str()) {
        return DOCUMENT;
    }
    if is_uninstaller(&name, file, arguments, input.aumid) {
        return UNINSTALLER;
    }
    // InstallShield and WiX keep their setup programs there; what changes or removes the product is started from it.
    if path.is_some_and(|p| INSTALLER_STORE.is_match(p)) {
        return SETUP_OR_REPAIR;
    }

    let in_windows = path.is_some_and(paths::is_windows_path);
    if in_windows
        && HOSTS.contains(&file)
        && let Some(hosted) = classify_hosted(&name, file, arguments)
    {
        return hosted;
    }
    if BROWSERS.contains(&file) && WEB_ARGUMENT.is_match(arguments) {
        return WEB_LINK;
    }
    if let Some(reason) = helper_reason(&name, file) {
        return because(EntryKind::Helper, reason);
    }
    if path.is_none() && input.aumid.is_none() {
        if DOCUMENT_NAME.is_match(&name) {
            return DOCUMENT;
        }
        if WEB_NAME.is_match(&name) {
            return WEB_LINK;
        }
    }
    if is_system_tool(path, file, &extension, input.aumid, in_windows) {
        return WINDOWS_TOOL;
    }
    if is_game(path, arguments) { GAME } else { APP }
}

/// File names that installers give to their removal program. "RevoUnin.exe" and "UninstallTool.exe" are products.
pub fn is_uninstaller_file(file_name: &str) -> bool {
    UNINSTALLER_FILE.is_match(file_name)
        && !chars::same_ignoring_case(file_name, "uninstalltool.exe")
}

fn classify_uri(uri: &str) -> Classification {
    let starts = |protocols: &[&str]| {
        protocols
            .iter()
            .any(|p| chars::starts_ignoring_case(uri, p))
    };
    match () {
        () if starts(&["http://", "https://", "mailto:", "ftp://"]) => WEB_LINK,
        () if starts(&["file:"]) => DOCUMENT,
        () if starts(&["ms-settings:", "shell:"]) => WINDOWS_TOOL,
        () if starts(&GAME_PROTOCOLS) => GAME,
        () => APP,
    }
}

fn is_uninstaller(name: &str, file: &str, arguments: &str, aumid: Option<&str>) -> bool {
    if is_uninstaller_file(file) || UNINSTALL_ARGUMENT.is_match(arguments) {
        return true;
    }
    if file == "msiexec.exe" && MSI_REMOVAL.is_match(arguments) {
        return true;
    }
    // "Revo Uninstaller" ends in another word, and "Uninstall Tool" and "Total Uninstall" are products; "Uninstall Foo" is not.
    if UNINSTALL_NAME.is_match(name) {
        return !matches!(
            chars::lower(name).as_str(),
            "uninstall tool" | "total uninstall"
        );
    }
    // "Foo entfernen" is how German installers name it, but "Hintergrund entfernen" edits photos: the program has to agree.
    let program_agrees = || match file {
        "" => aumid.is_none(),
        _ => programs::is_installer(file) || REMOVE_FILE.is_match(file),
    };
    REMOVE_NAME.is_match(name) && program_agrees()
}

/// A Windows program started with something to run or show. `None` when it is just the program itself.
fn classify_hosted(name: &str, file: &str, arguments: &str) -> Option<Classification> {
    if chars::is_blank(Some(arguments)) {
        return None;
    }
    if file == "msiexec.exe" {
        return Some(SETUP_OR_REPAIR);
    }
    if WEB_ARGUMENT.is_match(arguments) {
        return Some(WEB_LINK);
    }
    if matches!(file, "notepad.exe" | "hh.exe" | "write.exe" | "wordpad.exe") {
        return Some(DOCUMENT);
    }
    if let Some(reason) = helper_reason(name, file) {
        return Some(because(EntryKind::Helper, reason));
    }
    if file == "explorer.exe" {
        let is_app = chars::contains_ignoring_case(arguments, "shell:appsfolder");
        return Some(if is_app { APP } else { FOLDER });
    }
    // "cmd /k nodevars.bat" is the vendor's own command prompt; "rundll32 shell32.dll,…" is part of Windows.
    let is_foreign = |path: &&str| !paths::is_windows_path(path.trim_matches('"'));
    QUOTED_OR_PLAIN_PATH
        .find_all(arguments)
        .iter()
        .any(is_foreign)
        .then_some(APP)
}

fn helper_reason(name: &str, file: &str) -> Option<&'static str> {
    if CRASH_REPORTER.is_match(name) || CRASH_FILE.is_match(file) {
        return Some("Crash reporter");
    }
    let by_name = [
        (&UPDATE_CHECK, "Update check"),
        (&DIAGNOSTICS, "Diagnostics"),
        (&RESET_OR_REPAIR, "Reset or repair"),
        (&DRIVER_HELPER, "Driver helper"),
        (&EXTRA_INSTALL, "Extra components"),
        (&ABOUT_BOX, "About box"),
    ];
    if let Some((_, reason)) = by_name
        .into_iter()
        .find(|(pattern, _)| pattern.is_match(name))
    {
        return Some(reason);
    }
    // Both must say so: "DaVinci Control Panels" starts "… Setup.exe", and "Inno Setup Compiler" is a product.
    (SETUP_WORD.is_match(name) && programs::is_installer(file)).then_some("Installer")
}

fn is_system_tool(
    path: Option<&str>,
    file: &str,
    extension: &str,
    aumid: Option<&str>,
    in_windows: bool,
) -> bool {
    if matches!(extension, ".msc" | ".cpl") {
        return true;
    }
    if aumid.is_some_and(|id| {
        SYSTEM_PACKAGES
            .iter()
            .any(|p| chars::starts_ignoring_case(id, p))
    }) {
        return true;
    }
    if path.is_some_and(|p| p.starts_with("::{")) {
        return !aumid
            .is_some_and(|id| chars::same_ignoring_case(id, "Microsoft.Windows.Explorer"));
    }
    // The 32-bit copies of cmd and PowerShell are there for compatibility, not for daily use.
    in_windows
        && (!EVERYDAY_WINDOWS_PROGRAMS.contains(&file)
            || path.is_some_and(|p| p.contains("\\syswow64\\")))
}

fn is_game(path: Option<&str>, arguments: &str) -> bool {
    if GAME_ARGUMENT.is_match(arguments) {
        return true;
    }
    let has = |folder| path.is_some_and(|p| p.contains(folder));
    has("\\steamapps\\common\\")
        || has("\\xboxgames\\")
        || has("\\gog galaxy\\games\\")
        // The Epic folder also holds the launcher itself and Unreal Engine ("UE_5.6").
        || has("\\epic games\\") && !has("\\epic games\\launcher\\") && !has("\\epic games\\ue_")
}

static UNINSTALLER_FILE: Pattern = Pattern::new(&[
    r"^(?:unins\d{0,3}|uninst|uninstall(?:er)?|uninstal|uninstall[ _\-].*|.+[ _\-]uninstall|uninstall\w+|.+uninst|unwise(?:32)?|au_|(?:deinstal|desinstal|désinstal|disinstal|dezinstal|odinstal|avinstal|afinstal|деинстал|удалить|卸载|卸載|アンインストール|제거).*)\.exe$",
]);
static UNINSTALL_ARGUMENT: Pattern =
    Pattern::new(&[r"(?:^|\s)(?:--?|/)(?:uninst(?:all)?|removeonly)(?:\s|=|$)"]);
static MSI_REMOVAL: Pattern = Pattern::new(&[r#"(?:^|\s)[/-](?:x|uninstall)\s*"?\{"#]);
// Vendors translate the name of the shortcut, so this has the word installers use in each of the larger languages. The noun
// counts only at the beginning, because at the end it names a product. Chinese and Japanese put no space around the word.
const UNINSTALL_WORD: &str = concat!(
    "un-?install(?:ation)?|deinstall(?:ieren|ation)?|désinstall(?:er|ation)|desinstal(?:ar|ación|ação|·la|·lar|lar)|disinstall(?:a|à|are|azione)",
    "|de[zs]instal(?:are|ează|acja|uj)|odinstal(?:uj|ować|ovat|ace)|odinštal(?:ovať|ácia)|deinstaliraj|afinstall(?:er|ation)|avinstall(?:er|era|ation|ering)",
    "|деинсталл(?:ировать|яция)|деинсталиране|удалить|видалити|деінсталювати|απεγκατάσταση|gỡ[ ]cài[ ]đặt|copot[ ]pemasangan|hapus[ ]instalan|अनइंस्टॉल",
    r"|(?:إلغاء|إزالة)[ ](?:ال)?تثبيت|(?:حذف|لغو)[ ]نصب|הסר(?:ת)?[ ]ה?התקנ\w*|언인스톨|(?:프로그램|설치)[ ]?제거",
);
static UNINSTALL_NAME: Pattern = Pattern::new(&[
    "^(?:",
    UNINSTALL_WORD,
    r"|un-?installer|deinstaller|désinstalleur|desinstalador|disinstallatore)(?:[\s\-]|$)|[\s\-](?:",
    UNINSTALL_WORD,
    "|卸载|卸載|(?:uygulamasını|programını|yazılımını)[ ]kaldır)$",
    "|^(?:卸载|卸載|解除安裝)(?!工具|大师|软件|軟體|助手|程序管理)|^アンインストール|アンインストール(?:する)?$|ถอนการติดตั้ง",
]);
// Words that just mean "remove".
static REMOVE_NAME: Pattern = Pattern::new(&[
    r"^(?:remove|verwijder|verwijderen|poista|odstrani|odstranit|odstrániť|usuń|ukloni|fjern|ta bort|supprimer|eliminar|remover|rimuovi|إزالة|حذف|הסר|הסרת|eltávolítás|eltávolítása|移除|gỡ bỏ)(?:\s|$)|\s(?:entfernen|kaldır|제거|삭제|eltávolítása)$",
]);
static REMOVE_FILE: Pattern =
    Pattern::new(&[r"^(?:remove(?!r)|delete|unin)|(?:remove|unin)\.exe$"]);
static INSTALLER_STORE: Pattern =
    Pattern::new(&[r"\\(?:installshield installation information|package cache)\\"]);
// An app window ("--app=https://…") is not a link; a bare URL argument is.
static WEB_ARGUMENT: Pattern = Pattern::new(&[r#"(?:^|\s)"?https?://"#]);
static QUOTED_OR_PLAIN_PATH: Pattern =
    Pattern::new(&[r#""[a-z]:\\[^"]+"|(?<![\w"])[a-z]:\\[^\s"]+"#]);
static CRASH_REPORTER: Pattern = Pattern::new(&[
    r"\b(?:crash|error|bug|dump)[ -]?(?:report(?:s|er|ing)?|handler|sender|collector)\b",
]);
static CRASH_FILE: Pattern = Pattern::new(&[r"crashpad|crash[ _\-]?(?:report|handler|sender)"]);
static UPDATE_CHECK: Pattern = Pattern::new(&[
    r"\b(?:check|look|search) for (?:\w+ )?updates?\b|^updates?$|^updater$|^(?:auto|software) ?updater$",
    r"|\bnach (?:\w+ )?(?:updates?|aktualisierungen) suchen$|^(?:rechercher|vérifier) (?:les |des )?mises à jour|^(?:buscar|comprobar) (?:si hay )?actualizaciones|^(?:procurar|verificar) (?:se há )?atualizações",
    "|^(?:cerca|controlla|verifica) (?:gli )?aggiornamenti|^(?:zoeken naar|controleren op) updates|^sprawdź (?:dostępność )?aktualizacj|^(?:проверить|проверка) (?:наличи[ея] )?обновлени|^перевірити (?:наявність )?оновлен",
    "|^güncel(?:leme|leştirme)leri (?:denetle|kontrol et)|^التحقق من (?:وجود )?(?:ال)?تحديثات|^(?:检查|檢查)更新|^(?:更新|アップデート)[をの]確認|^업데이트 확인",
]);
static DIAGNOSTICS: Pattern = Pattern::new(&[
    r"^telemetry (?:log|dashboard)\b|\bdiagnostic (?:report|log)s?\b|^collect logs?\b|\blog collector$",
]);
static RESET_OR_REPAIR: Pattern = Pattern::new(&[
    r"\breset (?:all )?(?:\w+ )?(?:settings|preferences|configuration)\b|^(?:repair|modify)(?:\s|$)|^change or remove\b|\brepair tool$|^restore defaults?\b|\bsafe mode\)?$",
]);
static DRIVER_HELPER: Pattern =
    Pattern::new(&[r"\bkernel module\b|^(?:un)?load .*\bdriver$|^(?:un)?register\s"]);
static EXTRA_INSTALL: Pattern = Pattern::new(&[
    r"^install (?:additional|optional|extra|missing)\b|^install\b.*\b(?:drivers?|tools|service|plug-?ins?|runtimes?|redistributables?|components?)\b",
]);
static ABOUT_BOX: Pattern = Pattern::new(&[r"^about\s"]);
static SETUP_WORD: Pattern = Pattern::new(&[r"(?:^|[\W_])(?:setup|installer)(?:$|[\W_])"]);
static DOCUMENT_NAME: Pattern = Pattern::new(&[
    r"^read ?me\b|^release notes\b|^licen[cs]e(?: agreement)?$|\b(?:documentation|manual|user'?s? guide|reference guide|release notes)$|^what'?s new\b|^what is new\b",
]);
static WEB_NAME: Pattern = Pattern::new(&[
    r"\b(?:website|web site|home ?page|on the web|online (?:help|support|documentation))$|^visit\s",
]);
static GAME_ARGUMENT: Pattern = Pattern::new(&[
    r"(?:^|\s)(?:--productcode=|--launch-product=|-applaunch\s+\d|/command=runGame\b)",
]);

#[cfg(test)]
pub const PATTERNS: &[&Pattern] = &[
    &UNINSTALLER_FILE,
    &UNINSTALL_ARGUMENT,
    &MSI_REMOVAL,
    &UNINSTALL_NAME,
    &REMOVE_NAME,
    &REMOVE_FILE,
    &INSTALLER_STORE,
    &WEB_ARGUMENT,
    &QUOTED_OR_PLAIN_PATH,
    &CRASH_REPORTER,
    &CRASH_FILE,
    &UPDATE_CHECK,
    &DIAGNOSTICS,
    &RESET_OR_REPAIR,
    &DRIVER_HELPER,
    &EXTRA_INSTALL,
    &ABOUT_BOX,
    &SETUP_WORD,
    &DOCUMENT_NAME,
    &WEB_NAME,
    &GAME_ARGUMENT,
];
