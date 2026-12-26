//! Cleaning display names and comparing them.

use crate::chars;
use crate::pattern::Pattern;
use unicode_normalization::UnicodeNormalization;

/// A name reduced to what identifies the product, with version and architecture kept apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameKey {
    pub base: String,
    pub version: Option<String>,
    pub architecture: Option<&'static str>,
}

impl NameKey {
    pub fn of(name: &str) -> Self {
        let plain = strip_decorations(name);
        let bare = clean_all_versions(&plain);
        let tail = plain.strip_prefix(bare.as_str()).unwrap_or("");
        let architecture = ARCHITECTURE_TAG.find(tail).map(architecture);
        let version = VERSION_NUMBER
            .find(&ARCHITECTURE_TAG.replace(tail, " "))
            .map(str::to_owned);
        Self {
            base: fold(&bare),
            version,
            architecture,
        }
    }
}

/// Removes what the shell added: " - Shortcut" in the language Windows had at the time, and file extensions.
pub fn strip_decorations(raw: &str) -> String {
    let name = WHITESPACE.replace(raw, " ");
    let name = SHORTCUT_SUFFIX.replace(name.trim(), "");
    let name = SHORTCUT_PREFIX.replace(&name, "");
    let name = EXECUTABLE_SUFFIX.replace(&name, "");
    let name = name.trim();
    if name.is_empty() { raw.trim() } else { name }.to_owned()
}

/// The name for display. Architecture tags and full version numbers ("8.7.0") go. "Blender 5.1" keeps its short version,
/// because the vendor chose it.
pub fn clean(raw: &str) -> String {
    clean_with(&LONG_VERSION_SUFFIX, raw)
}

/// The bare name of the product, for names from the registry such as "7-Zip 25.01 (x64)".
pub fn clean_all_versions(raw: &str) -> String {
    clean_with(&ANY_VERSION_SUFFIX, raw)
}

/// In bytes. Longer ones are left as they are: the patterns take seconds for a file that calls itself 30,000 dashes.
const LONGEST_NAME: usize = 2000;

fn clean_with(version: &Pattern, raw: &str) -> String {
    let mut name = strip_decorations(raw);
    if name.len() > LONGEST_NAME {
        return name;
    }
    for _ in 0..4 {
        let next = LANGUAGE_SUFFIX.replace(&name, "");
        let next = ARCHITECTURE_SUFFIX.replace(&next, "");
        let next = version.replace(&next, "");
        let next = next.trim_end_matches([' ', '-', '_', ',', '·', '–']);
        if next == name || chars::length(next) < 2 {
            break;
        }
        name = next.to_owned();
    }
    name
}

/// Letters and digits of any script in lower case, plus the signs that tell "Notepad++" from "Notepad".
pub fn fold(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '™' | '℠')) // compatibility forms would make "tm" of it
        .nfkc()
        .filter(|&c| {
            chars::is_letter_or_digit(c) || matches!(c, '+' | '#') || chars::is_nonspacing_mark(c)
        })
        .map(chars::to_lower)
        .collect()
}

/// "10.0" and "10.0.1" describe the same install at different precision; "5.0" and "5.1" do not.
pub fn versions_conflict(a: Option<&str>, b: Option<&str>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    a.split('.')
        .zip(b.split('.'))
        .any(|(x, y)| x.trim_start_matches('0') != y.trim_start_matches('0'))
}

/// True for "RTSS" and "RivaTuner Statistics Server": the short name is built from the word starts of the long one.
pub fn is_acronym(short: &str, long: &str) -> bool {
    if chars::length(short) < 2 || short.contains(' ') {
        return false;
    }
    let mut initials = String::new();
    let mut previous = ' ';
    for c in long.chars() {
        let starts =
            !chars::is_letter_or_digit(previous) || chars::is_upper(c) && chars::is_lower(previous);
        if chars::is_letter_or_digit(c) && starts {
            initials.push(c);
        }
        previous = c;
    }
    chars::length(&initials) >= 2 && chars::same_ignoring_case(&initials, short)
}

