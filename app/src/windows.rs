//! The main window and the window of the quick search. Both are pages in a web view, which takes a lot of memory: so they are made
//! when they are wanted and go away for good some time after they were closed. What has to outlive them is in the host.

use crate::host::{Host, NAME};
use crate::placement::{self, Screen};
use nara_core::model::{Backdrop, DesktopMode, Settings, Theme, WindowPlacement};
use nara_core::{lock, log};
use nara_windows::integration::{self as native, AtTheBottom};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::utils::config::{Color, WindowEffectsConfig};
use tauri::webview::PageLoadEvent;
use tauri::window::Effect;
use tauri::{
    AppHandle, DragDropEvent, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

pub const MAIN: &str = "main";
pub const QUICK: &str = "quick";

const QUICK_WIDTH: f64 = 660.0;
const QUICK_HEIGHT: f64 = 486.0;
/// How far down the free space above and below the quick search is divided.
const QUICK_HEIGHT_SHARE: f64 = 0.36;

/// So long a closed window can come back at once.
const MAIN_STAYS: Duration = Duration::from_secs(20);
const QUICK_STAYS: Duration = Duration::from_secs(60);
/// A page that says nothing for so long is shown as it is.
const PATIENCE: Duration = Duration::from_secs(4);
/// The keyboard usually comes back by itself within a twentieth of a second.
const KEYBOARD_AWAY: Duration = Duration::from_millis(250);

/// What the thread of the windows does not have to be asked for.
#[derive(Default)]
pub struct Windows {
    /// Windows are made one after the other, never two of the same name.
    turn: Mutex<()>,
    is_main_open: AtomicBool,
    /// It has been on the screen since it was made, so it can simply be shown again.
    is_main_ready: AtomicBool,
    /// Somebody asked for it while it was on its way, or on its way out.
    is_main_wanted: AtomicBool,
    is_main_minimized: AtomicBool,
    /// The page gets what is typed.
    has_keyboard: AtomicBool,
    is_quick_open: AtomicBool,
    /// The quick search was closed because another window came to the front. A click on the tray does that too.
    quick_closed: AtomicU64,
}

thread_local! {
    /// Belongs to the thread of the windows.
    static BOTTOM: RefCell<HashMap<String, AtTheBottom>> = RefCell::default();
}

pub fn is_desktop(settings: &Settings) -> bool {
    settings.desktop_mode == DesktopMode::Replace
}

pub fn is_main_visible(host: &Host) -> bool {
    let windows = &host.windows;
    windows.is_main_open.load(Ordering::Acquire)
        && !windows.is_main_minimized.load(Ordering::Acquire)
}

fn window(host: &Host, label: &str) -> Option<WebviewWindow> {
    host.app()?.get_webview_window(label)
}

fn number(window: &WebviewWindow) -> Option<isize> {
    window.hwnd().ok().map(|handle| handle.0 as isize)
}

/// The window that questions of Windows belong to.
pub fn owner(host: &Host) -> Option<isize> {
    window(host, MAIN)
        .filter(|_| is_main_visible(host))
        .as_ref()
        .and_then(number)
}

fn try_to<T>(what: &str, result: tauri::Result<T>) -> Option<T> {
    result
        .inspect_err(|error| log::warn(format_args!("{what}: {error}")))
        .ok()
}

fn on_window_thread(host: &Arc<Host>, work: impl FnOnce(&Arc<Host>, &AppHandle) + Send + 'static) {
    if let (Some(app), Some(host)) = (host.app(), host.me()) {
        let handle = app.clone();
        try_to(
            "Asking the thread of the windows",
            app.run_on_main_thread(move || work(&host, &handle)),
        );
    }
}

// ---- The main window -----------------------------------------------------------------------------

/// Comes to the front, or is made first. Returns at once.
pub fn show_main(host: &Arc<Host>) {
    if host.is_quitting() {
        return;
    }
    host.schedule.cancel("forget-main");
    host.beside(|host| {
        let _turn = lock(&host.windows.turn);
        match window(host, MAIN) {
            // It is on its way, and shows itself. Or it is on its way out, and a new one is made after that.
            Some(_) if !host.windows.is_main_ready.load(Ordering::Acquire) => {
                host.windows.is_main_wanted.store(true, Ordering::Release);
            }
            Some(window) => reveal_main(host, &window),
            None => {
                if try_to("The window could not be made", make_main(host)).is_none() {
                    host.windows.is_main_open.store(false, Ordering::Release);
                }
            }
        }
    });
}

/// Tauri keeps notes of what it has done to a window and hides one again that it does not know to be visible. So it is shown through
/// Tauri, and only what Tauri cannot do goes to Windows directly.
fn show(window: &WebviewWindow) {
    try_to("Restoring a window", window.unminimize());
    try_to("Showing a window", window.show());
}

fn reveal_main(host: &Arc<Host>, window: &WebviewWindow) {
    let was_open = host.windows.is_main_open.swap(true, Ordering::AcqRel);
    let was_small = host.windows.is_main_minimized.swap(false, Ordering::AcqRel);
    let Some(id) = number(window) else { return };
    let is_first = !was_open;
    show(window);
    on_window_thread(host, move |host, _| {
        if !(is_first && is_desktop(&host.settings.current())) {
            native::bring_to_front(id);
        }
    });
    if is_first || was_small {
        host.tell("visible", true);
        crate::flames::follow(host);
    }
}

fn screens(app: &AppHandle) -> (Vec<Screen>, usize) {
    let monitors = app.available_monitors().unwrap_or_default();
    let screens: Vec<Screen> = monitors
        .iter()
        .map(|monitor| {
            let area = monitor.work_area();
            Screen {
                name: monitor.name().cloned(),
                x: area.position.x,
                y: area.position.y,
                width: area.size.width.cast_signed(),
                height: area.size.height.cast_signed(),
                scale: monitor.scale_factor(),
            }
        })
        .collect();
    let (x, y) = native::pointer().unwrap_or_default();
    let is_here =
        |s: &Screen| (s.x..s.x + s.width).contains(&x) && (s.y..s.y + s.height).contains(&y);
    let current = screens.iter().position(is_here).unwrap_or_default();
    (screens, current)
}

fn is_dark(theme: Theme) -> Option<bool> {
    match theme {
        Theme::Dark => Some(true),
        Theme::Light => Some(false),
        Theme::System => None,
    }
}

fn theme(settings: &Settings) -> Option<tauri::Theme> {
    is_dark(settings.theme).map(|dark| {
        if dark {
            tauri::Theme::Dark
        } else {
            tauri::Theme::Light
        }
    })
}

const CLEAR: Color = Color(0, 0, 0, 0);

/// What lies behind the window on this PC: nobody can read words on a window that is only see-through.
fn backdrop(settings: &Settings) -> Backdrop {
    backdrop_with(settings.backdrop, native::has_mica())
}

fn backdrop_with(wanted: Backdrop, has_mica: bool) -> Backdrop {
    if wanted == Backdrop::Mica && !has_mica {
        Backdrop::Solid
    } else {
        wanted
    }
}

fn effects(settings: &Settings, is_quick: bool) -> Option<WindowEffectsConfig> {
    let effect = match (backdrop(settings), is_quick) {
        (Backdrop::Solid, _) => return None,
        (Backdrop::Mica, false) => Effect::Tabbed,
        (Backdrop::Acrylic, _) | (Backdrop::Mica, true) => Effect::Acrylic,
    };
    Some(WindowEffectsConfig {
        effects: vec![effect],
        color: Some(Color(13, 7, 22, 140)),
        ..WindowEffectsConfig::default()
    })
}

/// What both windows have in common. They stay invisible until their page has drawn itself.
fn builder<'a>(
    host: &Arc<Host>,
    app: &'a AppHandle,
    label: &'a str,
    page: &str,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let settings = host.settings.current();
    let is_quick = label == QUICK;
    let to_wait = Arc::downgrade(host);
    let name = if is_quick { "wait-quick" } else { "wait-main" };
    let effects = effects(&settings, is_quick);
    let is_clear = effects.is_some();
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title(if is_quick {
            host.language.text("NaRa quick search")
        } else {
            NAME
        })
        .decorations(false)
        // The blur of older versions of Windows fills the room of the shadow as well, which looks like a dark frame.
        .shadow(native::has_mica() || !is_clear)
        .transparent(is_clear)
        .visible(false)
        .theme(theme(&settings))
        .data_directory(host.paths.root().join("WebView"))
        .browser_accelerator_keys(cfg!(debug_assertions))
        .zoom_hotkeys_enabled(false)
        .general_autofill_enabled(false)
        .devtools(cfg!(debug_assertions))
        .on_navigation(|url| {
            // Only NaRa's own pages. Links open in the browser, through a command.
            matches!(url.host_str(), Some("tauri.localhost"))
        })
        .on_page_load(move |_, load| {
            if load.event() == PageLoadEvent::Finished
                && let Some(host) = to_wait.upgrade()
            {
                host.later(name, PATIENCE, move |host| {
                    log::warn("A page did not say that it is ready");
                    if is_quick {
                        quick_is_ready(host)
                    } else {
                        main_is_ready(host)
                    }
                });
            }
        });
    match effects {
        // Clear black: Windows adds the colour behind the page to its material, and white would drown it.
        Some(effects) => window.effects(effects).background_color(CLEAR),
        None => window.background_color(if theme(&settings) == Some(tauri::Theme::Light) {
            Color(246, 242, 251, 255)
        } else {
            Color(13, 7, 22, 255)
        }),
    }
}

