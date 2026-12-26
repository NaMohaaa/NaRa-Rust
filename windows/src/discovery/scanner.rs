use super::go_on;
use super::listing::{entries, join};
use super::program_files::inspect;
use nara_core::Cancellation;
use nara_core::chars::{compare_ignoring_case, ends_ignoring_case, same_ignoring_case};
use nara_core::discovery::{ExeFacts, ProgramFile, file_name, is_structural_folder, pick_best};
use std::os::windows::fs::MetadataExt;
use std::sync::Arc;

const DEEPEST: usize = 3;
/// How many folders are looked into for one installation.
pub const THOROUGH: usize = 80;
/// Enough for a program in AppData. It rarely has many folders, unlike the data beside it.
pub const BRIEF: usize = 30;
const MOST_PROGRAMS: usize = 200;

/// These never hold the main program, but often plenty of others.
#[rustfmt::skip]
const IGNORED: [&str; 50] = [
    "__installer", "_commonredist", "_redist", "backup", "backups", "cache", "commonredist", "crashpad", "crashreporter", "doc", "docs",
    "documentation", "drivers", "examples", "installer", "installers", "integrations", "jdk", "jre", "lang", "languages", "licenses",
    "locales", "localization", "logs", "node_modules", "pending", "plugins", "prerequisites", "python", "redist", "redistributables",
    "redists", "resources", "samples", "scripts", "sdk", "support", "swiftshader", "temp", "templates", "tests", "third_party",
    "thirdparty", "tmp", "translations", "uninstall", "update", "updater", "updates",
];
/// Chromium leaves them in every profile it keeps: what is below is somebody's data and no program.
const PROFILE_MARKS: [&str; 3] = ["GPUCache", "Local Storage", "Code Cache"];

fn is_one_of(name: &str, names: &[&str]) -> bool {
    names.iter().any(|n| same_ignoring_case(n, name))
}

/// A program with the names of the folders it was found in, outermost first.
#[derive(Clone, Debug)]
pub struct FoundProgram {
    pub path: String,
    pub size: u64,
    pub written: u64,
    pub folders: Arc<[String]>,
}

/// A look into an installation that is shallow on purpose: the folder, those in it, and one level more where the structure asks for
/// it: "Vendor\Product\app.exe", "obs-studio\bin\64bit\obs64.exe".
pub fn list(
    folder: &str,
    budget: usize,
    cancellation: &Cancellation,
) -> Result<Vec<FoundProgram>, String> {
    let mut look = Look {
        found: Vec::new(),
        budget,
        cancellation,
    };
    let name = file_name(folder.trim_end_matches('\\')).to_owned();
    look.visit(folder, Arc::new([name]), 1)?;
    Ok(look.found)
}

struct Look<'a> {
    found: Vec<FoundProgram>,
    budget: usize,
    cancellation: &'a Cancellation,
}

impl Look<'_> {
    fn visit(&mut self, folder: &str, names: Arc<[String]>, depth: usize) -> Result<(), String> {
        if self.budget == 0 || self.found.len() >= MOST_PROGRAMS {
            return Ok(());
        }
        self.budget -= 1;
        go_on(self.cancellation)?;
        let before = self.found.len();
        let mut children = Vec::new();
        for entry in entries(folder)? {
            if entry.is_folder {
                // Junctions lead out of the folder or in circles.
                if !entry.is_link {
                    children.push(entry.name);
                }
            } else if ends_ignoring_case(&entry.name, ".exe") {
                self.found.push(FoundProgram {
                    path: join(folder, &entry.name),
                    size: entry.details.len(),
                    written: entry.details.last_write_time(),
                    folders: Arc::clone(&names),
                });
            }
        }
        if children.iter().any(|name| is_one_of(name, &PROFILE_MARKS)) {
            return Ok(());
        }
        children.retain(|name| !name.starts_with('.') && !is_one_of(name, &IGNORED));
        children.sort_by(|a, b| compare_ignoring_case(a, b));
        let is_only = children.len() == 1 && self.found.len() == before;
        let is_inside_structure = names.last().is_some_and(|name| is_structural_folder(name));
        for child in children {
            let is_deeper = depth == 1
                || depth < DEEPEST
                    && (is_only || is_inside_structure && is_structural_folder(&child));
            if is_deeper {
                let path = join(folder, &child);
                let names: Vec<_> = names.iter().cloned().chain([child]).collect();
                self.visit(&path, names.into(), depth + 1)?;
            }
        }
        Ok(())
    }
}

/// The folders directly inside, without junctions, in a fixed order.
pub fn folders_in(root: &str) -> Result<Vec<String>, String> {
    let folders = entries(root)?
        .into_iter()
        .filter(|entry| entry.is_folder && !entry.is_link);
    let mut folders: Vec<_> = folders.map(|entry| join(root, &entry.name)).collect();
    folders.sort_by(|a, b| compare_ignoring_case(a, b));
    Ok(folders)
}

pub fn best_of(
    programs: Vec<FoundProgram>,
    threshold: f64,
    needs_name_match: bool,
) -> Option<ExeFacts> {
    let programs = programs.into_iter().map(|p| ProgramFile {
        folders: p.folders.to_vec(),
        path: p.path,
        size: p.size,
    });
    pick_best(programs, inspect, threshold, needs_name_match)
}
