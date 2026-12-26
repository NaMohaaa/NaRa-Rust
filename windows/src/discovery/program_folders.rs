use super::candidates::{LAUNCHABLE, classified, read};
use super::listing::{Listed, add_files, created_at, files, is_folder};
use super::program_files::inspect;
use super::scanner::{BRIEF, FoundProgram, THOROUGH, best_of, folders_in, list};
use super::{Found, State, go_on};
use crate::system::{Folder, distinct, parent};
use nara_core::Cancellation;
use nara_core::catalog::{AppSource, ScanOptions};
use nara_core::chars::{ends_ignoring_case, same_ignoring_case};
use nara_core::discovery::{
    APP_DATA_THRESHOLD, ClassifierInput, Digest, EXTRA_FOLDER_THRESHOLD, ExeFacts,
    PROGRAM_FILES_THRESHOLD, classify, display_name, file_name, file_name_without_extension, score,
};
use nara_core::model::{AppCandidate, LaunchKind, LaunchSpec, Source};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// Parts of Windows, things that programs share, and stores that have a source of their own.
#[rustfmt::skip]
const SKIPPED_PROGRAMS: [&str; 23] = [
    "Common Files", "dotnet", "InstallShield Installation Information", "Internet Explorer", "Microsoft.NET", "ModifiableWindowsApps",
    "MSBuild", "Reference Assemblies", "Uninstall Information", "Windows Defender", "Windows Defender Advanced Threat Protection",
    "Windows Kits", "Windows Mail", "Windows Media Player", "Windows Multimedia Platform", "Windows NT", "Windows Photo Viewer",
    "Windows Portable Devices", "Windows Security", "Windows Sidebar", "WindowsApps", "WindowsPowerShell", "Package Cache",
];
#[rustfmt::skip]
const SKIPPED_DATA: [&str; 21] = [
    "Programs", "Temp", "Microsoft", "Packages", "Package Cache", "CrashDumps", "D3DSCache", "NuGet", "npm-cache", "npm", "pip", "NVIDIA",
    "Publishers", "ConnectedDevicesPlatform", "Comms", "VirtualStore", "Downloaded Installations", "SquirrelTemp", "Google", "assembly",
    "Apps",
];

const AT_ONCE: usize = 3;

/// Programs without a shortcut: the best guess for every folder in Program Files and AppData, and everything that can be started in
/// the folders that the user added.
pub struct ProgramFolders;

/// One folder in which a program can be installed.
struct Place {
    folder: String,
    is_data: bool,
}

impl Place {
    fn list(&self, cancellation: &Cancellation) -> Result<Vec<FoundProgram>, String> {
        let budget = if self.is_data { BRIEF } else { THOROUGH };
        list(&self.folder, budget, cancellation)
    }
}

fn places() -> Result<Vec<Place>, String> {
    let local = Folder::LocalAppData.path();
    let programs = distinct([
        Folder::ProgramFiles.path(),
        Folder::ProgramFilesX86.path(),
        local.as_ref().map(|local| format!(r"{local}\Programs")),
    ]);
    let data = distinct([local, Folder::RoamingAppData.path()]);
    let roots = programs.into_iter().map(|root| (root, false));
    let roots = roots.chain(data.into_iter().map(|root| (root, true)));
    let mut places = Vec::new();
    for (root, is_data) in roots {
        let skipped: &[_] = if is_data {
            &SKIPPED_DATA
        } else {
            &SKIPPED_PROGRAMS
        };
        let folders = folders_in(&root)?.into_iter().filter(move |folder| {
            let name = file_name(folder);
            // "arduino-ide-updater", "canva-updater": where Electron apps put their downloads.
            !ends_ignoring_case(name, "-updater")
                && !skipped.iter().any(|s| same_ignoring_case(s, name))
        });
        places.extend(folders.map(|folder| Place { folder, is_data }));
    }
    Ok(places)
}

/// Every place with its programs, in a fixed order. This is most of the work of a scan that finds nothing new. It is spent waiting for
/// the disk, so a few are listed at a time.
fn walk(cancellation: &Cancellation) -> Result<Vec<(Place, Vec<FoundProgram>)>, String> {
    let places = places()?;
    let next = AtomicUsize::new(0);
    let work = || {
        let mut listed = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(place) = places.get(at) else {
                return Ok::<_, String>(listed);
            };
            listed.push((at, place.list(cancellation)?));
        }
    };
    let mut listed = thread::scope(|scope| {
        let workers = [(); AT_ONCE].map(|()| scope.spawn(work));
        let results = workers.map(|worker| worker.join().unwrap_or_else(|_| Err("Broken".into())));
        results.into_iter().collect::<Result<Vec<_>, _>>()
    })?
    .concat();
    listed.sort_by_key(|(at, _)| *at);
    let listed = listed.into_iter().map(|(_, programs)| programs);
    Ok(places.into_iter().zip(listed).collect())
}