fn make_main(host: &Arc<Host>) -> tauri::Result<()> {
    let Some(app) = host.app() else { return Ok(()) };
    let settings = host.settings.current();
    let (screens, current) = screens(app);
    let bounds = placement::place(settings.placement.as_ref(), &screens, current);
    let least =
        screens
            .get(current)
            .map_or((placement::LEAST_WIDTH, placement::LEAST_HEIGHT), |s| {
                let most = |least: f64, length: i32| least.min(f64::from(length) / s.scale);
                (
                    most(placement::LEAST_WIDTH, s.width),
                    most(placement::LEAST_HEIGHT, s.height),
                )
            });
    let window = builder(host, app, MAIN, "index.html")
        .inner_size(placement::WIDTH, placement::HEIGHT)
        .min_inner_size(least.0, least.1)
        .minimizable(!is_desktop(&settings))
        // The desktop comes up at sign-in, when the user may be typing somewhere already.
        .focused(!is_desktop(&settings))
        .build()?;
    if let (Some(id), Some(b)) = (number(&window), bounds) {
        native::set_bounds(id, (b.x, b.y, b.width, b.height));
    }
    let listener = Arc::downgrade(host);
    window.on_window_event(move |event| {
        if let Some(host) = listener.upgrade() {
            on_main_event(&host, event);
        }
    });
    Ok(())
}

