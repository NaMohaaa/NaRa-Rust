//! Findings as the real sources deliver them.

#![allow(dead_code)] // every test file uses only a part

use nara_core::model::*;

fn started(kind: LaunchKind, target: &str) -> Option<LaunchSpec> {
    Some(LaunchSpec::new(kind, target))
}

fn shortcut(source: Source, file: String, name: &str, target: &str) -> AppCandidate {
    AppCandidate {
        launch: started(LaunchKind::ShellItem, &file),
        origin_path: Some(file),
        target_path: Some(target.into()),
        ..AppCandidate::new(source, name)
    }
}

pub fn start_menu(name: &str, target: &str) -> AppCandidate {
    shortcut(
        Source::StartMenu,
        format!(r"C:\Start\{name}.lnk"),
        name,
        target,
    )
}

pub fn start_menu_in(folder: &str, name: &str, target: &str) -> AppCandidate {
    shortcut(
        Source::StartMenu,
        format!(r"C:\Start\{folder}\{name}.lnk"),
        name,
        target,
    )
}

pub fn desktop(name: &str, target: &str) -> AppCandidate {
    shortcut(
        Source::Desktop,
        format!(r"C:\Users\me\Desktop\{name}.lnk"),
        name,
        target,
    )
}

pub fn with_arguments(candidate: AppCandidate, arguments: &str) -> AppCandidate {
    AppCandidate {
        arguments: Some(arguments.into()),
        ..candidate
    }
}

pub fn with_aumid(candidate: AppCandidate, aumid: &str) -> AppCandidate {
    AppCandidate {
        aumid: Some(aumid.into()),
        ..candidate
    }
}

pub fn by(candidate: AppCandidate, publisher: &str) -> AppCandidate {
    AppCandidate {
        publisher: Some(publisher.into()),
        ..candidate
    }
}

pub fn loose_program(name: &str, path: &str) -> AppCandidate {
    shortcut(Source::Desktop, path.into(), name, path)
}

pub fn shell_entry(name: &str, target: &str) -> AppCandidate {
    AppCandidate {
        target_path: Some(target.into()),
        launch: started(LaunchKind::AppsFolder, target),
        ..AppCandidate::new(Source::AppsFolder, name)
    }
}

pub fn packaged(name: &str, aumid: &str) -> AppCandidate {
    AppCandidate {
        aumid: Some(aumid.into()),
        package_family_name: aumid.split('!').next().map(str::to_owned),
        launch: started(LaunchKind::AppsFolder, aumid),
        ..AppCandidate::new(Source::AppsFolder, name)
    }
}

/// An uninstall entry that only adds to what others found.
pub fn registry(name: &str, icon: Option<&str>) -> AppCandidate {
    AppCandidate {
        origin_path: Some(format!(
            r"HKEY_LOCAL_MACHINE\Uninstall\{name}|{}",
            icon.unwrap_or("")
        )),
        target_path: icon.filter(|i| i.ends_with(".exe")).map(str::to_owned),
        enrich_only: true,
        ..AppCandidate::new(Source::Registry, name)
    }
}

/// An uninstall entry that makes an app if no other source has it.
pub fn registry_app(name: &str, program: &str) -> AppCandidate {
    AppCandidate {
        enrich_only: false,
        launch: started(LaunchKind::ShellItem, program),
        ..registry(name, Some(program))
    }
}

pub fn app_path(name: &str, target: &str) -> AppCandidate {
    let file = target.rsplit('\\').next().unwrap_or(target);
    AppCandidate {
        origin_path: Some(format!(r"HKEY_LOCAL_MACHINE\App Paths\{file}")),
        target_path: Some(target.into()),
        launch: started(LaunchKind::ShellItem, target),
        ..AppCandidate::new(Source::AppPaths, name)
    }
}

pub fn in_folder(name: &str, target: &str, folder: Option<&str>) -> AppCandidate {
    AppCandidate {
        origin_path: Some(target.into()),
        target_path: Some(target.into()),
        install_location: folder.map(str::to_owned),
        launch: started(LaunchKind::ShellItem, target),
        ..AppCandidate::new(Source::ProgramFolders, name)
    }
}

pub fn game(name: &str, uri: &str, folder: &str) -> AppCandidate {
    AppCandidate {
        kind: EntryKind::Game,
        origin_path: Some(format!(r"C:\Steam\steamapps\{name}.acf")),
        install_location: Some(folder.into()),
        launch: started(LaunchKind::Uri, uri),
        ..AppCandidate::new(Source::Games, name)
    }
}

pub fn manual(name: &str, target: &str, id: &str) -> AppCandidate {
    AppCandidate {
        origin_path: Some(format!("manual:{id}")),
        target_path: Some(target.into()),
        launch: started(LaunchKind::ShellItem, target),
        ..AppCandidate::new(Source::Manual, name)
    }
}

/// The same numbers in every run (xorshift).
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % limit
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}
