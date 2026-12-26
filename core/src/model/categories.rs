use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The categories that NaRa knows from the start, in the order they are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Category {
    Games,
    Creative,
    Development,
    Media,
    Communication,
    Internet,
    Productivity,
    Hardware,
    Utilities,
    Windows,
    #[default]
    Other,
}

impl Category {
    pub const ALL: [Self; 11] = [
        Self::Games,
        Self::Creative,
        Self::Development,
        Self::Media,
        Self::Communication,
        Self::Internet,
        Self::Productivity,
        Self::Hardware,
        Self::Utilities,
        Self::Windows,
        Self::Other,
    ];

    /// The id in the files. The one of "Windows" is "system".
    pub fn id(self) -> &'static str {
        match self {
            Self::Games => "games",
            Self::Creative => "creative",
            Self::Development => "development",
            Self::Media => "media",
            Self::Communication => "communication",
            Self::Internet => "internet",
            Self::Productivity => "productivity",
            Self::Hardware => "hardware",
            Self::Utilities => "utilities",
            Self::Windows => "system",
            Self::Other => "other",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }

    /// The English name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Games => "Games",
            Self::Creative => "Creative",
            Self::Development => "Development",
            Self::Media => "Media",
            Self::Communication => "Communication",
            Self::Internet => "Internet",
            Self::Productivity => "Productivity",
            Self::Hardware => "Hardware",
            Self::Utilities => "Utilities",
            Self::Windows => "Windows",
            Self::Other => "Other",
        }
    }

    /// A character of the Segoe Fluent Icons font.
    pub fn glyph(self) -> char {
        match self {
            Self::Games => '\u{E7FC}',
            Self::Creative => '\u{E790}',
            Self::Development => '\u{E943}',
            Self::Media => '\u{E8D6}',
            Self::Communication => '\u{E8BD}',
            Self::Internet => '\u{E774}',
            Self::Productivity => '\u{E8A5}',
            Self::Hardware => '\u{E950}',
            Self::Utilities => '\u{E90F}',
            Self::Windows => '\u{E770}',
            Self::Other => '\u{E71D}',
        }
    }
}

impl Serialize for Category {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(self.id())
    }
}

/// An id from a later version is "other" until the next scan.
impl<'de> Deserialize<'de> for Category {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        Ok(Self::from_id(&String::deserialize(from)?).unwrap_or_default())
    }
}
