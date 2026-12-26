use crate::chars;
use std::ops::{BitOr, BitOrAssign, Range};
use unicode_normalization::UnicodeNormalization;

/// What begins at a character.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mark(u8);

impl Mark {
    pub const NONE: Self = Self(0);
    /// First character after a space or punctuation.
    pub const WORD: Self = Self(1);
    /// First character of a part inside a word: "Pot|Player", "obs|64".
    pub const PART: Self = Self(2);
    /// First character of a title segment: "Call of Duty: |Black Ops".
    pub const SEGMENT: Self = Self(4);
    pub const ANY_START: Self = Self(1 | 2);

    /// Any of them.
    pub fn has(self, marks: Self) -> bool {
        self.0 & marks.0 != 0
    }
}

impl BitOr for Mark {
    type Output = Self;
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOrAssign for Mark {
    fn bitor_assign(&mut self, other: Self) {
        *self = *self | other;
    }
}

/// One bit per kind of character, to rule out most texts without looking at them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mask(u64);

impl Mask {
    pub fn of(chars: &[char]) -> Self {
        Self(chars.iter().fold(0, |mask, &c| mask | 1 << Self::bit(c)))
    }

    fn bit(c: char) -> u32 {
        match c {
            'a'..='z' => c as u32 - 'a' as u32,
            '0'..='9' => 26 + c as u32 - '0' as u32,
            _ => 36 + c as u32 % 28,
        }
    }

    /// How many kinds of character are missing in the other text.
    pub fn missing_in(self, other: Self) -> u32 {
        (self.0 & !other.0).count_ones()
    }

    pub fn is_within(self, other: Self) -> bool {
        self.missing_in(other) == 0
    }
}

impl BitOrAssign for Mask {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

/// A text reduced to what matters for comparing: lower-case letters and digits without accents, spaces or punctuation.
/// Arabic letters that people write interchangeably become one, and so do the two Japanese alphabets. All words run together;
/// the marks tell where they begin. Keeps where each character came from.
#[derive(Clone, Debug, Default)]
pub struct FoldedText {
    chars: Vec<char>,
    marks: Vec<Mark>,
    sources: Vec<Range<usize>>,
    mask: Mask,
}

impl FoldedText {
    pub fn new(source: &str) -> Self {
        let source: Vec<char> = source.chars().collect();
        let mut folded = Self::default();
        let mut gap = Mark::WORD | Mark::SEGMENT; // what the next character starts
        let mut previous = None;
        let mut end = 0;

        for (i, &c) in source.iter().enumerate() {
            let start = end;
            end += c.len_utf16();
            if is_joiner(c) {
                continue; // "Tom Clancy's" is searched as "clancys"
            }
            if is_attached(c) {
                if let Some(last) = folded.sources.last_mut().filter(|_| gap == Mark::NONE) {
                    last.end = end;
                }
                continue;
            }

            let is_sign = matches!(c, '+' | '#') && gap == Mark::NONE; // C#, Notepad++
            if !is_sign && !chars::is_letter(c) && !chars::is_digit(c) {
                if gap == Mark::NONE {
                    gap = Mark::WORD;
                }
                if splits_title(&source, i) {
                    gap |= Mark::SEGMENT;
                }
                previous = None;
                continue;
            }

            let from = folded.chars.len();
            fold(c, &mut folded.chars);
            let length = folded.chars.len() - from;
            if length == 0 {
                continue;
            }
            let shape = if is_sign {
                previous
            } else {
                Some(Shape::of(c))
            };
            let starts_part =
                gap == Mark::NONE && starts_part(previous, shape, source.get(i + 1).copied());
            folded
                .marks
                .push(if starts_part { Mark::PART } else { gap });
            folded.marks.resize(from + length, Mark::NONE);
            folded.sources.resize(from + length, start..end);
            gap = Mark::NONE;
            previous = shape;
        }
        folded.mask = Mask::of(&folded.chars);
        folded
    }

    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    pub fn mark(&self, at: usize) -> Mark {
        self.marks[at]
    }

