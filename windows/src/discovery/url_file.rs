use super::registry::parse_number;
use crate::system::{decode, expand};
use nara_core::chars::same_ignoring_case;
use nara_core::log;
use std::fs;

/// A shortcut to an address: a text file with `URL=`, `IconFile=` and `IconIndex=`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UrlFile {
    pub url: String,
    pub icon_path: Option<String>,
    pub icon_index: i32,
}

impl UrlFile {
    /// `None` when it cannot be read or has no address.
    pub fn read(path: &str) -> Option<Self> {
        fs::read(path)
            .inspect_err(|e| log::warn(format_args!("Unreadable internet shortcut {path}: {e}")))
            .ok()
            .and_then(|bytes| Self::parse(&decode(&bytes)))
    }

    fn parse(text: &str) -> Option<Self> {
        let (mut url, mut icon_path, mut icon_index) = (None, None, 0);
        let mut is_inside = false;
        for line in text.split(['\r', '\n']).map(str::trim) {
            if line.starts_with('[') {
                is_inside = same_ignoring_case(line, "[InternetShortcut]");
                continue;
            }
            let Some((name, value)) = line.split_once('=').filter(|_| is_inside) else {
                continue;
            };
            let (name, value) = (name.trim_end(), value.trim());
            if same_ignoring_case(name, "URL") {
                url.get_or_insert(value);
            } else if same_ignoring_case(name, "IconFile") {
                icon_path = icon_path.or_else(|| expand(value));
            } else if same_ignoring_case(name, "IconIndex") {
                icon_index = parse_number(value).unwrap_or(0);
            }
        }
        Some(Self {
            url: url.filter(|url| !url.is_empty())?.to_owned(),
            icon_path,
            icon_index,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_section_counts() {
        let text = "[Other]\r\nURL=https://wrong.example\r\n[internetshortcut]\r\n url = steam://rungameid/1 \r\nURL=second\r\nIconFile=\"C:\\a b.ico\"\r\nIconIndex=-3\r\n[More]\r\nIconIndex=9";
        let expected = UrlFile {
            url: "steam://rungameid/1".into(),
            icon_path: Some(r"C:\a b.ico".into()),
            icon_index: -3,
        };
        assert_eq!(UrlFile::parse(text), Some(expected));
        for text in [
            "",
            "URL=https://a.example",
            "[InternetShortcut]\nURL=",
            "[InternetShortcut]\n=a",
        ] {
            assert_eq!(UrlFile::parse(text), None, "{text}");
        }
    }
}
