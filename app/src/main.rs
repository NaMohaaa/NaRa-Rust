//! NaRa: all apps of a PC in one place.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod commands;
mod desktop_fire;
mod flames;
mod host;
mod hotkey;
mod icons;
mod notices;
mod options;
mod placement;
mod scanning;
mod scans;
mod schedule;
mod shop;
mod tray;
mod uninstalling;
mod view;
mod windows;

use commands::{data, diary, library, packs, settings, store, uninstall, updates};
use host::{Host, NAME, Place};
use nara_core::log;
use nara_windows::integration::show_error;
use nara_windows::system::{Folder, never_ask_for_disks};
use options::Options;
use std::env;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, Manager, RunEvent};

const NO_WEBVIEW: &str = "NaRa needs a part of Windows that is missing here: Microsoft Edge WebView2 Runtime.\n\n\
    It is free. Get it from Microsoft, then start NaRa again:\nhttps://developer.microsoft.com/microsoft-edge/webview2";

fn main() {
    never_ask_for_disks();
    let folder = env::current_dir().unwrap_or_default();
    let options = Options::parse(env::args().skip(1), &folder);
    // Otherwise the folder NaRa was started from could not be deleted while it runs.
    if let Some(home) = Folder::Profile.path() {
        let _ = env::set_current_dir(home);
    }
    let place = Place::of_this_copy();
    // The setup asks for that and waits. Nobody would see that there is something to answer.
    let is_quiet = options.quit;
    log::init(&place.paths.logs());
    // Windows 11 has it, and nearly every Windows 10. Without it there would only be an icon next to the clock.
    if let Err(error) = tauri::webview_version() {
        log::error(format_args!("There is no WebView2: {error}"));
        if !is_quiet {
            show_error(NAME, NO_WEBVIEW);
        }
        return;
    }
    if let Err(error) = run(place, options) {
        log::error(format_args!("NaRa could not start: {error}"));
        if !is_quiet {
            show_error(NAME, &format!("NaRa could not start.\n\n{error}"));
        }
    }
}

fn run(place: Place, options: Options) -> tauri::Result<()> {
    let mut context = tauri::generate_context!();
    // What tells one running copy from another, such as one with its data somewhere else.
    context.config_mut().identifier.clone_from(&place.id);
    let first = options.clone();
    let app = tauri::Builder::default()
        // First, so that a second start ends before it has touched anything.
        .plugin(tauri_plugin_single_instance::init(on_second_start))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol(icons::SCHEME, icons::serve)
        .invoke_handler(tauri::generate_handler![
            library::boot,
            library::ready,
            library::quick_ready,
            library::quick_boot,
            library::quick_close,
            library::remember,
            library::frame,
            library::library,
            library::search,
            library::quick_find,
            library::launch,
            library::quick_launch,
            library::open_location,
            library::make_shortcut,
            library::details,
            library::edit_app,
            library::check_target,
            library::add_app,
            library::set_favorite,
            library::set_hidden,
            library::remove_apps,
            library::restore_app,
            library::set_color,
            library::set_category,
            library::set_order,
            library::save_collection,
            library::delete_collection,
            library::move_collection,
            library::set_in_collection,
            library::say_favorites,
            library::save_category,
            library::delete_category,
            library::collections_of,
            library::rescan,
            library::notice_action,
            library::open_link,
            library::quit,
            library::quit_anyway,
            library::restart,
            library::about,
            settings::settings,
            settings::settings_more,
            settings::change_settings,
            settings::set_part,
            settings::hide_part,
            settings::show_all_parts,
            settings::set_source,
            settings::start_with_windows,
            settings::set_desktop_icons,
            settings::set_desktop_mode,
            settings::record_hotkey,
            settings::set_hotkey,
            settings::find_shortcuts,
            settings::tidy,
            settings::put_back,
            settings::remove_folder,
            settings::clear_history,
            settings::open_data,
            settings::show_window,
            store::store_shelf,
            store::store_connect,
            store::store_refresh,
            store::store_set_up,
            store::store_on_shelf,
            store::store_items,
            store::store_search,
            store::store_details,
            store::store_install,
            store::store_cancel,
            store::store_page_open,
            store::store_installed,
            store::shelf_installed,
            packs::packs,
            packs::packs_ask,
            packs::pack,
            packs::pack_save,
            packs::pack_duplicate,
            packs::pack_delete,
            packs::pack_share,
            packs::pack_pick,
            packs::pack_read,
            packs::pack_missing,
            packs::pack_collection,
            diary::diary,
            diary::diary_clear,
            uninstall::uninstall,
            uninstall::uninstall_answer,
            updates::updates,
            updates::check_updates,
            updates::update_now,
            updates::update_stop,
            updates::update_excuse,
            updates::open_download_page,
            updates::open_source_page,
            data::export_data,
            data::import_pick,
            data::import_now,
            data::pick_program,
            data::pick_icon,
            data::add_folder,
        ])
        .setup(move |app| {
            // Nothing is running that could quit, scan or be told anything.
            if first.quit {
                app.handle().exit(0);
                return Ok(());
            }
            let host = Host::open(place);
            app.manage(Arc::clone(&host));
            host.start(app.handle(), first);
            Ok(())
        })
        .build(context)?;
    app.run(|app, event| match event {
        // Without a window NaRa goes on next to the clock. Only quitting comes with a code.
        RunEvent::ExitRequested {
            code: None, api, ..
        } => api.prevent_exit(),
        RunEvent::Exit => {
            windows::let_go();
            if let Some(host) = app.try_state::<Arc<Host>>() {
                host.save();
                // The new copy would find this one still there, and leave.
                tauri_plugin_single_instance::destroy(app);
                host.start_again_if_asked();
            }
        }
        _ => {}
    });
    Ok(())
}

/// In the copy that runs already. The first that fits counts.
fn on_second_start(app: &AppHandle, arguments: Vec<String>, folder: String) {
    let Some(host) = app.try_state::<Arc<Host>>().and_then(|host| host.me()) else {
        return;
    };
    let options = Options::parse(arguments.into_iter().skip(1), Path::new(&folder));
    if options.quit {
        // The setup asks for this, and does not wait for an answer to a question.
        return host.quit(false);
    }
    if options.rescan {
        host.beside(|host| scanning::rescan(host, true));
    }
    if options.search {
        windows::show_quick(&host);
    } else if options.settings {
        windows::go(&host, "settings");
    } else if options.updated {
        host.beside(Host::report_update);
    } else if let Some(pack) = options.pack {
        windows::open_pack(&host, &pack);
    } else if !(options.autostart || options.minimized || options.rescan) {
        windows::show_main(&host);
    }
}
