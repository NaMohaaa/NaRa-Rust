//! Messages next to the clock, for a tray icon that somebody else has made.

use nara_core::log;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{
    DefSubclassProc, NIF_INFO, NIIF_LARGE_ICON, NIIF_RESPECT_QUIET_TIME, NIIF_USER, NIM_MODIFY,
    NIN_BALLOONUSERCLICK, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER, RemoveWindowSubclass,
    SetWindowSubclass, Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::WM_NCDESTROY;

/// The number that marks our hook among those of others.
const HOOK: usize = 0x4E61_5261;
/// The maker of the icon counts its icons from 1. Nobody has made more than this many before ours.
const MOST_IDS: u32 = 64;

type Clicked = Box<dyn Fn()>;

/// The icon that `window` owns, or `None` if it has none.
#[derive(Clone, Copy, Debug)]
pub struct Balloons {
    window: isize,
    id: u32,
}

impl Balloons {
    /// Call it on the thread of the window. `clicked` runs there too, whenever the user clicks on a message.
    pub fn of(window: isize, clicked: impl Fn() + 'static) -> Option<Self> {
        let handle = HWND(window as *mut _);
        let id = (0..MOST_IDS).find(|&id| {
            let icon = NOTIFYICONIDENTIFIER {
                cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: handle,
                uID: id,
                ..Default::default()
            };
            // SAFETY: the structure is filled in and lives as long as the call.
            unsafe { Shell_NotifyIconGetRect(&icon) }.is_ok()
        })?;
        let clicked: Box<Clicked> = Box::new(Box::new(clicked));
        let data = Box::into_raw(clicked);
        // SAFETY: `hook` has the signature that Windows wants, and `data` stays valid until the window is gone: `hook` frees it then.
        if !unsafe { SetWindowSubclass(handle, Some(hook), HOOK, data as usize) }.as_bool() {
            // SAFETY: Windows has not taken it, so it is still ours alone.
            drop(unsafe { Box::from_raw(data) });
            log::warn("Clicks on messages next to the clock are not heard");
        }
        Some(Self { window, id })
    }

    /// Windows shows one at a time, and none while the user does not want to be disturbed.
    pub fn show(&self, title: &str, text: &str) {
        let mut icon = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: HWND(self.window as *mut _),
            uID: self.id,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_USER | NIIF_LARGE_ICON | NIIF_RESPECT_QUIET_TIME,
            ..Default::default()
        };
        put(title, &mut icon.szInfoTitle);
        put(text, &mut icon.szInfo);
        // SAFETY: the structure is filled in and lives as long as the call.
        if !unsafe { Shell_NotifyIconW(NIM_MODIFY, &icon) }.as_bool() {
            log::warn(format_args!("Windows did not show the message: {title}"));
        }
    }
}

/// Cuts what does not fit, between two letters, and leaves room for the zero at the end.
fn put(text: &str, to: &mut [u16]) {
    let mut at = 0;
    for letter in text.chars() {
        let length = letter.len_utf16();
        if at + length >= to.len() {
            break;
        }
        letter.encode_utf16(&mut to[at..]);
        at += length;
    }
}

unsafe extern "system" fn hook(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // The number of the message is a matter between the icon and its window, but nothing else has this value there.
    if message > 0x400 && second.0 as u32 == NIN_BALLOONUSERCLICK {
        // SAFETY: `data` is the box from `of`, which lives until WM_NCDESTROY.
        let clicked = unsafe { &*(data as *const Clicked) };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(clicked));
        if result.is_err() {
            log::error("A click on a message failed");
        }
    }
    if message == WM_NCDESTROY {
        // SAFETY: this is the last message of the window. The hook goes first, so nobody uses the box after this.
        unsafe {
            let _ = RemoveWindowSubclass(window, Some(hook), HOOK);
            drop(Box::from_raw(data as *mut Clicked));
        }
    }
    // SAFETY: passes on what Windows gave us.
    unsafe { DefSubclassProc(window, message, first, second) }
}

#[cfg(test)]
mod tests {
    use super::put;

    #[test]
    fn a_long_text_is_cut_between_two_letters() {
        let mut small = [0u16; 4];
        put("abcdef", &mut small);
        assert_eq!(small, [97, 98, 99, 0]);
        let mut small = [0u16; 4];
        // The flame takes two units, and only one is left.
        put("ab🔥", &mut small);
        assert_eq!(small, [97, 98, 0, 0]);
    }
}
