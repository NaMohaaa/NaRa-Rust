use sha2::{Digest as _, Sha256};
use std::fmt::Write;

/// Builds short fingerprints out of names, sizes and times, the same ones as the C# version.
#[derive(Default)]
pub struct Digest(Sha256);

impl Digest {
    pub fn text(self, text: Option<&str>) -> Self {
        let Some(text) = text else {
            return self.number(-1);
        };
        let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        // The length keeps ("ab", "c") and ("a", "bc") apart.
        let mut next = self.number(units.len() as i64 / 2);
        next.0.update(&units);
        next
    }

    pub fn number(mut self, number: i64) -> Self {
        self.0.update(number.to_le_bytes());
        self
    }

    pub fn finish(self) -> String {
        hex(&self.0.finalize()[..12])
    }
}

/// Twelve characters that identify a text; used for the ids of apps.
pub fn short_id(text: &str) -> String {
    hex(&Sha256::digest(text)[..6])
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}"); // writing to a String cannot fail
        text
    })
}
