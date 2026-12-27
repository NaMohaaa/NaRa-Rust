//! The pictures of the apps, which the page loads like any other: `http://icon.localhost/<id>?v=<version>`. The version changes with
//! the picture, so the page may keep each for as long as it likes.

use crate::host::Host;
use nara_core::model::{AppEntry, LaunchKind, LaunchSpec};
use nara_core::{lock, log};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Duration;
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{Manager, UriSchemeContext, UriSchemeResponder, Wry};

pub const SCHEME: &str = "icon";
/// The last part of the address of a picture that was picked but not saved yet.
const PICKED: &str = "picked";

fn answer(status: StatusCode, picture: Vec<u8>) -> Response<Vec<u8>> {
    let mut response = Response::new(picture);
    *response.status_mut() = status;
    let headers = response.headers_mut();
    let fixed = header::HeaderValue::from_static;
    headers.insert(header::CONTENT_TYPE, fixed("image/png"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, fixed("nosniff"));
    // The burning icons read the points of the picture, which a page may only do with its own.
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        fixed("http://tauri.localhost"),
    );
    let is_there = status == StatusCode::OK;
    let keep = if is_there {
        "public, max-age=31536000, immutable"
    } else {
        "no-store"
    };
    headers.insert(header::CACHE_CONTROL, fixed(keep));
    response
}

/// Called for every picture, on the thread of the web view: so nothing waits here.
pub fn serve(
    context: UriSchemeContext<'_, Wry>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let respond = move |file: Option<PathBuf>| {
        let picture = file.and_then(|file| fs::read(file).ok());
        responder.respond(match picture {
            Some(picture) => answer(StatusCode::OK, picture),
            None => answer(StatusCode::NOT_FOUND, Vec::new()),
        });
    };
    let app = context.app_handle();
    let Some(host) = app.try_state::<Arc<Host>>().and_then(|host| host.me()) else {
        return respond(None);
    };
    let id = request.uri().path().trim_start_matches('/').to_owned();
    if id == PICKED {
        let picked = lock(&host.state)
            .picked_icon
            .as_ref()
            .map(|(_, preview)| preview.clone());
        return respond(picked);
    }
    let is_original = request
        .uri()
        .query()
        .is_some_and(|query| query.contains("original"));
    let app = host.with_app(&id, |app| (app.entry.clone(), app.user.icon_path.clone()));
    match app {
        Some((entry, custom)) => {
            let custom = custom.filter(|_| !is_original);
            host.icons.get(&entry, custom.as_deref(), respond);
        }
        None => respond(None),
    }
}

/// Makes a picture out of what the user picked. `None` when there is none in it.
pub fn preview(host: &Host, path: String) -> Option<String> {
    // An app without an icon of its own, so that nothing can stand in for the picked file.
    let blank = AppEntry::new("", "", LaunchSpec::new(LaunchKind::ShellItem, ""));
    let (tell, made) = channel();
    host.icons.get(&blank, Some(&path), move |file| {
        let _ = tell.send(file);
    });
    let file = made.recv_timeout(Duration::from_secs(30)).ok().flatten();
    if file.is_none() {
        log::info("There is no picture in the picked file");
    }
    let file = file?;
    let version = nara_core::discovery::short_id(&file.display().to_string());
    lock(&host.state).picked_icon = Some((path, file));
    Some(format!("http://{SCHEME}.localhost/{PICKED}?v={version}"))
}
