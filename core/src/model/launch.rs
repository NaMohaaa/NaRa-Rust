use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaunchKind {
    /// Any file the shell can open: .lnk, .exe, .bat, .url … The target is a full path.
    ShellItem,
    /// An item of shell:AppsFolder. The target is its AppUserModelID or parsing name.
    AppsFolder,
    /// A protocol such as steam://rungameid/381210. The target is the URI.
    Uri,
}

/// Everything needed to start an application.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchSpec {
    pub kind: LaunchKind,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_directory: Option<String>,
}

impl LaunchSpec {
    pub fn new(kind: LaunchKind, target: impl Into<String>) -> Self {
        Self {
            kind,
            target: target.into(),
            arguments: None,
            working_directory: None,
        }
    }
}

/// A scheme of at least two characters, so that the letter of a drive is none.
pub fn looks_like_uri(text: &str) -> bool {
    text.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() >= 2
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    })
}
