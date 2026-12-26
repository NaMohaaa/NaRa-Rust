use super::text::take;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonStartMenu, FOLDERID_CommonStartup, FOLDERID_Desktop, FOLDERID_Documents,
    FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_ProgramData, FOLDERID_ProgramFiles,
    FOLDERID_ProgramFilesX86, FOLDERID_PublicDesktop, FOLDERID_RoamingAppData, FOLDERID_StartMenu,
    FOLDERID_Startup, FOLDERID_Windows, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
};
use windows::core::GUID;

/// Folders of Windows. They are asked for by their id because users move them: a desktop can be in OneDrive, under a name in any
/// language. They are asked for each time, since that can happen while NaRa runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    Desktop,
    PublicDesktop,
    StartMenu,
    CommonStartMenu,
    Startup,
    CommonStartup,
    ProgramFiles,
    ProgramFilesX86,
    LocalAppData,
    RoamingAppData,
    ProgramData,
    Windows,
    Documents,
    Profile,
}

impl Folder {
    fn id(self) -> GUID {
        match self {
            Self::Desktop => FOLDERID_Desktop,
            Self::PublicDesktop => FOLDERID_PublicDesktop,
            Self::StartMenu => FOLDERID_StartMenu,
            Self::CommonStartMenu => FOLDERID_CommonStartMenu,
            Self::Startup => FOLDERID_Startup,
            Self::CommonStartup => FOLDERID_CommonStartup,
            Self::ProgramFiles => FOLDERID_ProgramFiles,
            Self::ProgramFilesX86 => FOLDERID_ProgramFilesX86,
            Self::LocalAppData => FOLDERID_LocalAppData,
            Self::RoamingAppData => FOLDERID_RoamingAppData,
            Self::ProgramData => FOLDERID_ProgramData,
            Self::Windows => FOLDERID_Windows,
            Self::Documents => FOLDERID_Documents,
            Self::Profile => FOLDERID_Profile,
        }
    }

    pub fn path(self) -> Option<String> {
        path_of(&self.id())
    }

    /// The Start menus of the user and of the PC. Most shortcuts are in their "Programs", but Windows lists those beside it too.
    pub fn start_menus() -> Vec<String> {
        distinct([Self::StartMenu.path(), Self::CommonStartMenu.path()])
    }
}

/// Where the programs of Windows itself are.
pub fn system_folder() -> String {
    let windows = Folder::Windows.path();
    format!(r"{}\System32", windows.as_deref().unwrap_or(r"C:\Windows"))
}

/// Those that there are, each of them once.
pub(crate) fn distinct(paths: impl IntoIterator<Item = Option<String>>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for path in paths.into_iter().flatten() {
        if !all
            .iter()
            .any(|p| nara_core::chars::same_ignoring_case(p, &path))
        {
            all.push(path);
        }
    }
    all
}

pub(crate) fn path_of(id: &GUID) -> Option<String> {
    // It answers even when the folder is on a drive that is away.
    // SAFETY: the id lives as long as the call, and `take` frees the answer.
    let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None) }.ok()?;
    let path = take(path)?;
    let path = path.trim_end_matches('\\');
    (!path.is_empty()).then(|| path.to_owned())
}

/// `{6D809377-…}\obs-studio\bin\64bit\obs64.exe` as a full path. `None` for a text that is not of this form.
pub fn expand_guid_prefix(text: &str) -> Option<String> {
    let (id, rest) = text.strip_prefix('{')?.split_once("}\\")?;
    let is_id = id.len() == 36
        && id.char_indices().all(|(at, c)| match at {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        });
    if !is_id || rest.is_empty() {
        return None;
    }
    let id = u128::from_str_radix(&id.replace('-', ""), 16).ok()?;
    Some(format!(r"{}\{rest}", path_of(&GUID::from_u128(id))?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_folders_are_where_windows_says() {
        assert_eq!(Folder::Windows.path(), std::env::var("SystemRoot").ok());
        assert_eq!(
            Folder::LocalAppData.path(),
            std::env::var("LOCALAPPDATA").ok()
        );
        assert!(!Folder::start_menus().is_empty());
    }

    #[test]
    fn a_folder_id_at_the_start_is_filled_in() {
        let found = expand_guid_prefix(r"{F38BF404-1D43-42F2-9305-67DE0B28FC23}\regedit.exe");
        assert_eq!(found, Folder::Windows.path().map(|w| w + r"\regedit.exe"));
        for text in [
            "{1}\\a",
            "{F38BF404-1D43-42F2-9305-67DE0B28FC23}",
            "a",
            "{",
            "{ü}\\a",
        ] {
            assert_eq!(expand_guid_prefix(text), None, "{text}");
        }
    }
}
