use super::listing::{Listed, is_cloud_only, is_file, is_folder};
use super::probe::is_remote;
use super::program_files::inspect;
use super::url_file::UrlFile;
use crate::system::{parent, read_link};
use nara_core::chars::{ends_ignoring_case, rest_ignoring_case};
use nara_core::discovery::{
    Classification, ClassifierInput, classify, extension, file_name, file_name_without_extension,
    file_path, is_hosted_app, is_installer, is_windows_path,
};
use nara_core::model::{AppCandidate, EntryKind, LaunchKind, LaunchSpec, Source};
use std::fs::{self, File};

pub const SHORTCUTS: [&str; 3] = [".lnk", ".url", ".appref-ms"];
pub const LAUNCHABLE: [&str; 6] = [".lnk", ".url", ".appref-ms", ".exe", ".bat", ".cmd"];

/// Turns a file that can be started into a candidate. `None` when it is damaged or leads nowhere.
pub fn read(file: &Listed, source: Source, shown_as: Option<String>) -> Option<AppCandidate> {
    let path = file.path.as_str();
    let name = shown_as.unwrap_or_else(|| file_name_without_extension(path).to_owned());
    let basis = AppCandidate {
        launch: Some(LaunchSpec::new(LaunchKind::ShellItem, path)),
        origin_path: Some(path.to_owned()),
        installed_at: file.created_at,
        ..AppCandidate::new(source, name)
    };
    let extension = extension(path);
    match extension.as_str() {
        ".lnk" | ".url" if is_unavailable(path) => {
            let kind = classify(ClassifierInput {
                name: &basis.name,
                ..Default::default()
            });
            Some(AppCandidate {
                is_unread: true,
                ..classified(basis, kind)
            })
        }
        ".lnk" => from_link(basis, path),
        ".url" => from_url(basis, path),
        ".appref-ms" => Some(basis),
        _ => Some(from_program(basis, path)),
    }
}

pub fn classified(candidate: AppCandidate, class: Classification) -> AppCandidate {
    AppCandidate {
        kind: class.kind,
        kind_reason: class.reason.map(String::from),
        ..candidate
    }
}

/// In use by another program, or only in the cloud, where opening it would download it.
fn is_unavailable(path: &str) -> bool {
    if fs::symlink_metadata(path).is_ok_and(|details| is_cloud_only(&details)) {
        return true;
    }
    // Not found and access denied. That a server is away is something else, although Rust calls it "not found" too.
    const GONE: [Option<i32>; 2] = [Some(2), Some(5)];
    File::open(path).is_err_and(|error| !GONE.contains(&error.raw_os_error()))
}

fn from_link(basis: AppCandidate, path: &str) -> Option<AppCandidate> {
    let link = read_link(path)?;
    let target = link.target.map(correct_program_files);
    if target.is_none() && link.uri.is_none() && link.shell_target.is_none() && link.aumid.is_none()
    {
        return None;
    }
    let shown = target.as_ref().or(link.uri.as_ref());
    let kind = classify(ClassifierInput {
        name: &basis.name,
        target: shown.or(link.shell_target.as_ref()).map(String::as_str),
        arguments: link.arguments.as_deref(),
        aumid: link.aumid.as_deref(),
        target_is_folder: target.as_deref().is_some_and(leads_to_folder),
    });
    Some(with_file_facts(AppCandidate {
        target_path: target.or(link.uri),
        arguments: link.arguments,
        working_directory: link.working_directory,
        aumid: link.aumid,
        description: link.description,
        icon_path: link.icon_path,
        icon_index: link.icon_index,
        ..classified(basis, kind)
    }))
}

fn from_url(basis: AppCandidate, path: &str) -> Option<AppCandidate> {
    let file = UrlFile::read(path)?;
    let kind = classify(ClassifierInput {
        name: &basis.name,
        target: Some(&file.url),
        ..Default::default()
    });
    Some(AppCandidate {
        target_path: Some(file.url),
        icon_path: file.icon_path,
        icon_index: file.icon_index,
        ..classified(basis, kind)
    })
}

fn from_program(basis: AppCandidate, path: &str) -> AppCandidate {
    let mut kind = classify(ClassifierInput {
        name: &basis.name,
        target: Some(path),
        ..Default::default()
    });
    // Here the name of the file is all that the user sees, so it decides alone.
    if kind.kind == EntryKind::App && is_installer(file_name(path)) {
        kind = Classification {
            kind: EntryKind::Helper,
            reason: Some("Installer"),
        };
    }
    with_file_facts(AppCandidate {
        target_path: Some(path.to_owned()),
        working_directory: parent(path),
        ..classified(basis, kind)
    })
}

/// A server that is off takes 20 seconds and more to say so, so what is on the network is judged by its name.
pub fn leads_to_folder(target: &str) -> bool {
    extension(target).is_empty() && (is_remote(target) || is_folder(target))
}

/// Adds publisher, version and description of the program, unless that only hosts something else.
pub fn with_file_facts(candidate: AppCandidate) -> AppCandidate {
    let facts = file_path(&candidate).and_then(|path| {
        let (target, arguments) = (&candidate.target_path, &candidate.arguments);
        let has_arguments = arguments.as_ref().is_some_and(|a| !a.is_empty());
        let is_tool = candidate.kind == EntryKind::SystemTool;
        let is_its_own = ends_ignoring_case(path, ".exe")
            && !is_hosted_app(target.as_deref(), arguments.as_deref())
            && !is_remote(path)
            && (is_tool || !has_arguments || !is_windows_path(path));
        is_its_own.then(|| inspect(path)).flatten()
    });
    let Some(facts) = facts else {
        return candidate;
    };
    AppCandidate {
        publisher: candidate.publisher.or(facts.company_name),
        version: candidate.version.or(facts.version),
        description: candidate.description.or(facts.file_description),
        ..candidate
    }
}

/// Shortcuts of 32-bit installers can name "Program Files (x86)" although the program is in "Program Files". The shell corrects that
/// silently when it opens them.
fn correct_program_files(target: String) -> String {
    let rest = target.get(2..);
    let rest = rest.and_then(|rest| rest_ignoring_case(rest, r"\Program Files (x86)\"));
    let Some(rest) = rest.filter(|_| !is_file(&target)) else {
        return target;
    };
    let other = format!(r"{}\Program Files\{rest}", &target[..2]);
    if is_file(&other) { other } else { target }
}
