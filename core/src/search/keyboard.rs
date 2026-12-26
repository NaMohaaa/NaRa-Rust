//! Re-reads text typed with the wrong keyboard layout: "ؤاقخةث" are the keys of "chrome" on the standard Arabic (101) layout,
//! "сркщьу" on the Russian one.

use crate::chars;

// Same physical keys, row by row. The B key types two letters (lam-alef), which is written as '\u{FEFB}' here.
const LATIN: &str = "`qwertyuiop[]asdfghjkl;'zxcvbnm,./";
const ARABIC: &str = "ذضصثقفغعهخحجدشسيبلاتنمكطئءؤر\u{FEFB}ىةوزظ";
const LATIN_SHIFTED: &str = "QWERTYUIOPASDFGHJKZXCVBNM";
const ARABIC_SHIFTED: &str = "\u{064E}\u{064B}\u{064F}\u{064C}\u{FEF9}إ\u{2018}÷×؛\u{0650}\u{064D}][\u{FEF7}أـ،~\u{0652}}{\u{FEF5}آ\u{2019}";

/// The layouts on which every key types one letter. A space stands for a key without a letter.
const SIMPLE: [&str; 4] = [
    "ёйцукенгшщзхъфывапролджэячсмитьбю ", // Russian
    " йцукенгшщзхїфівапролджєячсмитьбю ", // Ukrainian
    "  ςερτυθιοπ  ασδφγηξκλ  ζχψωβνμ   ", // Greek
    "   קראטוןםפ  שדגכעיחלךף זסבהנמצתץ ", // Hebrew
];

/// "لا" and its three sisters: what is typed, and the one sign that stands for it in the tables.
const LAM_ALEF: [(&str, char); 4] = [
    ("لا", '\u{FEFB}'),
    ("لأ", '\u{FEF7}'),
    ("لإ", '\u{FEF9}'),
    ("لآ", '\u{FEF5}'),
];

const MAX_READINGS: usize = 8;

/// The character in the same place of the other table.
fn counterpart(c: char, from: &str, to: &str) -> Option<char> {
    from.chars()
        .zip(to.chars())
        .find_map(|(f, t)| (f == c).then_some(t))
}

pub fn has_arabic(text: &str) -> bool {
    text.contains(|c| matches!(c, '\u{0621}'..='\u{064A}' | '\u{FEF5}'..='\u{FEFC}'))
}

/// The Latin readings, most likely first. There can be several: "لا" is what the B key types, but also G followed by H.
pub fn to_latin(text: &str) -> Vec<String> {
    let mut readings = vec![String::with_capacity(text.len())];
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some((typed, sign)) = LAM_ALEF.iter().find(|(typed, _)| rest.starts_with(typed)) {
            let two_keys: String = typed.chars().map(latin_key).collect();
            let more = readings
                .iter()
                .take(MAX_READINGS - readings.len())
                .map(|r| format!("{r}{two_keys}"))
                .collect::<Vec<_>>();
            readings.iter_mut().for_each(|r| r.push(latin_key(*sign)));
            readings.extend(more);
            rest = &rest[typed.len()..];
        } else {
            readings.iter_mut().for_each(|r| r.push(latin_key(c)));
            rest = &rest[c.len_utf8()..];
        }
    }
    readings
}

fn latin_key(c: char) -> char {
    counterpart(c, ARABIC, LATIN)
        // Search ignores case, so what Shift typed is as good as the plain key.
        .or_else(|| {
            counterpart(c, ARABIC_SHIFTED, LATIN_SHIFTED).map(|key| key.to_ascii_lowercase())
        })
        .unwrap_or(if c == '\u{FEFC}' { 'b' } else { c })
}

pub fn to_arabic(text: &str) -> String {
    let mut typed = String::with_capacity(text.len() * 2);
    for c in text.chars() {
        let sign = counterpart(c, LATIN, ARABIC)
            .or_else(|| counterpart(c, LATIN_SHIFTED, ARABIC_SHIFTED))
            .unwrap_or(c);
        match LAM_ALEF.iter().find(|&&(_, s)| s == sign && c.is_ascii()) {
            Some((letters, _)) => typed.push_str(letters),
            None => typed.push(sign),
        }
    }
    typed
}

/// What the same keys type on a Latin layout, for text in another alphabet than Arabic.
pub fn from_other_alphabet(text: &str) -> Vec<String> {
    let is_typed_on = |letters: &&str| {
        text.chars()
            .any(|c| chars::is_letter(c) && letters.contains(chars::to_lower(c)))
    };
    distinct(
        SIMPLE
            .iter()
            .copied()
            .filter(is_typed_on)
            .map(|letters| translate(text, letters, LATIN)),
    )
}

/// What the same keys type on the layouts of the other alphabets.
pub fn to_other_alphabets(text: &str) -> Vec<String> {
    distinct(SIMPLE.iter().map(|letters| translate(text, LATIN, letters)))
}

fn translate(text: &str, from: &str, to: &str) -> String {
    let key = |c| {
        if c == ' ' {
            None
        } else {
            counterpart(chars::to_lower(c), from, to).filter(|&k| k != ' ')
        }
    };
    text.chars().map(|c| key(c).unwrap_or(c)).collect()
}

fn distinct(texts: impl Iterator<Item = String>) -> Vec<String> {
    let mut all = Vec::new();
    for text in texts {
        if !all.contains(&text) {
            all.push(text);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_readings() {
        let cases: [(&str, &[&str]); 4] = [
            ("ؤاقخةث", &["chrome"]),
            ("لا", &["b", "gh"]),
            ("لالا", &["bb", "bgh", "ghb", "ghgh"]),
            (
                "ضصثقفغعهخحجد شسيبلتنمكط ئءؤرىةوزظذ",
                &["qwertyuiop[] asdfgjkl;' zxcvnm,./`"],
            ),
        ];
        for (typed, expected) in cases {
            let mut readings = to_latin(typed);
            readings.sort();
            assert_eq!(readings, expected, "{typed}");
        }
    }

    #[test]
    fn the_layout_tables_agree_with_each_other() {
        assert!(
            to_latin(&to_arabic(LATIN))
                .iter()
                .any(|reading| reading == LATIN)
        ); // g and h also read as b
        assert_eq!(to_arabic(LATIN), "ذضصثقفغعهخحجدشسيبلاتنمكطئءؤرلاىةوزظ");
        for letters in [ARABIC].iter().chain(&SIMPLE) {
            assert_eq!(letters.chars().count(), LATIN.chars().count(), "{letters}");
        }
        assert_eq!(
            ARABIC_SHIFTED.chars().count(),
            LATIN_SHIFTED.chars().count()
        );
    }

    #[test]
    fn the_number_of_readings_is_bounded() {
        assert_eq!(to_latin(&"لا ".repeat(60)).len(), MAX_READINGS);
    }
}