    /// The UTF-16 units of the original text that became this character.
    pub fn source(&self, at: usize) -> Range<usize> {
        self.sources[at].clone()
    }

    /// The words separated by single spaces, for matching whole words and phrases.
    pub fn words(&self) -> String {
        let mut words = String::with_capacity(self.chars.len() + 8);
        for (i, &c) in self.chars.iter().enumerate() {
            if i > 0 && self.marks[i].has(Mark::WORD) {
                words.push(' ');
            }
            words.push(c);
        }
        words
    }

    pub fn mask(&self) -> Mask {
        self.mask
    }

    /// Whether a word or a part of one ends before this position.
    pub fn is_word_end(&self, at: usize) -> bool {
        self.marks
            .get(at)
            .is_none_or(|mark| mark.has(Mark::ANY_START))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Lower,
    Upper,
    Digit,
    Arabic,
    OtherLetter,
}

impl Shape {
    fn of(c: char) -> Self {
        match c {
            _ if chars::is_digit(c) => Self::Digit,
            _ if chars::is_lower(c) => Self::Lower,
            _ if chars::is_upper(c) => Self::Upper,
            '\u{0600}'..='\u{06FF}' | '\u{FB50}'..='\u{FEFC}' => Self::Arabic,
            _ => Self::OtherLetter,
        }
    }
}

fn starts_part(previous: Option<Shape>, current: Option<Shape>, next: Option<char>) -> bool {
    match (previous, current) {
        (None, _) => false,
        // "OBSStudio": the last capital belongs to the word that follows.
        (Some(Shape::Upper), Some(Shape::Upper)) => next.is_some_and(chars::is_lower),
        (Some(Shape::Upper), Some(Shape::Lower)) => false,
        _ => previous != current,
    }
}

fn is_joiner(c: char) -> bool {
    matches!(
        c,
        '\'' | '\u{2019}'
            | '\u{2018}'
            | '\u{02BC}'
            | '`'
            | '\u{00B4}'
            | '\u{2122}'
            | '\u{00AE}'
            | '\u{00A9}'
    )
}

/// Accents, vowel signs, the tatweel stretch and invisible formatting: part of the letter before them.
fn is_attached(c: char) -> bool {
    c == '\u{0640}' || chars::is_mark_or_format(c)
}

fn splits_title(source: &[char], i: usize) -> bool {
    match source[i] {
        ':' | '(' | ')' | '[' | ']' | '|' | '\u{2013}' | '\u{2014}' | '/' => true,
        '-' => i > 0 && source[i - 1] == ' ',
        _ => false,
    }
}

fn fold(c: char, to: &mut Vec<char>) {
    match c {
        _ if c.is_ascii() => to.push(c.to_ascii_lowercase()),
        'ß' | 'ẞ' => to.extend(['s', 's']),
        'æ' | 'Æ' => to.extend(['a', 'e']),
        'œ' | 'Œ' => to.extend(['o', 'e']),
        'ø' | 'Ø' => to.push('o'),
        'đ' | 'Đ' | 'ð' | 'Ð' => to.push('d'),
        'þ' | 'Þ' => to.extend(['t', 'h']),
        'ł' | 'Ł' => to.push('l'),
        'ı' => to.push('i'),
        'ς' => to.push('σ'),
        _ if chars::is_digit(c) => to.push(chars::ascii_digit(c)), // Arabic-Indic and other digits
        // Compatibility decomposition takes accents and hamzas off and undoes ligatures and presentation forms.
        _ => to.extend(
            [c].into_iter()
                .nfkd()
                .filter(|&part| chars::is_letter(part) || chars::is_digit(part))
                .map(unify),
        ),
    }
}

fn unify(part: char) -> char {
    match part {
        'ى' | 'ی' => 'ي', // alef maksura, Persian yeh
        'ة' => 'ه',
        'ک' => 'ك',
        'ٱ' => 'ا',
        // Katakana to Hiragana: what is typed stays Hiragana until it is converted.
        'ァ'..='ヶ' => char::from_u32(part as u32 - 0x60).unwrap_or(part),
        _ => chars::to_lower(part),
    }
}