/// The page has drawn itself, so nobody sees it grow.
pub fn main_is_ready(host: &Arc<Host>) {
    host.schedule.cancel("wait-main");
    host.beside(|host| {
        let _turn = lock(&host.windows.turn);
        let Some(window) = window(host, MAIN) else {
            return;
        };
        host.windows.is_main_wanted.store(false, Ordering::Release);
        if host.windows.is_main_ready.swap(true, Ordering::AcqRel) {
            return;
        }
        let settings = host.settings.current();
        let is_large = settings.placement.as_ref().is_some_and(|p| p.maximized);
        if is_large || is_desktop(&settings) {
            try_to("Maximising", window.maximize());
        }
        if is_desktop(&settings) {
            stay_at_the_bottom(host, true);
        }
        reveal_main(host, &window);
    });
}

fn stay_at_the_bottom(host: &Arc<Host>, wanted: bool) {
    on_window_thread(host, move |_, app| {
        BOTTOM.with_borrow_mut(|bottom| {
            if !wanted {
                bottom.remove(MAIN);
            } else if !bottom.contains_key(MAIN)
                && let Some(window) = app.get_webview_window(MAIN)
                && let Some(kept) = number(&window).and_then(AtTheBottom::keep)
            {
                bottom.insert(MAIN.into(), kept);
            }
        });
    });
}

