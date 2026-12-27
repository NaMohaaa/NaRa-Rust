//! What the windows of NaRa need beyond what windows usually do.

use nara_core::log;
use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use windows::Win32::Foundation::{
    CloseHandle, HLOCAL, HWND, LPARAM, LRESULT, LocalFree, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SetKernelObjectSecurity,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenMutexW, SYNCHRONIZATION_ACCESS_RIGHTS,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, SendInput};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, ChangeWindowMessageFilterEx, EVENT_SYSTEM_FOREGROUND, EnumThreadWindows,
    GW_HWNDPREV, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowLongW,
    GetWindowPlacement, GetWindowRect, GetWindowThreadProcessId, HWND_BOTTOM, HWND_NOTOPMOST,
    HWND_TOP, HWND_TOPMOST, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    KillTimer, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MSGFLT_ALLOW, MessageBoxW, SC_MINIMIZE,
    SET_WINDOW_POS_FLAGS, SIZE_MINIMIZED, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetTimer,
    SetWindowPos, ShowWindow, ShowWindowAsync, WINDOWPLACEMENT, WINDOWPOS, WINEVENT_OUTOFCONTEXT,
    WM_CLOSE, WM_COPYDATA, WM_ENDSESSION, WM_NCDESTROY, WM_SIZE, WM_SYSCOMMAND, WM_TIMER,
    WM_WINDOWPOSCHANGING, WPF_RESTORETOMAXIMIZED, WS_EX_TOPMOST,
};
use windows::core::{BOOL, HSTRING, w};

fn handle(window: isize) -> HWND {
    HWND(window as *mut _)
}

fn is_in_front(window: HWND) -> bool {
    // SAFETY: a plain question.
    unsafe { GetForegroundWindow() == window }
}

/// Whether this is the window the user works in, wherever in it the keyboard is.
pub fn is_active(window: isize) -> bool {
    is_in_front(handle(window))
}

/// For what goes wrong before there is a window. Waits until it is read.
pub fn show_error(title: &str, text: &str) {
    let (title, text) = (HSTRING::from(title), HSTRING::from(text));
    // SAFETY: both texts live as long as the call.
    unsafe { MessageBoxW(None, &text, &title, MB_OK | MB_ICONERROR | MB_SETFOREGROUND) };
}

/// Shows the window in front of all others, although another program is active.
pub fn bring_to_front(window: isize) {
    let window = handle(window);
    // SAFETY: windows that are gone only give an error, and the structure of the input lives as long as the call.
    unsafe {
        if !IsWindow(Some(window)).as_bool() {
            return;
        }
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        } else if !IsWindowVisible(window).as_bool() {
            let _ = ShowWindow(window, SW_SHOW);
        }
        // Enough right after a shortcut, a click on the tray, or when the other program passed its right on.
        let _ = SetForegroundWindow(window);
        if is_in_front(window) {
            return;
        }
        // Windows lets the program to the front that got the last input. An empty event of the mouse counts and does nothing.
        SendInput(&[INPUT::default()], size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(window);
        if is_in_front(window) {
            return;
        }
        // At last: share the input of the active program for a moment. One that hangs would hang us too.
        let active = GetForegroundWindow();
        if !active.is_invalid() && !IsHungAppWindow(active).as_bool() {
            let other = GetWindowThreadProcessId(active, None);
            let own = GetCurrentThreadId();
            let is_shared = other != own && AttachThreadInput(own, other, true).as_bool();
            let _ = BringWindowToTop(window);
            let _ = SetForegroundWindow(window);
            if is_shared {
                let _ = AttachThreadInput(own, other, false);
            }
        }
    }
    if !is_in_front(window) {
        log::warn("Windows did not let NaRa come to the front");
    }
}

/// Left, top, width and height in pixels of the whole desktop.
pub type Bounds = (i32, i32, i32, i32);

