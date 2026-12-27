//! The icon next to the clock, its menu and the messages there.

use crate::host::{Host, NAME};
use crate::{actions, scanning, windows};
use nara_core::{lock, log};
use nara_windows::integration::{
    Balloons, are_desktop_icons_visible, let_other_copies_in, on_session_end, show_desktop_icons,
    windows_here,
};
use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};

const ID: &str = "nara";
const MOST_FAVORITES: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Item {
    Line,
    /// With whether it can be chosen.
    Choice(String, String, bool),
    /// With whether it is ticked.
    Tick(String, String, bool),
}

/// The menu as it is now. It is only made anew when it would differ, because that closes it.
static SHOWN: Mutex<Vec<Item>> = Mutex::new(Vec::new());

thread_local! {
    /// Belongs to the thread of the windows.
    static BALLOONS: RefCell<Option<Balloons>> = const { RefCell::new(None) };
}

fn items(host: &Host) -> Vec<Item> {
    let language = host.language;
    let choice =
        |id: &str, english: &str| Item::Choice(id.into(), language.text(english).into(), true);
    let settings = host.settings.current();
    let has_hotkey = settings.hotkey_enabled && lock(&host.state).hotkey_error.is_none();
    let search = language.text("Quick search");
    let search = if has_hotkey {
        format!("{search}\t{}", settings.hotkey)
    } else {
        search.into()
    };
    let mut items = vec![
        choice("open", "Open NaRa"),
        Item::Choice("search".into(), search, true),
        Item::Line,
    ];
    let shown = host.shown();
    let favorites = shown
        .pages
        .get("favorites")
        .into_iter()
        .flatten()
        .take(MOST_FAVORITES);
    let before = items.len();
    items.extend(favorites.map(|&at| {
        let app = &shown.apps[at];
        // A single one would underline the letter behind it.
        Item::Choice(format!("app:{}", app.id), app.name.replace('&', "&&"), true)
    }));
    if items.len() > before {
        items.push(Item::Line);
    }
    let rescan = if shown.is_scanning {
        "Scanning…"
    } else {
        "Rescan now"
    };
    items.push(Item::Choice(
        "rescan".into(),
        language.text(rescan).into(),
        !shown.is_scanning,
    ));
    let icons = language.text("Show desktop icons").to_owned();
    items.push(Item::Tick(
        "icons".into(),
        icons,
        are_desktop_icons_visible(),
    ));
    items.push(choice("settings", "Settings"));
    items.push(Item::Line);
    items.push(choice("quit", "Quit NaRa"));
    items
}

fn menu(app: &AppHandle, items: &[Item]) -> tauri::Result<Menu<Wry>> {
    let none = None::<&str>;
    let made: Vec<Box<dyn IsMenuItem<Wry>>> = items
        .iter()
        .map(|item| {
            Ok(match item {
                Item::Line => {
                    Box::new(PredefinedMenuItem::separator(app)?) as Box<dyn IsMenuItem<Wry>>
                }
                Item::Choice(id, text, is_on) => {
                    Box::new(MenuItem::with_id(app, id, text, *is_on, none)?)
                }
                Item::Tick(id, text, is_ticked) => Box::new(CheckMenuItem::with_id(
                    app, id, text, true, *is_ticked, none,
                )?),
            })
        })
        .collect::<tauri::Result<_>>()?;
    let all: Vec<&dyn IsMenuItem<Wry>> = made.iter().map(AsRef::as_ref).collect();
    Menu::with_items(app, &all)
}

