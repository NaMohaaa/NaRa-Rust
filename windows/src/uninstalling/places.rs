use crate::discovery::game_libraries;
use crate::system::{Folder, Hive, Key, distinct, parent, path_of};
use nara_core::own_name;
use nara_core::storage::Paths;
use nara_core::uninstalling::{ProtectedPlaces, RegistryPlaces, canonical};
use std::env;
use windows::Win32::UI::Shell::{
    FOLDERID_Contacts, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads,
    FOLDERID_Favorites, FOLDERID_Fonts, FOLDERID_Links, FOLDERID_LocalAppDataLow, FOLDERID_Music,
    FOLDERID_Objects3D, FOLDERID_Pictures, FOLDERID_ProgramFilesCommon,
    FOLDERID_ProgramFilesCommonX86, FOLDERID_ProgramFilesX64, FOLDERID_Public, FOLDERID_SavedGames,
    FOLDERID_SavedSearches, FOLDERID_SkyDrive, FOLDERID_UserProfiles, FOLDERID_UserProgramFiles,
    FOLDERID_UserProgramFilesCommon, FOLDERID_Videos,
};
use windows::core::GUID;

/// Every place that is looked at, or that NaRa keeps its hands off. Tests build their own; only `of_this_pc` names real ones.
#[derive(Clone, Debug)]
pub struct UninstallPlaces {
    pub folders: ProtectedPlaces,
    pub registry: RegistryPlaces,
    /// Folders whose shortcuts are looked at, with everything below them.
    pub shortcut_folders: Vec<String>,
    /// Folders whose own shortcuts are looked at, but not those in folders inside: the desktop also holds the user's folders.
    pub flat_shortcut_folders: Vec<String>,
    /// Where the saved entries of the registry go.
    pub backup_folder: String,
}

const PERSONAL: [GUID; 14] = [
    FOLDERID_Desktop,
    FOLDERID_Documents,
    FOLDERID_Downloads,
    FOLDERID_Pictures,
    FOLDERID_Music,
    FOLDERID_Videos,
    FOLDERID_SavedGames,
    FOLDERID_Favorites,
    FOLDERID_Contacts,
    FOLDERID_Links,
    FOLDERID_SavedSearches,
    FOLDERID_Objects3D,
    FOLDERID_Public,
    FOLDERID_SkyDrive,
];

/// Those that there are, in plain spelling, but no drive as a whole.
fn present(paths: impl IntoIterator<Item = Option<String>>) -> Vec<String> {
    let plain = paths.into_iter().map(|path| canonical(&path?));
    distinct(plain.map(|path| path.filter(|path| path.len() > 3)))
}

fn below(folder: Option<&String>, name: &str) -> Option<String> {
    folder.map(|folder| format!(r"{folder}\{name}"))
}

impl UninstallPlaces {
    pub fn of_this_pc(paths: &Paths) -> Self {
        let (local, roaming) = (Folder::LocalAppData.path(), Folder::RoamingAppData.path());
        let profile = Folder::Profile.path();
        let app_data = local.as_deref().and_then(parent);
        let low =
            path_of(&FOLDERID_LocalAppDataLow).or_else(|| below(app_data.as_ref(), "LocalLow"));
        let programs = below(local.as_ref(), "Programs");
        let program_roots = present([
            Folder::ProgramFiles.path(),
            Folder::ProgramFilesX86.path(),
            programs.clone(),
            path_of(&FOLDERID_ProgramFilesX64),
            env::var("ProgramW6432").ok(),
        ]);
        let data_roots = present([
            roaming.clone(),
            local.clone(),
            low.clone(),
            Folder::ProgramData.path(),
        ]);
        let start_menus = Folder::start_menus();
        let archive = paths.shortcut_archive.to_str().map(str::to_owned);
        let documents = archive.as_deref().and_then(parent);
        let own_program = env::current_exe().ok();
        let own_program = own_program.and_then(|exe| parent(exe.to_str()?));

        let mut shared = vec![
            path_of(&FOLDERID_UserProgramFiles),
            path_of(&FOLDERID_UserProgramFilesCommon),
        ];
        shared.extend(game_libraries().into_iter().map(Some));

        let mut sealed = vec![
            Folder::Windows.path(),
            path_of(&FOLDERID_ProgramFilesCommon),
            path_of(&FOLDERID_ProgramFilesCommonX86),
            path_of(&FOLDERID_Fonts),
            paths.root().to_str().map(str::to_owned),
            documents.clone(),
            own_program,
            env::temp_dir().to_str().map(str::to_owned),
            below(local.as_ref(), "Packages"),
            below(local.as_ref(), "Temp"),
            below(low.as_ref(), "Temp"),
        ];
        // Under every name it has ever had, so that one version does not take another apart.
        for name in own_name::ALL {
            sealed.push(below(local.as_ref(), name));
            sealed.push(below(programs.as_ref(), name));
        }
        sealed.extend(data_roots.iter().map(|root| below(Some(root), "Microsoft")));
        sealed.extend(start_menus.iter().cloned().map(Some));

        let users = path_of(&FOLDERID_UserProfiles);
        let folders = ProtectedPlaces {
            program_roots,
            data_roots,
            shared: present(shared),
            sealed: present(sealed),
            personal: present(personal_folders(profile.as_ref())),
            users: users.or_else(|| profile.as_deref().and_then(parent)),
            profile,
            app_data,
        };
        let quick_launch = below(
            roaming.as_ref(),
            r"Microsoft\Internet Explorer\Quick Launch",
        );
        let mut shortcut_folders = start_menus;
        shortcut_folders.extend(present([quick_launch]));
        Self {
            folders,
            registry: registry(),
            shortcut_folders,
            flat_shortcut_folders: present([
                Folder::Desktop.path(),
                Folder::PublicDesktop.path(),
                archive,
            ]),
            backup_folder: below(documents.as_ref(), "Removed apps").unwrap_or_default(),
        }
    }
}

fn registry() -> RegistryPlaces {
    const ROOTS: [&str; 3] = [
        r"HKEY_LOCAL_MACHINE\SOFTWARE",
        r"HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node",
        r"HKEY_CURRENT_USER\Software",
    ];
    let each = |names: &[&str]| {
        let keys = ROOTS.iter().flat_map(|root| {
            names
                .iter()
                .map(move |name| format!(r"{root}\Microsoft\Windows\CurrentVersion\{name}"))
        });
        keys.collect()
    };
    RegistryPlaces {
        uninstall: each(&["Uninstall"]),
        app_paths: each(&["App Paths"]),
        run: each(&["Run", "RunOnce"]),
        software: ROOTS[2].to_owned(),
    }
}

fn personal_folders(profile: Option<&String>) -> Vec<Option<String>> {
    let mut folders: Vec<_> = PERSONAL.iter().map(path_of).collect();
    for name in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        folders.push(env::var(name).ok());
    }
    let accounts = Key::open(Hive::CurrentUser, r"Software\Microsoft\OneDrive\Accounts");
    if let Some(accounts) = accounts {
        for name in accounts.sub_key_names() {
            let account = accounts.sub_key(&name);
            folders.push(account.and_then(|account| account.text("UserFolder")));
        }
    }
    folders.push(below(profile, "OneDrive"));
    folders
}