fn architecture(tag: &str) -> &'static str {
    let tag = chars::lower(tag);
    match () {
        () if tag.contains("arm") => "arm64",
        () if tag.contains("64") => "x64",
        () => "x86",
    }
}

static WHITESPACE: Pattern = Pattern::case_sensitive(&[r"\s+"]);
static SHORTCUT_SUFFIX: Pattern = Pattern::new(&[
    r"\s+[-–—]\s+(?:shortcut|اختصار|verknüpfung|raccourci|acceso directo|collegamento|atalho|snelkoppeling|genväg|skrót|ярлык|kısayol|ярлик|пряк път|快捷方式|捷徑|ショートカット|바로 가기|zástupce|odkaz|parancsikon|genvej|snarvei|pikakuvake|συντόμευση|comandă rapidă|prečac|קיצור דרך|میانبر|ทางลัด|lối tắt)(?:\s*\(\d+\))?$",
]);
static SHORTCUT_PREFIX: Pattern = Pattern::new(&[r"^shortcut to\s+"]);
static EXECUTABLE_SUFFIX: Pattern = Pattern::new(&[r"\.(?:exe|lnk|url|bat|cmd|appref-ms)$"]);
const ARCHITECTURE: &str = r"x86_64|x86-64|amd64|arm64|x64|x86|win64|win32|(?:64|32)[\s-]?(?:bits?|бит|разрядная|位元?|ビット|비트)";
static ARCHITECTURE_SUFFIX: Pattern = Pattern::new(&[
    r"(?<=\S)(?:\s*[\(\[]\s*(?:(?:",
    ARCHITECTURE,
    r")(?:\s+[a-z]{2}(?:-[a-z]{2,4})?)?|(?:current\s+)?user|machine)\s*[\)\]]|[\s\-_]+(?:",
    ARCHITECTURE,
    "))$",
]);
static ARCHITECTURE_TAG: Pattern = Pattern::new(&[r"\b(?:", ARCHITECTURE, r")\b"]);
static LANGUAGE_SUFFIX: Pattern = Pattern::new(&[r"\s+-\s+[a-z]{2}-[a-z]{2}$"]);
// Installers register "Foo, версия 1.2" and "Foo バージョン 1.2" where English ones write "Foo version 1.2".
const VERSION_WORD: &str = r"version|ver\.?|versión|versão|versione|versie|versio|versió|versjon|verzió:?|verze|verzia|wersja|različica|versiunea|версия|версія|έκδοση|الإصدار|نسخه|גרסה|גירסה|版本|バージョン|버전|เวอร์ชั่?น|phiên bản";
// "version 6.7.3", "v1.2", "25.01", "(2.0)", "version 7": a lone integer without "version" is part of the name ("Dead Space 2").
static ANY_VERSION_SUFFIX: Pattern = Pattern::new(&[
    r"(?<=\S)[\s\-_]+\(?(?:(?:",
    VERSION_WORD,
    r"|v\.?)?\s*\d+(?:\.\d+)+[a-z]?|(?:",
    VERSION_WORD,
    r")\s*\d+)(?:[\s\-]*(?:alpha|beta|rc|preview|build)[\s\-.]*\d*)?(?: sürümü)?\)?$",
]);
static LONG_VERSION_SUFFIX: Pattern = Pattern::new(&[
    r"(?<=\S)[\s\-_]+\(?(?:",
    VERSION_WORD,
    r"|v\.?)?\s*\d+(?:\.\d+){2,}[a-z]?(?: sürümü)?\)?$",
]);
static VERSION_NUMBER: Pattern = Pattern::case_sensitive(&[r"\d+(?:\.\d+)*"]);

#[cfg(test)]
pub const PATTERNS: &[&Pattern] = &[
    &WHITESPACE,
    &SHORTCUT_SUFFIX,
    &SHORTCUT_PREFIX,
    &EXECUTABLE_SUFFIX,
    &ARCHITECTURE_SUFFIX,
    &ARCHITECTURE_TAG,
    &LANGUAGE_SUFFIX,
    &ANY_VERSION_SUFFIX,
    &LONG_VERSION_SUFFIX,
    &VERSION_NUMBER,
];