/// NaRa ends. Hooks of a thread have to go before the thread does.
pub fn let_go() {
    BOTTOM.take();
}

fn on_main_event(host: &Arc<Host>, event: &WindowEvent) {
    match event {
        WindowEvent::CloseRequested { api, .. } if !host.is_quitting() => {
            api.prevent_close();
            close_main(host);
        }
        WindowEvent::Destroyed => {
            BOTTOM.with_borrow_mut(|bottom| bottom.remove(MAIN));
            host.windows.is_main_open.store(false, Ordering::Release);
            host.windows.is_main_ready.store(false, Ordering::Release);
            host.page_is_gone();
            if host.windows.is_main_wanted.swap(false, Ordering::AcqRel) {
                // Tauri still has it in its list while it tells of this.
                host.later("make-main", Duration::from_millis(100), show_main);
            }
        }
        WindowEvent::Resized(_) => {
            host.later("sized", Duration::from_millis(120), |host| {
                let Some(window) = window(host, MAIN) else {
                    return;
                };
                let is_small = window.is_minimized().unwrap_or_default();
                let was_small = host
                    .windows
                    .is_main_minimized
                    .swap(is_small, Ordering::AcqRel);
                let settings = host.settings.current();
                if is_small && !was_small && settings.minimize_to_tray && !is_desktop(&settings) {
                    hide_main(host, false);
                } else if is_small != was_small {
                    host.tell("visible", !is_small);
                    crate::flames::follow(host);
                }
                host.tell("maximized", window.is_maximized().unwrap_or_default());
            });
        }
        WindowEvent::Focused(is_focused) => {
            host.tell("focused", is_focused);
            host.windows
                .has_keyboard
                .store(*is_focused, Ordering::Release);
            if !is_focused {
                host.later("keyboard", KEYBOARD_AWAY, take_keyboard_back);
            }
        }
        WindowEvent::DragDrop(drag) => match drag {
            DragDropEvent::Enter { paths, .. } => host.tell("drag", !paths.is_empty()),
            DragDropEvent::Leave => host.tell("drag", false),
            DragDropEvent::Drop { paths, .. } => {
                host.tell("drag", false);
                let paths: Vec<String> = paths
                    .iter()
                    .filter_map(|path| path.to_str().map(str::to_owned))
                    .collect();
                host.beside(move |host| crate::actions::add_dropped(host, &paths));
            }
            _ => {}
        },
        _ => {}
    }
}

/// When a screen reader or another helper presses something in the page, WebView2 gives the keyboard to an inner window of its own.
/// Now and then it stays there: NaRa is in front, but nothing that is typed arrives.
fn take_keyboard_back(host: &Arc<Host>) {
    let Some(window) = window(host, MAIN) else {
        return;
    };
    let is_active = is_main_visible(host) && number(&window).is_some_and(native::is_active);
    if is_active && !host.windows.has_keyboard.load(Ordering::Acquire) {
        log::info("Took the keyboard back");
        let page: &tauri::Webview = window.as_ref();
        try_to("Taking the keyboard back", page.set_focus());
    }
}

/// What the X in the corner does.
pub fn close_main(host: &Arc<Host>) {
    let settings = host.settings.current();
    if is_desktop(&settings) {
        // It is the desktop: there is nothing behind it.
    } else if settings.close_to_tray {
        hide_main(host, true);
    } else {
        host.ask_to_quit(false);
    }
}

pub fn hide_main(host: &Arc<Host>, is_closed: bool) {
    remember_place(host);
    if !host.windows.is_main_open.swap(false, Ordering::AcqRel) {
        return;
    }
    host.windows
        .is_main_minimized
        .store(false, Ordering::Release);
    if let Some(window) = window(host, MAIN) {
        try_to("Hiding the window", window.hide());
    }
    host.tell("visible", false);
    if is_closed {
        host.tell("closed", ());
    }
    crate::flames::follow(host);
    host.later("forget-main", MAIN_STAYS, |host| {
        let _turn = lock(&host.windows.turn);
        if !host.windows.is_main_open.load(Ordering::Acquire) {
            forget(host, MAIN);
        }
    });
}