/// On the thread of the windows, once.
pub fn create(host: &Arc<Host>, app: &AppHandle) {
    stay_reachable(host);
    let items = items(host);
    let (chosen, clicked) = (Arc::downgrade(host), Arc::downgrade(host));
    let result = menu(app, &items).and_then(|menu| {
        let mut tray = TrayIconBuilder::with_id(ID)
            .tooltip(NAME)
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(move |_, event| {
                if let Some(host) = chosen.upgrade() {
                    on_chosen(&host, event.id().as_ref());
                }
            })
            .on_tray_icon_event(move |_, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                    && let Some(host) = clicked.upgrade()
                {
                    host.beside(windows::toggle_main);
                }
            });
        if let Some(icon) = app.default_window_icon() {
            tray = tray.icon(icon.clone());
        }
        tray.build(app)
    });
    match result {
        Ok(tray) => {
            *lock(&SHOWN) = items;
            let window = tray.with_inner_tray_icon(|tray| tray.window_handle() as isize);
            match window {
                Ok(window) => listen(host, window),
                Err(error) => log::warn(format_args!("The window of the tray icon: {error}")),
            }
        }
        // Without it NaRa can still be opened from the Start menu.
        Err(error) => log::error(format_args!("The tray icon: {error}")),
    }
}

/// Hidden windows that NaRa cannot do without: one hears of further starts, the other of everything the windows are asked to do.
const HEARS_OF_STARTS: &str = "-sic";
const KEEPS_IT_GOING: &str = "Tao Thread Event Target";

/// Who asks a program to close asks all its windows, also those.
fn stay_reachable(host: &Arc<Host>) {
    for (window, class) in windows_here() {
        let hears_of_starts = class.ends_with(HEARS_OF_STARTS);
        if !hears_of_starts && class != KEEPS_IT_GOING {
            continue;
        }
        if hears_of_starts {
            let_other_copies_in(&format!("{}-sim", host.id), window);
        }
        let asked = Arc::downgrade(host);
        on_session_end(window, move |is_only_us| {
            if is_only_us && let Some(host) = asked.upgrade() {
                host.quit(false);
            }
        });
    }
}

fn listen(host: &Arc<Host>, window: isize) {
    let (clicked, ended) = (Arc::downgrade(host), Arc::downgrade(host));
    let balloons = Balloons::of(window, move || {
        if let Some(host) = clicked.upgrade() {
            host.on_message_clicked();
        }
    });
    BALLOONS.with_borrow_mut(|known| *known = balloons);
    on_session_end(window, move |is_only_us| {
        if let Some(host) = ended.upgrade() {
            // Windows ends the program right after this.
            windows::remember_place(&host);
            host.save();
            if is_only_us {
                host.quit(false);
            }
        }
    });
}

/// After every change that the menu may show.
pub fn refresh(host: &Arc<Host>) {
    let items = items(host);
    if *lock(&SHOWN) == items {
        return;
    }
    let Some(app) = host.app() else { return };
    let handle = app.clone();
    let result = app.run_on_main_thread(move || {
        let result = menu(&handle, &items).and_then(|menu| match handle.tray_by_id(ID) {
            Some(tray) => tray.set_menu(Some(menu)),
            None => Ok(()),
        });
        match result {
            Ok(()) => *lock(&SHOWN) = items,
            Err(error) => log::warn(format_args!("The menu of the tray icon: {error}")),
        }
    });
    if let Err(error) = result {
        log::warn(format_args!("The menu of the tray icon: {error}"));
    }
}

fn on_chosen(host: &Arc<Host>, id: &str) {
    match id {
        "open" => windows::show_main(host),
        "search" => windows::show_quick(host),
        "rescan" => host.beside(|host| scanning::rescan(host, true)),
        "icons" => host.beside(|host| {
            show_desktop_icons(!are_desktop_icons_visible());
            refresh(host);
        }),
        "settings" => windows::go(host, "settings"),
        "quit" => host.beside(|host| host.ask_to_quit(false)),
        _ => {
            if let Some(id) = id.strip_prefix("app:") {
                let id = id.to_owned();
                host.beside(move |host| actions::launch(host, &id, false));
            }
        }
    }
}

pub fn show_message(host: &Arc<Host>, title: String, text: String) {
    if let Some(app) = host.app() {
        let result = app.run_on_main_thread(move || {
            BALLOONS.with_borrow(|balloons| match balloons {
                Some(balloons) => balloons.show(&title, &text),
                None => log::warn(format_args!("Nowhere to show: {title}")),
            });
        });
        if let Err(error) = result {
            log::warn(format_args!("A message next to the clock: {error}"));
        }
    }
}
