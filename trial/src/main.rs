//! A trial, not NaRa: one page with 200 apps in English and Arabic, to see what Tauri costs in memory.
//! Closing the window leaves the trial in the notification area without any web page, as NaRa does.
#![windows_subsystem = "windows"]

mod apps;
mod language;

use language::Language;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};

const WINDOW: &str = "main";

#[tauri::command]
fn list_apps() -> Result<Vec<apps::App>, String> {
    apps::list().map_err(|error| error.to_string())
}

fn open_window(app: &AppHandle, language: Language) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(WINDOW) {
        window.unminimize()?;
        return window.set_focus();
    }
    WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::App("index.html".into()))
        .initialization_script(format!("window.LANGUAGE = '{}';", language.code()))
        .title("NaRa trial")
        .inner_size(1180.0, 760.0)
        .min_inner_size(480.0, 400.0)
        .build()?;
    Ok(())
}

fn add_tray(app: &AppHandle, language: Language) -> tauri::Result<()> {
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let mut tray = TrayIconBuilder::new()
        .tooltip("NaRa trial")
        .menu(&Menu::with_items(app, &[&quit])?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            if event.id() == "quit" {
                app.exit(0);
            }
        })
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
                && let Err(error) = open_window(tray.app_handle(), language)
            {
                eprintln!("the window did not open: {error}");
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn main() -> tauri::Result<()> {
    let language = Language::from_args(std::env::args());
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![list_apps])
        .setup(move |app| {
            add_tray(app.handle(), language)?;
            open_window(app.handle(), language)?;
            Ok(())
        })
        .build(tauri::generate_context!())?
        .run(|_, event| {
            // The last window closed (no code): stay in the notification area. "Quit" comes with a code.
            if let RunEvent::ExitRequested {
                code: None, api, ..
            } = event
            {
                api.prevent_exit();
            }
        });
    Ok(())
}