fn forget(host: &Host, label: &str) {
    if let Some(window) = window(host, label) {
        if label == MAIN {
            host.windows.is_main_ready.store(false, Ordering::Release);
            host.page_is_gone();
        }
        try_to("Closing a page", window.destroy());
    }
}

pub fn toggle_main(host: &Arc<Host>) {
    let settings = host.settings.current();
    let is_in_front = is_main_visible(host)
        && window(host, MAIN).is_some_and(|w| w.is_focused().unwrap_or_default());
    if is_in_front && !is_desktop(&settings) {
        hide_main(host, true);
    } else {
        show_main(host);
    }
}

/// Opens a page of the main window, for example "new" or "collection:1f…".
pub fn go(host: &Arc<Host>, page: &str) {
    host.tell("go", page);
    show_main(host);
}

pub fn open_pack(host: &Arc<Host>, path: &str) {
    host.tell("open-pack", path);
    show_main(host);
}

/// Only when the window has been on the screen since it was made.
pub fn remember_place(host: &Host) {
    if !host.windows.is_main_open.load(Ordering::Acquire) {
        return;
    }
    let Some(window) = window(host, MAIN) else {
        return;
    };
    let Some(((x, y, width, height), maximized)) = number(&window).and_then(native::bounds) else {
        return;
    };
    let monitor = window.current_monitor().ok().flatten();
    let scale = window.scale_factor().unwrap_or(1.0);
    host.settings.update(|settings| {
        // The place it had before it became the desktop is the one to go back to.
        let maximized = if is_desktop(settings) {
            settings.placement.as_ref().is_some_and(|p| p.maximized)
        } else {
            maximized
        };
        settings.placement = Some(WindowPlacement {
            x,
            y,
            width,
            height,
            maximized,
            monitor: monitor.as_ref().and_then(|m| m.name().cloned()),
            dpi: (scale * 96.0).round() as i32,
        });
    });
}

/// After a change of the theme, the material or the place in front of or behind the other windows.
pub fn dress(host: &Arc<Host>, before: &Settings) {
    let now = host.settings.current();
    if let Some(window) = window(host, MAIN)
        && before.desktop_mode != now.desktop_mode
    {
        let is_desktop = is_desktop(&now);
        if is_desktop {
            try_to("Maximising", window.maximize());
        }
        stay_at_the_bottom(host, is_desktop);
        try_to(
            "The button for minimising",
            window.set_minimizable(!is_desktop),
        );
        if !is_desktop {
            try_to("Restoring the size", window.unmaximize());
        }
    }
    for label in [MAIN, QUICK] {
        let Some(window) = window(host, label) else {
            continue;
        };
        if before.theme != now.theme {
            try_to("Setting the theme", window.set_theme(theme(&now)));
        }
        let had = backdrop(before) != Backdrop::Solid;
        let has = backdrop(&now) != Backdrop::Solid;
        if had != has {
            // Whether something shines through is decided when a window is made.
            if label == QUICK {
                forget(host, QUICK);
            }
        } else if before.backdrop != now.backdrop {
            try_to(
                "Setting the material",
                window.set_effects(effects(&now, label == QUICK)),
            );
        }
    }
}

// ---- The quick search ----------------------------------------------------------------------------

pub fn toggle_quick(host: &Arc<Host>) {
    if host.windows.is_quick_open.load(Ordering::Acquire) {
        hide_quick(host);
    } else {
        show_quick(host);
    }
}

pub fn show_quick(host: &Arc<Host>) {
    if host.is_quitting() {
        return;
    }
    if host.is_update_required() {
        return crate::host::ask_for_update(host);
    }
    host.schedule.cancel("forget-quick");
    host.beside(|host| {
        let _turn = lock(&host.windows.turn);
        match window(host, QUICK) {
            Some(window) => reveal_quick(host, &window),
            None => {
                try_to("The quick search could not be made", make_quick(host));
            }
        }
    });
}

