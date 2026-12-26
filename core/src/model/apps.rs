use super::{Category, LaunchSpec, Moment};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::ops::{BitAnd, BitOr, BitOrAssign};

/// Where an app can be found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Source {
    /// shell:AppsFolder: Store apps and every registered Start entry.
    AppsFolder,
    /// The .lnk and .url files of both Start Menu folders.
    StartMenu,
    /// .lnk, .url, .exe and .bat of both desktops, plus the shortcut archive of NaRa.
    Desktop,
    /// The Uninstall keys of the PC (64-bit and 32-bit) and of the user.
    Registry,
    /// The App Paths keys.
    AppPaths,
    /// A shallow look at Program Files, Program Files (x86), AppData and the folders the user added.
    ProgramFolders,
    /// The manifests of the Steam and Epic libraries.
    Games,
    /// Added by the user.
    Manual,
}

impl Source {
    pub const ALL: [Self; 8] = [
        Self::AppsFolder,
        Self::StartMenu,
        Self::Desktop,
        Self::Registry,
        Self::AppPaths,
        Self::ProgramFolders,
        Self::Games,
        Self::Manual,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::AppsFolder => "AppsFolder",
            Self::StartMenu => "StartMenu",
            Self::Desktop => "Desktop",
            Self::Registry => "Registry",
            Self::AppPaths => "AppPaths",
            Self::ProgramFolders => "ProgramFolders",
            Self::Games => "Games",
            Self::Manual => "Manual",
        }
    }
}

/// Several sources at once. Written as "AppsFolder, StartMenu", or as "All" or "None".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sources(u8);

impl Sources {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(u8::MAX);

    /// The number that the C# version has for a set. `None` when no source belongs to it.
    pub(crate) fn from_bits(bits: i32) -> Option<Self> {
        let known = bits.to_le_bytes()[0];
        (known != 0 || bits == 0).then_some(Self(known))
    }

    /// `None` when one of the names is none of a source.
    pub(crate) fn parse(names: &str) -> Option<Self> {
        names
            .split(',')
            .map(str::trim)
            .try_fold(Self::NONE, |sources, name| {
                let is = |known: &str| known.eq_ignore_ascii_case(name);
                let known = Source::ALL.into_iter().find(|s| is(s.name()));
                match known {
                    Some(source) => Some(sources | source),
                    None if is("All") => Some(Self::ALL),
                    None => is("None").then_some(sources),
                }
            })
    }

    pub fn has(self, source: Source) -> bool {
        self.0 & Self::from(source).0 != 0
    }

    pub fn is_none(self) -> bool {
        self == Self::NONE
    }

    pub fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    pub fn iter(self) -> impl Iterator<Item = Source> {
        Source::ALL.into_iter().filter(move |&s| self.has(s))
    }
}

impl From<Source> for Sources {
    fn from(source: Source) -> Self {
        Self(1 << source as u8)
    }
}

impl BitAnd for Sources {
    type Output = Self;
    fn bitand(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
}

impl BitOr for Sources {
    type Output = Self;
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOr<Source> for Sources {
    type Output = Self;
    fn bitor(self, source: Source) -> Self {
        Self(self.0 | Self::from(source).0)
    }
}

impl BitOrAssign<Source> for Sources {
    fn bitor_assign(&mut self, source: Source) {
        *self = *self | source;
    }
}

impl FromIterator<Source> for Sources {
    fn from_iter<I: IntoIterator<Item = Source>>(sources: I) -> Self {
        sources.into_iter().fold(Self::NONE, BitOr::bitor)
    }
}

impl Serialize for Sources {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match *self {
            Self::NONE => to.serialize_str("None"),
            Self::ALL => to.serialize_str("All"),
            some => {
                let names: Vec<_> = some.iter().map(Source::name).collect();
                to.serialize_str(&names.join(", "))
            }
        }
    }
}

impl<'de> Deserialize<'de> for Sources {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom(format!("no sources: {text}")))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntryKind {
    #[default]
    App,
    Game,
    SystemTool,
    WebLink,
    Document,
    Uninstaller,
    Helper,
}

impl EntryKind {
    /// Kept in the catalog, but not shown unless the user asks for it.
    pub fn is_helper(self) -> bool {
        matches!(
            self,
            Self::WebLink | Self::Document | Self::Uninstaller | Self::Helper
        )
    }