impl AppSource for ProgramFolders {
    fn kind(&self) -> Source {
        Source::ProgramFolders
    }

    /// The programs themselves count. Folders in AppData change all the time for reasons that do not matter here.
    fn fingerprint(&self, options: &ScanOptions, cancellation: &Cancellation) -> State {
        let add = |digest: Digest, programs: Vec<FoundProgram>| {
            programs.iter().fold(digest, |digest, program| {
                digest
                    .text(Some(&program.path))
                    .number(program.size.cast_signed())
                    .number(program.written.cast_signed())
            })
        };
        let mut digest = Digest::default();
        for (_, programs) in walk(cancellation)? {
            digest = add(digest, programs);
        }
        let mut is_all_there = true;
        for extra in &options.extra_folders {
            // On a server or a drive that is away. The others must not suffer from it, and nothing is remembered about this state.
            if !is_folder(extra) {
                is_all_there = false;
                continue;
            }
            digest = add_files(digest, extra, &files(extra, 0, &LAUNCHABLE)?);
            for folder in folders_in(extra)? {
                digest = add(digest, list(&folder, THOROUGH, cancellation)?);
            }
        }
        Ok(is_all_there.then(|| digest.finish()))
    }

    fn scan(&self, options: &ScanOptions, cancellation: &Cancellation) -> Found {
        let mut found = Vec::new();
        for (place, programs) in walk(cancellation)? {
            go_on(cancellation)?;
            let threshold = if place.is_data {
                APP_DATA_THRESHOLD
            } else {
                PROGRAM_FILES_THRESHOLD
            };
            if let Some(best) = best_of(programs, threshold, place.is_data) {
                found.push(candidate(best, Some(place.folder)));
            }
        }
        for extra in options.extra_folders.iter().filter(|e| is_folder(e)) {
            scan_extra(extra, &mut found, cancellation)?;
        }
        Ok(found)
    }
}

fn is_program(file: &Listed) -> bool {
    ends_ignoring_case(&file.path, ".exe")
}

fn scan_extra(
    extra: &str,
    found: &mut Vec<AppCandidate>,
    cancellation: &Cancellation,
) -> Result<(), String> {
    let mut loose = files(extra, 0, &LAUNCHABLE)?;
    // Libraries beside the programs: this is the folder of one app and no collection.
    if !files(extra, 0, &[".dll"])?.is_empty() {
        let name = file_name(extra.trim_end_matches('\\')).to_owned();
        let folders: Arc<[String]> = Arc::new([name]);
        let programs = loose.extract_if(.., |file| is_program(file));
        let programs = programs.map(|file| FoundProgram {
            path: file.path,
            size: file.size,
            written: file.written,
            folders: Arc::clone(&folders),
        });
        let main = best_of(programs.collect(), EXTRA_FOLDER_THRESHOLD, false);
        found.extend(main.map(|main| candidate(main, Some(extra.to_owned()))));
    }
    for file in loose {
        go_on(cancellation)?;
        if !is_program(&file) {
            found.extend(read(&file, Source::ProgramFolders, None));
            continue;
        }
        // It stands on its own, so its own name takes the place of the folder's.
        let names = [file_name_without_extension(&file.path).to_owned()];
        let facts = inspect(&file.path);
        let facts = facts.filter(|f| score(f, &names).is_some_and(|s| s >= EXTRA_FOLDER_THRESHOLD));
        found.extend(facts.map(|facts| candidate(facts, None)));
    }
    for folder in folders_in(extra)? {
        let programs = list(&folder, THOROUGH, cancellation)?;
        let best = best_of(programs, EXTRA_FOLDER_THRESHOLD, false);
        found.extend(best.map(|best| candidate(best, Some(folder))));
    }
    Ok(())
}

fn candidate(program: ExeFacts, folder: Option<String>) -> AppCandidate {
    let folder_name = folder.as_ref().map(|f| file_name(f.trim_end_matches('\\')));
    let name = display_name(&program, folder_name);
    let path = program.path.clone();
    AppCandidate {
        installed_at: created_at(folder.as_ref().unwrap_or(&path)),
        install_location: folder,
        ..from_program(program, Source::ProgramFolders, path, name)
    }
}

pub fn from_program(
    program: ExeFacts,
    source: Source,
    origin: String,
    name: String,
) -> AppCandidate {
    let folder = parent(&program.path);
    let kind = classify(ClassifierInput {
        name: &name,
        target: Some(&program.path),
        ..Default::default()
    });
    let candidate = AppCandidate {
        launch: Some(LaunchSpec {
            working_directory: folder.clone(),
            ..LaunchSpec::new(LaunchKind::ShellItem, &program.path)
        }),
        origin_path: Some(origin),
        target_path: Some(program.path),
        working_directory: folder,
        publisher: program.company_name,
        version: program.version,
        description: program.file_description,
        ..AppCandidate::new(source, name)
    };
    classified(candidate, kind)
}
