use super::{Update, UpdateError, Version, notes};
use crate::log;
use crate::pattern::Pattern;
use serde_json::Value;
use url::Url;

pub const LARGEST_SETUP: u64 = 500 * 1024 * 1024;

/// Where updates come from, and which answers from there count.
#[derive(Clone, Copy, Debug)]
pub struct Feed {
    /// On GitHub: "NaMohaaa/NEXUS".
    pub repository: &'static str,
}

impl Feed {
    /// For people, when the update does not work.
    pub fn download_page(&self) -> String {
        format!("https://github.com/{}/releases/latest", self.repository)
    }

    pub(super) fn latest_release(&self) -> Result<Url, UpdateError> {
        let repository = self.repository;
        let address = format!("https://api.github.com/repos/{repository}/releases/latest");
        Url::parse(&address).map_err(|_| UpdateError::NotGitHub)
    }

    /// The release in GitHub's answer if this NaRa can use it. It is an error when the answer is not a release at all.
    pub fn parse(&self, json: &[u8], current: Version) -> Result<Option<Update>, UpdateError> {
        let not_a_release = |_| UpdateError::NotGitHub;
        let release: Value = serde_json::from_slice(json).map_err(not_a_release)?;
        let tag = text(&release, "tag_name").ok_or(UpdateError::NotGitHub)?;
        let is_set = |name| release.get(name) == Some(&Value::Bool(true));
        if is_set("draft") || is_set("prerelease") {
            return Ok(None);
        }
        let Some(version) = Version::parse(tag).filter(|&version| version > current) else {
            return Ok(None);
        };
        let update = self.setup_of(&release, tag, version);
        if update.is_none() {
            log::warn(format_args!(
                "Version {version} is out, but without a setup that can be checked"
            ));
        }
        Ok(update)
    }

    fn setup_of(&self, release: &Value, tag: &str, version: Version) -> Option<Update> {
        let file_name = file_name_of(version);
        // Known in advance, so an answer can only confirm it and never point somewhere else.
        let repository = self.repository;
        let address =
            format!("https://github.com/{repository}/releases/download/{tag}/{file_name}");
        let mut assets = release.get("assets")?.as_array()?.iter();
        let asset = assets.find(|asset| text(asset, "name") == Some(&file_name))?;
        if !text(asset, "browser_download_url")?.eq_ignore_ascii_case(&address) {
            return None;
        }
        let sha256 = DIGEST.group(text(asset, "digest")?)?.to_ascii_lowercase();
        let size = asset.get("size")?.as_u64()?;
        if !(1..=LARGEST_SETUP).contains(&size) {
            return None;
        }
        Some(Update {
            version,
            notes: notes::to_text(text(release, "body").unwrap_or("")),
            file_name,
            address: Url::parse(&address).ok()?,
            size,
            sha256,
        })
    }
}

/// A release also carries the same file as NEXUS-Setup-….exe, for whoever still has NEXUS.
fn file_name_of(version: Version) -> String {
    format!("NaRa-Setup-{version}.exe")
}

pub fn version_of_file(file_name: &str) -> Option<Version> {
    Version::parse(SETUP_NAME.group(file_name)?)
}

/// GitHub hands downloads over to its storage. Nobody else may take part in that.
pub(super) fn is_allowed_redirect(address: &Url) -> bool {
    let is_within = |host: &str, domain: &str| {
        host.strip_suffix(domain)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    };
    address.scheme() == "https"
        && address.port().is_none()
        && address.username().is_empty()
        && address.password().is_none()
        && address
            .host_str()
            .is_some_and(|h| is_within(h, "github.com") || is_within(h, "githubusercontent.com"))
}

fn text<'a>(parent: &'a Value, name: &str) -> Option<&'a str> {
    parent.get(name)?.as_str()
}

static DIGEST: Pattern = Pattern::case_sensitive(&[r"^sha256:([0-9a-fA-F]{64})\z"]);
static SETUP_NAME: Pattern = Pattern::new(&[r"^(?:NaRa|NEXUS)-Setup-(.+)\.exe\z"]);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_patterns_compile() {
        assert!(DIGEST.compiles() && SETUP_NAME.compiles());
    }

    #[test]
    fn redirects_stay_with_github() {
        for (address, is_allowed) in [
            ("https://release-assets.githubusercontent.com/a?b", true),
            ("https://objects.githubusercontent.com/a", true),
            ("https://github.com/a", true),
            ("https://github.com:443/a", true),
            ("https://codeload.GITHUB.com/a", true),
            ("http://objects.githubusercontent.com/a", false),
            ("https://objects.githubusercontent.com:8443/a", false),
            ("https://user@objects.githubusercontent.com/a", false),
            ("https://:word@objects.githubusercontent.com/a", false),
            ("https://evilgithub.com/a", false),
            ("https://github.com.example.com/a", false),
            ("https://github.com./a", false),
            ("https://github.io/a", false),
            ("https://127.0.0.1/a", false),
            ("ftp://github.com/a", false),
            ("file://github.com/a", false),
        ] {
            let parsed = Url::parse(address);
            let answer = parsed.is_ok_and(|address| is_allowed_redirect(&address));
            assert_eq!(answer, is_allowed, "{address}");
        }
    }

    #[test]
    fn versions_of_files() {
        let version = |name| version_of_file(name).map(|v| v.to_string());
        assert_eq!(version("NaRa-Setup-1.2.0.exe"), Some("1.2.0".into()));
        assert_eq!(version("nexus-setup-1.2.0.EXE"), Some("1.2.0".into()));
        for other in ["NaRa-Setup-1.2.0.exe.part", "NaRa-Setup-x.exe", "a.exe"] {
            assert_eq!(version(other), None, "{other}");
        }
    }
}
