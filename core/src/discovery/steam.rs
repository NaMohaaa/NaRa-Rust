use crate::chars;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

/// Nothing Steam writes is nested deeper than a few levels. A damaged file must not lead anywhere near the end of the stack.
const DEEPEST: usize = 64;

/// Valve's text format of .vdf and .acf files: `"key" "value"` pairs and `"key" { … }` blocks. Keys ignore case.
#[derive(Debug, Default)]
pub struct KeyValues {
    values: HashMap<String, String>,
    /// In the order of the file. `places` knows where each name is.
    children: Vec<KeyValues>,
    places: HashMap<String, usize>,
}

enum Token {
    Open,
    Close,
    Text(String),
}

impl KeyValues {
    pub fn value(&self, key: &str) -> Option<&str> {
        self.values.get(&chars::upper(key)).map(String::as_str)
    }

    pub fn child(&self, key: &str) -> Option<&Self> {
        self.children.get(*self.places.get(&chars::upper(key))?)
    }

    pub fn children(&self) -> &[Self] {
        &self.children
    }

    /// Reads as much as is well-formed; a truncated file yields what came before the damage.
    pub fn parse(text: &str) -> Self {
        let mut rest = text;
        // The blocks that are open, each with the name it will have in the one around it.
        let mut open: Vec<(Option<String>, Self)> = Vec::new();
        let mut current = Self::default();
        let mut key: Option<String> = None;
        while let Some(token) = next(&mut rest) {
            match token {
                Token::Open if open.len() == DEEPEST => break,
                Token::Open => open.push((key.take(), std::mem::take(&mut current))),
                Token::Close => {
                    key = None;
                    current = close(&mut open, current);
                }
                Token::Text(text) => match key.take() {
                    None => key = Some(text),
                    // The first of two values counts.
                    Some(key) => {
                        current.values.entry(chars::upper(&key)).or_insert(text);
                    }
                },
            }
        }
        while !open.is_empty() {
            current = close(&mut open, current);
        }
        current
    }

    /// The last of two blocks with the same name counts.
    fn insert(&mut self, key: &str, child: Self) {
        match self.places.entry(chars::upper(key)) {
            Entry::Occupied(place) => self.children[*place.get()] = child,
            Entry::Vacant(place) => {
                place.insert(self.children.len());
                self.children.push(child);
            }
        }
    }
}

/// Puts a finished block into the one around it, which it returns. A brace too many changes nothing.
fn close(open: &mut Vec<(Option<String>, KeyValues)>, finished: KeyValues) -> KeyValues {
    let Some((key, mut around)) = open.pop() else {
        return finished;
    };
    if let Some(key) = key {
        around.insert(&key, finished);
    }
    around
}

fn next(rest: &mut &str) -> Option<Token> {
    loop {
        *rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{FEFF}');
        if !rest.starts_with("//") {
            break;
        }
        *rest = rest.find('\n').map_or("", |end| &rest[end..]);
    }
    let text = *rest;
    match text.chars().next()? {
        '{' => {
            *rest = &text[1..];
            Some(Token::Open)
        }
        '}' => {
            *rest = &text[1..];
            Some(Token::Close)
        }
        '"' => {
            let mut value = String::new();
            let mut inside = text[1..].chars();
            while let Some(c) = inside.next().filter(|&c| c != '"') {
                // A backslash at the very end stands for itself.
                value.push(if c == '\\' {
                    inside.next().unwrap_or(c)
                } else {
                    c
                });
            }
            *rest = inside.as_str();
            Some(Token::Text(value))
        }
        _ => {
            let end = text
                .find(|c: char| c.is_whitespace() || matches!(c, '{' | '}' | '"'))
                .unwrap_or(text.len());
            *rest = &text[end..];
            Some(Token::Text(text[..end].to_owned()))
        }
    }
}
