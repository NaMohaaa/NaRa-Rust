use super::candidates::with_file_facts;
use super::listing::is_file;
use super::probe::is_remote;
use super::url_file::UrlFile;
use super::{Found, State};
use crate::system::read_link;
use nara_core::Cancellation;
use nara_core::catalog::{AppSource, ScanOptions};
use nara_core::chars::is_blank;
use nara_core::discovery::{ClassifierInput, Digest, classify, extension};
use nara_core::model::{
    AppCandidate, EntryKind, LaunchKind, LaunchSpec, ManualApp, Source, looks_like_uri,
};
use std::fs;
use std::os::windows::fs::MetadataExt;

/// What the user added by hand. It is always wanted, so nothing here is ever taken for a helper.
pub struct Manual;

fn is_local_file(target: &str) -> bool {
    target.as_bytes().get(1) == Some(&b':') && !is_remote(target) && is_file(target)
}

impl AppSource for Manual {
    fn kind(&self) -> Source {
        Source::Manual
    }

    fn fingerprint(&self, options: &ScanOptions, _: &Cancellation) -> State {
        let apps = options.manual_apps.iter();
        let digest = apps.fold(Digest::default(), |digest, app| {
            let digest = digest
                .text(Some(&app.id))
                .text(Some(&app.name))
                .text(Some(&app.target))
                .text(app.arguments.as_deref())
                .text(app.working_directory.as_deref());
            // A shortcut may lead somewhere else by now.
            let details = is_local_file(&app.target).then(|| fs::metadata(&app.target));
            match details {
                Some(Ok(details)) => digest.number(details.last_write_time().cast_signed()),
                _ => digest,
            }
        });
        Ok(Some(digest.finish()))
    }

    fn scan(&self, options: &ScanOptions, _: &Cancellation) -> Found {
        Ok(options.manual_apps.iter().map(read).collect())
    }
}

fn read(app: &ManualApp) -> AppCandidate {
    let target = app.target.trim().trim_matches('"');
    let some = |text: &Option<String>| text.clone().filter(|text| !is_blank(Some(text)));
    let (arguments, working_directory) = (some(&app.arguments), some(&app.working_directory));
    let kind = if looks_like_uri(target) {
        LaunchKind::Uri
    } else {
        LaunchKind::ShellItem
    };
    let mut candidate = AppCandidate {
        launch: Some(LaunchSpec {
            arguments: arguments.clone(),
            working_directory: working_directory.clone(),
            ..LaunchSpec::new(kind, target)
        }),
        origin_path: Some(format!("manual:{}", app.id)),
        target_path: Some(target.to_owned()),
        arguments,
        working_directory,
        installed_at: Some(app.added_at).filter(|time| time.wall().year() > 1),
        ..AppCandidate::new(Source::Manual, &app.name)
    };
    let shortcut = is_local_file(target).then(|| extension(target));
    match shortcut.as_deref() {
        Some(".lnk") => {
            if let Some(link) = read_link(target) {
                candidate = AppCandidate {
                    target_path: link.target.or(link.uri).or(candidate.target_path),
                    arguments: candidate.arguments.or(link.arguments),
                    working_directory: candidate.working_directory.or(link.working_directory),
                    aumid: link.aumid,
                    description: link.description,
                    icon_path: link.icon_path,
                    icon_index: link.icon_index,
                    ..candidate
                };
            }
        }
        Some(".url") => {
            if let Some(file) = UrlFile::read(target) {
                candidate = AppCandidate {
                    target_path: Some(file.url),
                    icon_path: file.icon_path,
                    icon_index: file.icon_index,
                    ..candidate
                };
            }
        }
        _ => {}
    }
    let class = classify(ClassifierInput {
        name: &app.name,
        target: candidate.target_path.as_deref(),
        arguments: candidate.arguments.as_deref(),
        aumid: candidate.aumid.as_deref(),
        ..Default::default()
    });
    let is_game = class.kind == EntryKind::Game;
    candidate.kind = if is_game {
        EntryKind::Game
    } else {
        EntryKind::App
    };
    with_file_facts(candidate)
}