fn size(r: RECT) -> Bounds {
    (r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// Where the window is, or would be if it were not maximised, and whether it is maximised. A minimised one is as
/// it will be when it comes back.
pub fn bounds(window: isize) -> Option<(Bounds, bool)> {
    let window = handle(window);
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    let mut now = RECT::default();
    // SAFETY: the structures live as long as the calls, and the first one knows its own size.
    unsafe {
        GetWindowPlacement(window, &mut placement).ok()?;
        GetWindowRect(window, &mut now).ok()?;
    }
    // SAFETY: plain questions.
    let (is_maximized, is_minimized) =
        unsafe { (IsZoomed(window).as_bool(), IsIconic(window).as_bool()) };
    if !is_maximized && !is_minimized {
        return Some((size(now), false));
    }
    // Counted from the corner of the area that the taskbar leaves free, not from that of the monitor.
    let (dx, dy) = free_corner(window);
    let (x, y, width, height) = size(placement.rcNormalPosition);
    let comes_back_maximized = placement.flags.contains(WPF_RESTORETOMAXIMIZED);
    Some((
        (x + dx, y + dy, width, height),
        is_maximized || comes_back_maximized,
    ))
}

fn free_corner(window: HWND) -> (i32, i32) {
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure knows its own size and lives as long as the call.
    let is_known = unsafe {
        let which = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(which, &mut monitor).as_bool()
    };
    if !is_known {
        return (0, 0);
    }
    let (work, all) = (monitor.rcWork, monitor.rcMonitor);
    (work.left - all.left, work.top - all.top)
}

pub fn set_bounds(window: isize, (x, y, width, height): Bounds) {
    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
    // On a monitor with another scaling the window changes its size by itself the first time.
    for _ in 0..2 {
        // SAFETY: windows that are gone only give an error.
        let moved = unsafe { SetWindowPos(handle(window), None, x, y, width, height, flags) };
        if let Err(error) = moved {
            log::warn(format_args!("Placing the window: {error}"));
        }
    }
}

// ---- The end of the session ------------------------------------------------------------------

const ENDING: usize = 0x4E61_5262;
/// Windows wants only this program to end, for example because a setup replaces it.
const ENDSESSION_CLOSEAPP: isize = 1;
/// To change who may use it.
const MUTEX_CHANGE: SYNCHRONIZATION_ACCESS_RIGHTS = SYNCHRONIZATION_ACCESS_RIGHTS(0x0004_0000);

type Ended = Box<dyn Fn(bool)>;

/// Tells when Windows signs out or asks the program to end, right before it does so by force. The answer to `is_only_us` is the
/// argument. It is also true when somebody asks this window to close, such as the Task Manager: that would take the window away and
/// leave the program running without it. Call it on the thread of the window; `ended` runs there too.
pub fn on_session_end(window: isize, ended: impl Fn(bool) + 'static) {
    let ended: Box<Ended> = Box::new(Box::new(ended));
    let data = Box::into_raw(ended);
    // SAFETY: `end_hook` has the signature Windows wants, and `data` stays valid until the window is gone: `end_hook` frees it then.
    if !unsafe { SetWindowSubclass(handle(window), Some(end_hook), ENDING, data as usize) }
        .as_bool()
    {
        // SAFETY: Windows has not taken it, so it is still ours alone.
        drop(unsafe { Box::from_raw(data) });
        log::warn("The end of the session will not be noticed");
    }
}

unsafe extern "system" fn end_hook(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    let is_to_close = message == WM_CLOSE;
    if is_to_close || message == WM_ENDSESSION && first.0 != 0 {
        // SAFETY: `data` is the box from `on_session_end`, which lives until WM_NCDESTROY.
        let ended = unsafe { &*(data as *const Ended) };
        let is_only_us = is_to_close || second.0 & ENDSESSION_CLOSEAPP != 0;
        if catch_unwind(AssertUnwindSafe(|| ended(is_only_us))).is_err() {
            log::error("Saving at the end of the session failed");
        }
    }
    if is_to_close {
        return LRESULT(0);
    }
    if message == WM_NCDESTROY {
        // SAFETY: this is the last message of the window. The hook goes first, so nobody uses the box after this.
        unsafe {
            let _ = RemoveWindowSubclass(window, Some(end_hook), ENDING);
            drop(Box::from_raw(data as *mut Ended));
        }
    }
    // SAFETY: passes on what Windows gave us.
    unsafe { DefSubclassProc(window, message, first, second) }
}

/// The windows of this thread with the names of their classes, also those that nobody sees.
pub fn windows_here() -> Vec<(isize, String)> {
    unsafe extern "system" fn note(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `EnumThreadWindows` passes on the address it got below, during that call and on that thread.
        let found = unsafe { &mut *(found.0 as *mut Vec<(isize, String)>) };
        let mut name = [0; 257];
        // SAFETY: Windows writes at most as much as the space it is given.
        let length = unsafe { GetClassNameW(window, &mut name) };
        let name = String::from_utf16_lossy(&name[..usize::try_from(length).unwrap_or(0)]);
        found.push((window.0 as isize, name));
        true.into()
    }
    let mut found: Vec<(isize, String)> = Vec::new();
    // SAFETY: `note` has the signature Windows wants, and the list outlives the call.
    let _ = unsafe {
        let list = LPARAM(&raw mut found as isize);
        EnumThreadWindows(GetCurrentThreadId(), Some(note), list)
    };
    found
}

/// When this copy runs as administrator, others that the same user starts could neither see that it is there nor pass on what they were
/// asked for. They would open a second time, on the same data. `mutex` is what they look for, `window` is who they tell.
pub fn let_other_copies_in(mutex: &str, window: isize) {
    // Whoever is signed in here, the administrators and Windows. The name is only known within this session anyway.
    let rights = w!("D:(A;;0x1F0001;;;IU)(A;;0x1F0001;;;BA)(A;;0x1F0001;;;SY)");
    let mut allowed = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the names live as long as the calls, and what Windows hands out is given back once.
    let result = unsafe {
        OpenMutexW(MUTEX_CHANGE, false, &HSTRING::from(mutex)).and_then(|mutex| {
            let result = ConvertStringSecurityDescriptorToSecurityDescriptorW(
                rights,
                SDDL_REVISION_1,
                &mut allowed,
                None,
            )
            .and_then(|()| SetKernelObjectSecurity(mutex, DACL_SECURITY_INFORMATION, allowed));
            if !allowed.is_invalid() {
                LocalFree(Some(HLOCAL(allowed.0)));
            }
            let _ = CloseHandle(mutex);
            result.and_then(|()| {
                ChangeWindowMessageFilterEx(handle(window), WM_COPYDATA, MSGFLT_ALLOW, None)
            })
        })
    };
    if let Err(error) = result {
        log::warn(format_args!("Other copies may not find this one: {error}"));
    }
}

// ---- At the bottom ---------------------------------------------------------------------------

const BOTTOM: usize = 0x4E61_5263;
const RECHECK: usize = 0x4E61_5264;
const RECHECK_AFTER: u32 = 200;
/// The list of windows can change while we walk through it.
const MOST_WINDOWS: usize = 5000;

fn keeps_place() -> SET_WINDOW_POS_FLAGS {
    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER
}

/// Keeps a window directly above the desktop and below everything else, like the icons there. It has to be made and dropped on the
/// thread of the window; afterwards the window behaves like any other.
pub struct AtTheBottom {
    window: HWND,
    hook: HWINEVENTHOOK,
}

struct Kept {
    window: HWND,
    after: Cell<HWND>,
    is_raised: Cell<bool>,
    is_over_taskbar: Cell<bool>,
}

thread_local! {
    /// The windows of this thread that stay at the bottom. Hooks get no data of ours, so they look here.
    static KEPT: RefCell<Vec<std::rc::Rc<Kept>>> = const { RefCell::new(Vec::new()) };
}

fn kept(window: HWND) -> Option<std::rc::Rc<Kept>> {
    let find = |all: &RefCell<Vec<std::rc::Rc<Kept>>>| {
        let all = all.try_borrow().ok()?;
        all.iter().find(|kept| kept.window == window).cloned()
    };
    KEPT.try_with(find).ok().flatten()
}

impl AtTheBottom {
    pub fn keep(window: isize) -> Option<Self> {
        let window = handle(window);
        // SAFETY: `bottom_hook` has the signature Windows wants and gets no data.
        if !unsafe { SetWindowSubclass(window, Some(bottom_hook), BOTTOM, 0) }.as_bool() {
            log::warn("The window cannot stay at the bottom");
            return None;
        }
        let kept = Kept {
            window,
            after: Cell::new(HWND_BOTTOM),
            is_raised: Cell::new(false),
            is_over_taskbar: Cell::new(false),
        };
        KEPT.with_borrow_mut(|all| all.push(kept.into()));
        let event = EVENT_SYSTEM_FOREGROUND;
        // "Show desktop" changes the active window, which is the only notice of it that Windows gives.
        // SAFETY: `active_changed` has the signature Windows wants. The hook is taken back in `drop`.
        let hook = unsafe {
            SetWinEventHook(
                event,
                event,
                None,
                Some(active_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.is_invalid() {
            log::warn("The window cannot follow \"Show desktop\"");
        }
        // SAFETY: a call with nothing but values.
        let _ = unsafe { SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 0, 0, keeps_place()) };
        Some(Self { window, hook })
    }
}

impl Drop for AtTheBottom {
    fn drop(&mut self) {
        // At the very end of the thread the list may be gone already.
        let _ = KEPT.try_with(|all| all.borrow_mut().retain(|kept| kept.window != self.window));
        // SAFETY: takes back what `keep` has set up, on the same thread. A window that is gone only gives an error.
        unsafe {
            if !self.hook.is_invalid() {
                let _ = UnhookWinEvent(self.hook);
            }
            let _ = KillTimer(Some(self.window), RECHECK);
            let _ = RemoveWindowSubclass(self.window, Some(bottom_hook), BOTTOM);
        }
    }
}

unsafe extern "system" fn active_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let all = KEPT.try_with(|all| all.try_borrow().map(|all| all.clone()).unwrap_or_default());
    for kept in all.unwrap_or_default() {
        kept.follow_desktop();
        // The desktop may be raised a moment after it became active.
        // SAFETY: a timer of our own window without a function.
        unsafe { SetTimer(Some(kept.window), RECHECK, RECHECK_AFTER, None) };
    }
}

unsafe extern "system" fn bottom_hook(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if let Some(kept) = kept(window) {
        match message {
            WM_WINDOWPOSCHANGING => {
                // SAFETY: with this message Windows gives the address of such a structure, for us to change.
                let position = unsafe { &mut *(second.0 as *mut WINDOWPOS) };
                // Without this our own menus and dialogs would be pulled down as well.
                let is_only_moved = position.flags.contains(SWP_NOZORDER);
                position.flags |= SWP_NOOWNERZORDER;
                // While the desktop is raised the bottom is behind it, so moving alone must not change the order.
                if !(kept.is_raised.get() && is_only_moved) {
                    position.hwndInsertAfter = kept.after.get();
                    position.flags &= !SWP_NOZORDER;
                }
            }
            WM_SYSCOMMAND if first.0 & 0xFFF0 == SC_MINIMIZE as usize => return LRESULT(0),
            // "Minimise all" does not ask first. Coming back has to wait until this change is complete.
            WM_SIZE if first.0 == SIZE_MINIMIZED as usize => {
                // SAFETY: only a request to our own window.
                let _ = unsafe { ShowWindowAsync(window, SW_SHOWNOACTIVATE) };
            }
            WM_TIMER if first.0 == RECHECK => {
                // SAFETY: our own timer.
                let _ = unsafe { KillTimer(Some(window), RECHECK) };
                kept.follow_desktop();
                return LRESULT(0);
            }
            _ => {}
        }
    }
    // SAFETY: passes on what Windows gave us.
    unsafe { DefSubclassProc(window, message, first, second) }
}

impl Kept {
    /// "Show desktop" minimises nothing, it lifts the desktop over the windows. We go up with it and down again.
    fn follow_desktop(&self) {
        let Some(desktop) = super::desktop_icons::host().filter(|desktop| *desktop != self.window)
        else {
            return;
        };
        if !is_above(self.window, desktop) {
            // Directly above the desktop: below whatever else Windows keeps in front of it, such as the taskbar.
            self.insert(above(desktop).unwrap_or(HWND_TOP));
            self.is_over_taskbar.set(false);
            // Nobody may stand next to some windows of Windows itself, such as the one that switches between tasks.
            if !is_above(self.window, desktop) {
                self.is_over_taskbar.set(is_topmost(desktop));
                self.insert(if is_topmost(desktop) {
                    HWND_TOPMOST
                } else {
                    HWND_TOP
                });
            }
            self.is_raised.set(true);
            return;
        }
        let is_back = if self.is_over_taskbar.get() {
            !is_topmost(desktop) || !is_directly_above(self.window, desktop, is_topmost)
        } else {
            !is_directly_above(self.window, desktop, |_| false)
        };
        if self.is_raised.get() && is_back {
            // The desktop went back down and left us between or over normal windows.
            self.is_raised.set(false);
            self.is_over_taskbar.set(false);
            if is_topmost(self.window) {
                self.insert(HWND_NOTOPMOST);
            }
            self.insert(HWND_BOTTOM);
        }
    }

    fn insert(&self, after: HWND) {
        self.after.set(after);
        // SAFETY: a call with nothing but values.
        let _ = unsafe { SetWindowPos(self.window, Some(after), 0, 0, 0, 0, keeps_place()) };
        self.after.set(HWND_BOTTOM);
    }
}

fn above(window: HWND) -> Option<HWND> {
    // SAFETY: a plain question.
    unsafe { GetWindow(window, GW_HWNDPREV) }
        .ok()
        .filter(|above| !above.is_invalid())
}

fn all_above(window: HWND) -> impl Iterator<Item = HWND> {
    std::iter::successors(above(window), |&last| above(last)).take(MOST_WINDOWS)
}

fn is_above(upper: HWND, lower: HWND) -> bool {
    all_above(lower).any(|window| window == upper)
}

/// Only invisible windows in between, and those that do not count, such as the taskbar.
fn is_directly_above(upper: HWND, lower: HWND, does_not_count: impl Fn(HWND) -> bool) -> bool {
    // SAFETY: a plain question.
    let is_visible = |window| unsafe { IsWindowVisible(window) }.as_bool();
    let next = all_above(lower).find(|&w| w == upper || is_visible(w) && !does_not_count(w));
    next == Some(upper)
}

fn is_topmost(window: HWND) -> bool {
    // SAFETY: a plain question.
    let style = unsafe { GetWindowLongW(window, GWL_EXSTYLE) };
    style.cast_unsigned() & WS_EX_TOPMOST.0 != 0
}

/// The mouse pointer, in pixels of the whole desktop.
pub fn pointer() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: the structure lives as long as the call.
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::{
        AtTheBottom, ENDSESSION_CLOSEAPP, bounds, on_session_end, set_bounds, windows_here,
    };
    use std::cell::RefCell;
    use std::rc::Rc;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetWindowLongW, SC_MINIMIZE, SW_MAXIMIZE, SW_MINIMIZE,
        SendMessageW, ShowWindow, WINDOW_EX_STYLE, WM_CLOSE, WM_ENDSESSION, WM_SYSCOMMAND,
        WS_OVERLAPPEDWINDOW,
    };
    use windows::core::w;

    /// A window that is hardly ever shown.
    struct Hidden(HWND);

    impl Hidden {
        fn new() -> Self {
            // SAFETY: a class that Windows itself has, and texts that live forever.
            let window = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    w!("NaRa test"),
                    WS_OVERLAPPEDWINDOW,
                    10,
                    10,
                    300,
                    200,
                    None,
                    None,
                    None,
                    None,
                )
            };
            Self(window.unwrap())
        }

        fn id(&self) -> isize {
            self.0.0 as isize
        }

        fn send(&self, message: u32, first: usize, second: isize) {
            // SAFETY: a message with nothing but values, to our own window.
            unsafe { SendMessageW(self.0, message, Some(WPARAM(first)), Some(LPARAM(second))) };
        }
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            // SAFETY: our own window, on its own thread.
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    #[test]
    fn a_window_goes_where_it_was_the_last_time() {
        let window = Hidden::new();
        set_bounds(window.id(), (120, 90, 900, 640));
        assert_eq!(bounds(window.id()), Some(((120, 90, 900, 640), false)));
        for (command, is_maximized) in [
            (SW_MINIMIZE, false),
            (SW_MAXIMIZE, true),
            (SW_MINIMIZE, true),
        ] {
            // SAFETY: a window of this test.
            let _ = unsafe { ShowWindow(window.0, command) };
            assert_eq!(bounds(window.id()).unwrap().1, is_maximized, "{command:?}");
        }
    }

    #[test]
    fn a_window_that_is_gone_has_no_place() {
        let window = Hidden::new();
        let id = window.id();
        drop(window);
        assert_eq!(bounds(id), None);
        set_bounds(id, (0, 0, 100, 100));
    }

    #[test]
    fn the_end_of_the_session_is_noticed_only_when_it_happens() {
        let window = Hidden::new();
        let told = Rc::new(RefCell::new(Vec::new()));
        let to_tell = Rc::clone(&told);
        on_session_end(window.id(), move |is_only_us| {
            to_tell.borrow_mut().push(is_only_us)
        });
        // Another program said no: nothing ends.
        window.send(WM_ENDSESSION, 0, 0);
        assert!(told.borrow().is_empty());
        window.send(WM_ENDSESSION, 1, 0);
        window.send(WM_ENDSESSION, 1, ENDSESSION_CLOSEAPP);
        assert_eq!(*told.borrow(), [false, true]);
        window.send(WM_CLOSE, 0, 0);
        assert_eq!(*told.borrow(), [false, true, true]);
        assert!(bounds(window.id()).is_some(), "closing would take it away");
        assert!(windows_here().iter().any(|(id, _)| *id == window.id()));
        assert_eq!(Rc::strong_count(&told), 2);
        drop(window);
        assert_eq!(Rc::strong_count(&told), 1, "nothing of it is left behind");
    }

    #[test]
    fn the_desktop_cannot_be_minimised_until_it_is_a_window_again() {
        let window = Hidden::new();
        let is_minimised = || {
            // SAFETY: a plain question.
            let style = unsafe {
                GetWindowLongW(window.0, windows::Win32::UI::WindowsAndMessaging::GWL_STYLE)
            };
            style as u32 & windows::Win32::UI::WindowsAndMessaging::WS_MINIMIZE.0 != 0
        };
        let kept = AtTheBottom::keep(window.id()).unwrap();
        window.send(WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
        assert!(!is_minimised());
        set_bounds(window.id(), (30, 40, 500, 400));
        assert_eq!(
            bounds(window.id()).unwrap().0,
            (30, 40, 500, 400),
            "it can still be moved"
        );
        drop(kept);
        window.send(WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
        assert!(is_minimised());
    }
}
