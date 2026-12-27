use super::commands;
use crate::host::Host;
use crate::{scanning, windows};
use nara_core::language::Value;
use nara_core::model::Moment;
use nara_core::storage::Import;
use nara_core::{lock, log};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    name: String,
    /// What the file would let NaRa start on this PC, and that it does not start yet.
    commands: Vec<String>,
}

/// What was reviewed last. Only that can be imported, so that nobody says yes to something else.
pub type Reviewed = Option<Import>;

fn dialog(host: &Host) -> Option<FileDialogBuilder<tauri::Wry>> {
    let app = host.app()?;
    let dialog = app.dialog().file();
    Some(match app.get_webview_window(windows::MAIN) {
        Some(window) => dialog.set_parent(&window),
        None => dialog,
    })
}

/// Lets the user choose a file, and waits for that.
pub fn open_file(host: &Host, extensions: &[&str]) -> Option<String> {
    let mut dialog = dialog(host)?;
    if !extensions.is_empty() {
        let kind = extensions
            .iter()
            .map(|end| format!("*.{end}"))
            .collect::<Vec<_>>()
            .join(", ");
        dialog = dialog.add_filter(kind, extensions);
    }
    let path = dialog.blocking_pick_file()?.into_path().ok()?;
    path.to_str().map(str::to_owned)
}

pub fn save_file(host: &Host, name: &str, kind: &str, extension: &str) -> Option<PathBuf> {
    let extension = extension.trim_start_matches('.');
    let dialog = dialog(host)?.add_filter(kind, &[extension]);
    let path = dialog
        .set_file_name(format!("{name}.{extension}"))
        .blocking_save_file()?;
    let path = path.into_path().ok()?;
    // Windows leaves it out when the user types a name with a dot in it.
    Some(match path.extension() {
        Some(end) if end.eq_ignore_ascii_case(extension) => path,
        _ => PathBuf::from(format!("{}.{extension}", path.display())),
    })
}

fn review(host: &Arc<Host>, path: &Path) -> Option<Review> {
    let entries = &host.catalog.current().entries;
    let import = match host.backups.review(path, entries) {
        Ok(import) => import,
        Err(error) => {
            log::warn(format_args!("Importing: {error}"));
            let text = error.text().unwrap_or("That file couldn't be read.");
            host.fail(host.language.text(text).to_owned());
            return None;
        }
    };
    let commands = import.commands().iter().map(|command| {
        let text = if command.as_admin {
            "{0} (as administrator): {1}"
        } else {
            "{0}: {1}"
        };
        host.language.fill(
            text,
            &[Value::Text(&command.name), Value::Text(&command.command)],
        )
    });
    let review = Review {
        name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        commands: commands.collect(),
    };
    lock(&host.state).reviewed = Some(import);
    Some(review)
}

commands! {
    fn export_data(host) {
        let today = Moment::now().on_this_pc().day();
        let kind = host.language.text("NaRa export");
        let Some(path) = save_file(host, &format!("NaRa {today}"), kind, "json") else { return };
        match host.backups.export(&path) {
            Ok(()) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                host.succeed(host.say("Exported to {0}.", &name));
            }
            Err(error) => {
                log::warn(format_args!("Exporting: {error}"));
                host.fail(host.language.text("That file couldn't be written. Try another folder.").into());
            }
        }
    }

    /// Lets the user choose a file, and says what is in it.
    fn import_pick(host) -> Option<Review> {
        let path = open_file(host, &["json"])?;
        review(host, Path::new(&path))
    }

    /// What was shown last, after a yes.
    fn import_now(host) {
        let Some(import) = lock(&host.state).reviewed.take() else { return };
        match host.backups.import(import) {
            Ok(()) => {
                host.library.reconcile(&host.catalog.current().entries);
                host.beside(|host| scanning::rescan(host, false));
                host.succeed(host.language.text("Import finished.").to_owned());
            }
            Err(error) => {
                log::error(format_args!("Importing: {error}"));
                host.fail(host.language.text("That file couldn't be read.").to_owned());
            }
        }
    }

    /// For the dialogs with a path in them. Any file can be opened, so any can be chosen.
    fn pick_program(host) -> Option<String> { open_file(host, &[]) }

    /// Returns the address of a preview, or "" when there is no picture in the file.
    fn pick_icon(host) -> Option<String> {
        let path = open_file(host, &["png", "ico", "jpg", "jpeg", "exe"])?;
        Some(crate::icons::preview(host, path).unwrap_or_default())
    }

    fn add_folder(host) {
        let Some(folder) = dialog(host).and_then(FileDialogBuilder::blocking_pick_folder) else { return };
        let Some(folder) = folder.into_path().ok().and_then(|path| path.to_str().map(str::to_owned)) else { return };
        // A drive holds far more than apps, and looking through all of it takes hours.
        if std::path::Path::new(&folder).parent().is_none() {
            return host.inform(host.language.text("Pick a folder rather than a whole drive.").to_owned());
        }
        host.settings.update(|s| {
            let is_known = s.extra_folders.iter().any(|known| nara_core::discovery::same_path(known, &folder));
            if !is_known {
                s.extra_folders.push(folder);
            }
        });
    }
}
