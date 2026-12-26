use super::Document;
use super::fold::{FoldedText, Mark, Mask};

/// Path finding looks at the first 64 characters of a name: one machine word of positions.
pub const WINDOW: usize = u64::BITS as usize;

/// Everything about a document that can be worked out before the user types.
pub struct IndexedDocument {
    pub id: String,
    pub display_name: String,
    pub boost: f64,
    pub name: FoldedText,
    /// One bit for each character of the window that begins a word or a part of one.
    pub name_starts: u64,
    /// With whole words only ("dr" for DaVinci Resolve) and, when different, with parts of words too ("dvr").
    pub acronyms: Vec<Acronym>,
    pub fields: FieldText,
}

impl IndexedDocument {
    pub fn new(source: Document) -> Self {
        let fields = FieldText::new(&source);
        let name = FoldedText::new(&source.name);
        let starts = name
            .marks()
            .iter()
            .take(WINDOW)
            .enumerate()
            .filter(|(_, mark)| mark.has(Mark::ANY_START));
        Self {
            boost: if source.boost.is_finite() {
                source.boost.clamp(0.0, 1.0)
            } else {
                0.0
            },
            name_starts: starts.fold(0, |bits, (i, _)| bits | 1 << i),
            acronyms: Acronym::all_of(&name),
            id: source.id,
            display_name: source.name,
            name,
            fields,
        }
    }
}

/// Keywords, publisher and category in one text, so that one search covers them all.
pub struct FieldText {
    chars: Vec<char>,
    marks: Vec<Mark>,
    mask: Mask,
    publisher_at: usize,
    category_at: usize,
}

impl FieldText {
    /// Never part of a query, so no match runs from one field into the next.
    const SEPARATOR: char = '\0';

    fn new(source: &Document) -> Self {
        let mut fields = Self {
            chars: Vec::new(),
            marks: Vec::new(),
            mask: Mask::default(),
            publisher_at: 0,
            category_at: 0,
        };
        source
            .keywords
            .iter()
            .for_each(|keyword| fields.add(keyword));
        fields.publisher_at = fields.chars.len();
        fields.add(source.publisher.as_deref().unwrap_or_default());
        fields.category_at = fields.chars.len();
        fields.add(source.category.as_deref().unwrap_or_default());
        fields
    }

    fn add(&mut self, field: &str) {
        let folded = FoldedText::new(field);
        if folded.len() == 0 {
            return;
        }
        self.chars.extend_from_slice(folded.chars());
        self.chars.push(Self::SEPARATOR);
        self.marks.extend_from_slice(folded.marks());
        self.marks.push(Mark::WORD); // the separator ends the last word
        self.mask |= folded.mask();
    }

    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    pub fn mask(&self) -> Mask {
        self.mask
    }

    /// A keyword says more about the app than its publisher, and that more than its category.
    pub fn weight_at(&self, position: usize) -> f64 {
        match position {
            _ if position < self.publisher_at => 0.6,
            _ if position < self.category_at => 0.45,
            _ => 0.3,
        }
    }
}

/// Initials of a name with where they are: "Call of Duty: Black Ops 6" is "codbo6".
#[derive(Default)]
pub struct Acronym {
    chars: Vec<char>,
    positions: Vec<usize>,
    segment_starts: Vec<bool>,
}

impl Acronym {
    fn all_of(name: &FoldedText) -> Vec<Self> {
        let mut all: Vec<_> = [Mark::WORD, Mark::ANY_START]
            .into_iter()
            .filter_map(|starts| Self::new(name, starts))
            .collect();
        all.dedup_by(|parts, words| parts.chars == words.chars);
        all
    }

    fn new(name: &FoldedText, starts: Mark) -> Option<Self> {
        let mut acronym = Self::default();
        for (i, (&c, &mark)) in name.chars().iter().zip(name.marks()).enumerate() {
            // Numbers count in full: people type "gta5" and "w11".
            let rest_of_number = mark == Mark::NONE
                && c.is_ascii_digit()
                && acronym
                    .positions
                    .last()
                    .is_some_and(|&last| last + 1 == i && name.chars()[last].is_ascii_digit());
            if !mark.has(starts) && !rest_of_number {
                continue;
            }
            acronym.chars.push(c);
            acronym.positions.push(i);
            // A number also starts a segment, so that "sh" finds "Silent Hill 2".
            acronym
                .segment_starts
                .push(mark.has(Mark::SEGMENT) || (c.is_ascii_digit() && !rest_of_number));
        }
        (acronym.chars.len() >= 2).then_some(acronym)
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    /// Where the initials are complete for the whole name or for one title segment ("bo6").
    pub fn find(&self, token: &[char]) -> Option<usize> {
        self.chars
            .windows(token.len())
            .enumerate()
            .find_map(|(from, initials)| {
                let is_whole = initials == token
                    && self.segment_starts[from]
                    && self
                        .segment_starts
                        .get(from + token.len())
                        .is_none_or(|&s| s);
                is_whole.then_some(from)
            })
    }

    /// Where the initials from there on stand in the name.
    pub fn positions(&self, from: usize, length: usize) -> &[usize] {
        &self.positions[from..from + length]
    }
}
