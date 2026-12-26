use super::fold::{FoldedText, Mark, Mask};

const MAX_TOKENS: usize = 10;

/// One reading of what the user typed: its words, all of which a document has to match.
pub struct SearchQuery {
    /// The words run together, so "pot player" and "potplayer" both find PotPlayer.
    pub whole: SearchToken,
    /// Never empty.
    pub tokens: Vec<SearchToken>,
}

impl SearchQuery {
    /// `None` when the text holds nothing to search for.
    pub fn parse(text: &str) -> Option<Self> {
        let folded = FoldedText::new(text);
        if folded.len() == 0 {
            return None;
        }
        let starts = (0..folded.len()).filter(|&i| i == 0 || folded.mark(i).has(Mark::WORD));
        let ends = starts.clone().skip(1).chain([folded.len()]);
        let tokens = starts
            .zip(ends)
            .take(MAX_TOKENS)
            .map(|(from, to)| SearchToken::new(&folded.chars()[from..to]))
            .collect();
        Some(Self {
            whole: SearchToken::new(folded.chars()),
            tokens,
        })
    }

    /// Some Arabic letters share their key with punctuation, so an Arabic word can fall apart into single letters when read as
    /// Latin keys. Those match nearly everything and mean nothing.
    pub fn is_only_letters(&self) -> bool {
        self.tokens.iter().all(|t| t.len() == 1)
    }
}

pub struct SearchToken {
    chars: Vec<char>,
    mask: Mask,
    has_signs: bool,
}

impl SearchToken {
    fn new(chars: &[char]) -> Self {
        let is_sign = |c: &char| matches!(c, '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}');
        Self {
            chars: chars.to_vec(),
            mask: Mask::of(chars),
            has_signs: chars.iter().any(is_sign),
        }
    }

    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn mask(&self) -> Mask {
        self.mask
    }

    /// Chinese or Japanese: written without spaces, and one or two signs are a word.
    pub fn has_signs(&self) -> bool {
        self.has_signs
    }

    /// Short words are too easily turned into other short words.
    pub fn allowed_typos(&self) -> usize {
        match self.len() {
            8.. => 2,
            4.. => 1,
            _ => 0,
        }
    }
}