fn make_quick(host: &Arc<Host>) -> tauri::Result<()> {
    let Some(app) = host.app() else { return Ok(()) };
    let window = builder(host, app, QUICK, "quick.html")
        .inner_size(QUICK_WIDTH, QUICK_HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .build()?;
    let listener = Arc::downgrade(host);
    window.on_window_event(move |event| {
        if let Some(host) = listener.upgrade() {
            match event {
                WindowEvent::Focused(false) => hide_quick(&host),
                WindowEvent::CloseRequested { api, .. } if !host.is_quitting() => {
                    api.prevent_close();
                    hide_quick(&host);
                }
                WindowEvent::Destroyed => {
                    host.windows.is_quick_open.store(false, Ordering::Release);
                }
                _ => {}
            }
        }
    });
    Ok(())
}

pub fn quick_is_ready(host: &Arc<Host>) {
    host.schedule.cancel("wait-quick");
    host.beside(|host| {
        let _turn = lock(&host.windows.turn);
        if let Some(window) = window(host, QUICK)
            && !host.windows.is_quick_open.load(Ordering::Acquire)
        {
            reveal_quick(host, &window);
        }
    });
}

/// On the monitor with the mouse pointer, a little above the middle.
fn reveal_quick(host: &Arc<Host>, window: &WebviewWindow) {
    let (Some(id), Some(app)) = (number(window), host.app()) else {
        return;
    };
    let (screens, current) = screens(app);
    if let Some(screen) = screens.get(current) {
        let size = |length: f64, most: i32| ((length * screen.scale).round() as i32).min(most);
        let (width, height) = (
            size(QUICK_WIDTH, screen.width),
            size(QUICK_HEIGHT, screen.height),
        );
        let x = screen.x + (screen.width - width) / 2;
        let y = screen.y + (f64::from(screen.height - height) * QUICK_HEIGHT_SHARE).round() as i32;
        native::set_bounds(id, (x, y, width, height));
    }
    host.windows.is_quick_open.store(true, Ordering::Release);
    host.tell_quick("summon", ());
    show(window);
    on_window_thread(host, move |_, _| native::bring_to_front(id));
}

pub fn hide_quick(host: &Arc<Host>) {
    if !host.windows.is_quick_open.swap(false, Ordering::AcqRel) {
        return;
    }
    host.windows.quick_closed.fetch_add(1, Ordering::Relaxed);
    if let Some(window) = window(host, QUICK) {
        try_to("Hiding the quick search", window.hide());
    }
    host.later("forget-quick", QUICK_STAYS, |host| {
        let _turn = lock(&host.windows.turn);
        if !host.windows.is_quick_open.load(Ordering::Acquire) {
            forget(host, QUICK);
        }
    });
}

// ---- The frame, which the page draws ---------------------------------------------------------

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Frame {
    Drag,
    Minimize,
    Maximize,
    Close,
}

pub fn frame(host: &Arc<Host>, action: Frame) {
    let Some(window) = window(host, MAIN) else {
        return;
    };
    let is_desktop = is_desktop(&host.settings.current());
    match action {
        Frame::Close => close_main(host),
        _ if is_desktop => {}
        Frame::Drag => {
            try_to("Moving the window", window.start_dragging());
        }
        Frame::Minimize => {
            try_to("Minimising", window.minimize());
        }
        Frame::Maximize => {
            let is_large = window.is_maximized().unwrap_or_default();
            try_to(
                "Changing the size",
                if is_large {
                    window.unmaximize()
                } else {
                    window.maximize()
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_solid_where_windows_has_no_mica() {
        assert_eq!(backdrop_with(Backdrop::Mica, false), Backdrop::Solid);
        assert_eq!(backdrop_with(Backdrop::Mica, true), Backdrop::Mica);
        assert_eq!(backdrop_with(Backdrop::Acrylic, false), Backdrop::Acrylic);
        assert_eq!(backdrop_with(Backdrop::Solid, true), Backdrop::Solid);
    }
}
