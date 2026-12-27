//! The switch behind "View > Show desktop icons" in the menu of the desktop.

use crate::system::{Hive, Key, Value, set_value};
use nara_core::log;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GA_ROOT, GWL_STYLE, GetAncestor, GetWindowLongW, SMTO_ABORTIFHUNG,
    SendMessageTimeoutW, WM_COMMAND, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const HIDE_ICONS: &str = "HideIcons";
/// The number of that menu item, which has not changed since Windows Vista.
const TOGGLE_ICONS: usize = 0x7402;

pub fn are_desktop_icons_visible() -> bool {
    from_window().unwrap_or_else(from_registry)
}

/// Whether the desktop is as wanted now. Does nothing when it already was.
pub fn show_desktop_icons(visible: bool) -> bool {
    if are_desktop_icons_visible() == visible {
        return true;
    }
    let Some(view) = icon_view() else {
        log::warn(format_args!(
            "The desktop was not found, so its icons were left alone"
        ));
        return false;
    };
    // The command switches to and fro. So it is sent exactly once, and the result is looked at instead of trying again.
    // SAFETY: a message without addresses in it.
    let answer = unsafe {
        let (what, nothing) = (WPARAM(TOGGLE_ICONS), LPARAM(0));
        SendMessageTimeoutW(
            view,
            WM_COMMAND,
            what,
            nothing,
            SMTO_ABORTIFHUNG,
            3000,
            None,
        )
    };
    if answer.0 == 0 {
        log::warn(format_args!(
            "Explorer did not answer when asked to switch the desktop icons"
        ));
        return false;
    }
    let is_done = wait_until(|| from_window() == Some(visible));
    if !is_done {
        log::warn(format_args!(
            "The desktop icons did not change although Explorer accepted the command"
        ));
    } else if !wait_until(|| from_registry() == visible) {
        // Explorer saves the choice itself. Without it the icons would be back after the next start.
        let hidden = Value::Number(u32::from(!visible));
        if let Err(error) = set_value(Hive::CurrentUser, ADVANCED, HIDE_ICONS, &hidden) {
            log::warn(format_args!("Could not save the desktop icons: {error}"));
        }
    }
    is_done
}

fn child(parent: Option<HWND>, after: Option<HWND>, class: PCWSTR) -> Option<HWND> {
    // SAFETY: the name of the class lives forever, and windows that are gone only give an error.
    unsafe { FindWindowExW(parent, after, class, PCWSTR::null()) }.ok()
}

/// The view with the icons. It is in "Progman", or in a window behind that when the wallpaper changes by itself.
fn icon_view() -> Option<HWND> {
    const VIEW: PCWSTR = w!("SHELLDLL_DefView");
    // SAFETY: the name of the class lives forever.
    let desktop = unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }.ok();
    let view = desktop.and_then(|desktop| child(Some(desktop), None, VIEW));
    view.or_else(|| {
        let next = |last: &HWND| child(None, Some(*last), w!("WorkerW"));
        let first = child(None, None, w!("WorkerW"));
        std::iter::successors(first, next).find_map(|worker| child(Some(worker), None, VIEW))
    })
}

/// The window that is the desktop, with its icons in it.
pub(super) fn host() -> Option<HWND> {
    // SAFETY: a plain question.
    unsafe { GetAncestor(icon_view()?, GA_ROOT) }.into()
}

/// `None` when Explorer does not run, or builds its desktop differently.
fn from_window() -> Option<bool> {
    let list = child(Some(icon_view()?), None, w!("SysListView32"))?;
    // The mark of the window itself: "is it visible" would also say no when only the desktop as a whole is hidden.
    // SAFETY: a plain question.
    let style = unsafe { GetWindowLongW(list, GWL_STYLE) };
    Some(style.cast_unsigned() & WS_VISIBLE.0 != 0)
}

fn from_registry() -> bool {
    let key = Key::open(Hive::CurrentUser, ADVANCED);
    key.and_then(|key| key.number(HIDE_ICONS)).unwrap_or(0) == 0
}

fn wait_until(is_so: impl Fn() -> bool) -> bool {
    (0..25).any(|_| {
        let is_so = is_so();
        if !is_so {
            thread::sleep(Duration::from_millis(20));
        }
        is_so
    }) || is_so()
}
