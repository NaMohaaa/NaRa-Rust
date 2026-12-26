use crate::chars;
use std::fmt;

/// A shortcut that works everywhere in Windows, stored as text such as "Alt+Space" or "Ctrl+Shift+K".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Hotkey {
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub win: bool,
    /// The virtual key code of Windows.
    pub key: u8,
}

const F1: u8 = 0x70;
const F24: u8 = 0x87;

const NAMED: [(&str, u8); 25] = [
    ("Space", 0x20),
    ("Tab", 0x09),
    ("Enter", 0x0D),
    ("Backspace", 0x08),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("Home", 0x24),
    ("End", 0x23),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("`", 0xC0),
    ("-", 0xBD),
    ("=", 0xBB),
    ("[", 0xDB),
    ("]", 0xDD),
    ("\\", 0xDC),
    (";", 0xBA),
    ("'", 0xDE),
    (",", 0xBC),
    (".", 0xBE),
    ("/", 0xBF),
];

impl Hotkey {
    /// `None` when Windows or the user could not work with it: it takes Ctrl, Alt or Win and a real key, or a function key. Shift
    /// alone would swallow typing.
    pub fn parse(text: &str) -> Option<Self> {
        let mut hotkey = Self::default();
        for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match chars::lower(part).as_str() {
                "alt" => hotkey.alt = true,
                "ctrl" | "control" => hotkey.ctrl = true,
                "shift" => hotkey.shift = true,
                "win" | "windows" => hotkey.win = true,
                _ if hotkey.key != 0 => return None,
                _ => hotkey.key = key(part)?,
            }
        }
        let is_function_key = (F1..=F24).contains(&hotkey.key);
        (is_function_key || hotkey.key != 0 && (hotkey.alt || hotkey.ctrl || hotkey.win))
            .then_some(hotkey)
    }
}

fn key(name: &str) -> Option<u8> {
    let named = NAMED
        .iter()
        .find(|(n, _)| chars::same_ignoring_case(n, name));
    match name.as_bytes() {
        _ if named.is_some() => named.map(|(_, key)| *key),
        [c] if c.is_ascii_alphanumeric() => Some(c.to_ascii_uppercase()),
        [b'F' | b'f', number @ ..] if (1..=2).contains(&number.len()) => {
            let number: u8 = name[1..].trim_ascii().parse().ok()?;
            (1..=24).contains(&number).then(|| F1 - 1 + number)
        }
        _ => None,
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (is_held, name) in [
            (self.win, "Win+"),
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
        ] {
            if is_held {
                f.write_str(name)?;
            }
        }
        match NAMED.iter().find(|(_, key)| *key == self.key) {
            Some((name, _)) => f.write_str(name),
            None if (F1..=F24).contains(&self.key) => write!(f, "F{}", self.key - F1 + 1),
            None => write!(f, "{}", char::from(self.key)),
        }
    }
}