    pub fn is_app_or_game(self) -> bool {
        matches!(self, Self::App | Self::Game)
    }
}

/// One raw finding of one source, before merging.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppCandidate {
    pub source: Source,
    pub name: String,
    /// `None` only when `enrich_only` is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch: Option<LaunchSpec>,
    #[serde(default)]
    pub kind: EntryKind,
    /// Why it is a helper, in a word or two: "Uninstaller", "Web link".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind_reason: Option<String>,
    /// Where it was found: path of the .lnk file, of the registry key or of the manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_path: Option<String>,
    /// Full path of the program that ends up running, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_directory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aumid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_family_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_path: Option<String>,
    #[serde(default)]
    pub icon_index: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_at: Option<Moment>,
    /// Registry only: the program and arguments that remove this app, in the form of an "exe:" identity key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uninstall_key: Option<String>,
    /// Only adds to an entry that another source found; never makes one by itself.
    #[serde(default)]
    pub enrich_only: bool,
    /// The file was in use or only in the cloud, so this is just its name. An earlier result for it is better.
    #[serde(skip)]
    pub is_unread: bool,
}

impl AppCandidate {
    pub fn new(source: Source, name: impl Into<String>) -> Self {
        Self {
            source,
            name: name.into(),
            launch: None,
            kind: EntryKind::App,
            kind_reason: None,
            origin_path: None,
            target_path: None,
            arguments: None,
            working_directory: None,
            aumid: None,
            package_family_name: None,
            publisher: None,
            version: None,
            description: None,
            install_location: None,
            icon_path: None,
            icon_index: 0,
            installed_at: None,
            uninstall_key: None,
            enrich_only: false,
            is_unread: false,
        }
    }
}

/// One application, after merging everything that describes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppEntry {
    /// The same after rescans, updates of the app and reinstalls. What the user chose hangs on it.
    pub id: String,
    pub name: String,
    pub launch: LaunchSpec,
    #[serde(default)]
    pub kind: EntryKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_directory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aumid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_family_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_path: Option<String>,
    #[serde(default)]
    pub icon_index: i32,
    #[serde(default)]
    pub auto_category: Category,
    /// "aumid:…", "exe:…", "lnk:…": any that is shared means "the same app" in the next scan.
    #[serde(default)]
    pub keys: Vec<String>,
    #[serde(default)]
    pub origin_paths: Vec<String>,
    #[serde(default)]
    pub sources: Sources,
    #[serde(default)]
    pub first_seen: Moment,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_at: Option<Moment>,
}

impl AppEntry {
    pub fn new(id: impl Into<String>, name: impl Into<String>, launch: LaunchSpec) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            launch,
            kind: EntryKind::App,
            kind_reason: None,
            target_path: None,
            arguments: None,
            working_directory: None,
            aumid: None,
            package_family_name: None,
            publisher: None,
            version: None,
            description: None,
            install_location: None,
            icon_path: None,
            icon_index: 0,
            auto_category: Category::Other,
            keys: Vec::new(),
            origin_paths: Vec::new(),
            sources: Sources::NONE,
            first_seen: Moment::default(),
            installed_at: None,
        }
    }

    pub fn is_packaged(&self) -> bool {
        self.package_family_name.is_some()
    }
}

/// Everything that was found. Can be made again at any time, and never holds what the user chose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    /// 0 when the file does not say, which is none that can be read.
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub last_scan: Moment,
    #[serde(default)]
    pub entries: Vec<AppEntry>,
}

impl Catalog {
    pub const CURRENT_SCHEMA: u32 = 1;
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            schema: Self::CURRENT_SCHEMA,
            last_scan: Moment::default(),
            entries: Vec::new(),
        }
    }
}
