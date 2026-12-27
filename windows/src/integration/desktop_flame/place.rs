//! Where the fire stands, and whether anybody can see it there.

use nara_core::model::FlameSpot;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GW_HWNDPREV, GWL_EXSTYLE, GWL_STYLE, GetForegroundWindow, GetWindow, GetWindowLongW,
    GetWindowRect, IsIconic, IsWindowVisible, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CAPTION,
    WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};
use windows::core::BOOL;

pub(super) const SIZE: f64 = 96.0;
const MARGIN: f64 = 24.0;
/// The picture is empty below the fire. Without that part the fire stands on the taskbar.
const EMPTY_BELOW: f64 = 0.10;
/// A damaged file can hold any number.
const FAR: i32 = 1 << 20;
/// The list of windows can change while we walk through it.
const MOST_WINDOWS: usize = 5000;

#[derive(Clone, Copy, Debug)]
pub(super) struct Screen {
    pub bounds: RECT,
    /// What the taskbar leaves free.
    pub work: RECT,
    /// 1 is 96 dots per inch.
    pub scale: f64,
}

impl Screen {
    fn pixels(&self, length: f64) -> i32 {
        (length * self.scale).round() as i32
    }

    /// Moves a square so that it is on this screen. Only its empty foot may hang over the edge.
    fn keep(&self, x: i32, y: i32, size: i32) -> Square {
        let foot = (f64::from(size) * EMPTY_BELOW) as i32;
        let work = &self.work;
        Square {
            x: x.min(work.right - size).max(work.left),
            y: y.min(work.bottom + foot - size).max(work.top),
            size,
        }
    }

    /// The square of how far the middle of a fire in that corner is from this screen.
    fn distance(&self, x: i32, y: i32) -> i64 {
        let half = self.pixels(SIZE) / 2;
        let along = |at: i32, low: i32, high: i32| i64::from((low - at).max(at - high).max(0));
        let dx = along(x + half, self.bounds.left, self.bounds.right);
        let dy = along(y + half, self.bounds.top, self.bounds.bottom);
        dx * dx + dy * dy
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Square {
    pub x: i32,
    pub y: i32,
    pub size: i32,
}

/// As close as possible to where the user put it, otherwise in a lower corner. In Arabic the desktop icons are on the right, so the
/// fire starts on the left.
pub(super) fn find(spot: Option<FlameSpot>, screens: &[Screen], is_left: bool) -> Option<Square> {
    let Some(spot) = spot else {
        // The main monitor is the one that begins at 0, 0.
        let is_main = |s: &&Screen| s.bounds.left == 0 && s.bounds.top == 0;
        let main = screens.iter().find(is_main).or(screens.first())?;
        let (size, margin) = (main.pixels(SIZE), main.pixels(MARGIN));
        let x = if is_left {
            main.work.left + margin
        } else {
            main.work.right - margin - size
        };
        return Some(main.keep(x, main.work.bottom, size));
    };
    // Its size depends on the monitor, so the corner decides which one that is.
    let (x, y) = (spot.x.clamp(-FAR, FAR), spot.y.clamp(-FAR, FAR));
    let screen = screens.iter().min_by_key(|screen| screen.distance(x, y))?;
    Some(screen.keep(x, y, screen.pixels(SIZE)))
}

/// The monitors that exist now.
pub(super) fn screens() -> Vec<Screen> {
    unsafe extern "system" fn note(
        monitor: HMONITOR,
        _device: HDC,
        _area: *mut RECT,
        list: LPARAM,
    ) -> BOOL {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut dpi, mut same) = (96, 96);
        // SAFETY: the structure knows its own size, and everything lives as long as the calls.
        let is_known = unsafe {
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
            GetMonitorInfoW(monitor, &mut info).as_bool()
        };
        if is_known {
            // SAFETY: the list from below, which lives until the walk is over and is used by nobody else meanwhile.
            let list = unsafe { &mut *(list.0 as *mut Vec<Screen>) };
            list.push(Screen {
                bounds: info.rcMonitor,
                work: info.rcWork,
                scale: f64::from(dpi) / 96.0,
            });
        }
        true.into()
    }
    let mut list: Vec<Screen> = Vec::new();
    // SAFETY: `note` has the signature Windows wants and gets the address of `list`, which lives longer than the call.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(note), LPARAM(&raw mut list as isize)) };
    list
}

pub(super) fn area(window: HWND) -> Option<RECT> {
    let mut area = RECT::default();
    // SAFETY: the structure lives as long as the call. A window that is gone only gives an error.
    unsafe { GetWindowRect(window, &mut area) }.ok()?;
    Some(area)
}

/// Whether one window hides all of it, as a maximised or full-screen one does.
pub(super) fn is_covered(window: HWND) -> bool {
    let Some(mut ours) = area(window) else {
        return false;
    };
    // Its empty foot hangs over the edge of the work area, and lower than a maximised window does.
    ours.bottom -= (f64::from(ours.bottom - ours.top) * EMPTY_BELOW) as i32;
    // SAFETY: plain questions about windows. One that is gone only gives an error.
    let front = unsafe { GetForegroundWindow() };
    // SAFETY: as above.
    let above = |window: HWND| unsafe { GetWindow(window, GW_HWNDPREV) }.ok();
    std::iter::successors(above(window), |&last| above(last))
        .take_while(|above| !above.is_invalid())
        .take(MOST_WINDOWS)
        .any(|above| hides(above, &ours, above == front))
}

fn hides(window: HWND, ours: &RECT, is_front: bool) -> bool {
    // SAFETY: plain questions about a window. One that is gone only gives an error.
    let (is_visible, is_minimized, style, extended) = unsafe {
        (
            IsWindowVisible(window).as_bool(),
            IsIconic(window).as_bool(),
            WINDOW_STYLE(GetWindowLongW(window, GWL_STYLE) as u32),
            WINDOW_EX_STYLE(GetWindowLongW(window, GWL_EXSTYLE) as u32),
        )
    };
    let is_around = |r: RECT| {
        r.left <= ours.left && r.top <= ours.top && r.right >= ours.right && r.bottom >= ours.bottom
    };
    if !is_visible || is_minimized || !area(window).is_some_and(is_around) {
        return false;
    }
    !can_shine_through(style, extended, is_front) && !is_cloaked(window)
}

/// On another virtual desktop, or an app that Windows has put to sleep.
fn is_cloaked(window: HWND) -> bool {
    let mut hidden = 0u32;
    let size = size_of::<u32>() as u32;
    // SAFETY: the number lives as long as the call, and its size is told.
    let answer =
        unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut hidden).cast(), size) };
    answer.is_ok() && hidden != 0
}

/// The bars of games and recorders for example, which lie over everything.
fn can_shine_through(style: WINDOW_STYLE, extended: WINDOW_EX_STYLE, is_front: bool) -> bool {
    if extended.contains(WS_EX_LAYERED) || extended.contains(WS_EX_TRANSPARENT) {
        return true;
    }
    // Browsers and Store apps draw like such a bar does, but have a title or are in front while they fill the screen.
    let has_title = style.contains(WS_CAPTION);
    extended.contains(WS_EX_NOREDIRECTIONBITMAP)
        && (extended.contains(WS_EX_TOPMOST) || (!has_title && !is_front))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::{Screen, Square, can_shine_through, find, screens};
    use nara_core::model::FlameSpot;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{WINDOW_EX_STYLE, WINDOW_STYLE};

    const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    const MAIN: Screen = Screen {
        bounds: rect(0, 0, 1920, 1080),
        work: rect(0, 0, 1920, 1032),
        scale: 1.0,
    };
    const LARGE: Screen = Screen {
        bounds: rect(1920, -200, 1920 + 3840, 1960),
        work: rect(1920, -200, 1920 + 3840, 1888),
        scale: 2.0,
    };

    fn square(x: i32, y: i32, size: i32) -> Option<Square> {
        Some(Square { x, y, size })
    }

    #[test]
    fn it_starts_in_a_lower_corner_of_the_main_monitor_with_its_foot_on_the_taskbar() {
        let place = find(None, &[LARGE, MAIN], false);
        assert_eq!(place, square(1920 - 24 - 96, 1032 + 9 - 96, 96));
        assert_eq!(find(None, &[LARGE, MAIN], true).unwrap().x, 24);
        assert_eq!(find(None, &[], false), None);
        assert_eq!(find(Some(FlameSpot { x: 1, y: 1 }), &[], false), None);
    }

    #[test]
    fn it_stays_where_the_user_put_it_in_the_size_of_that_monitor() {
        let at = |x, y| find(Some(FlameSpot { x, y }), &[MAIN, LARGE], false);
        assert_eq!(at(300, 400), square(300, 400, 96));
        assert_eq!(at(3000, -100), square(3000, -100, 192));
    }

    #[test]
    fn it_comes_back_onto_a_monitor_that_exists() {
        let (low, high) = (i32::MIN, i32::MAX);
        for (x, y) in [
            (3000, 500),
            (-900, -900),
            (high, low),
            (low, high),
            (1900, 1070),
        ] {
            let place = find(Some(FlameSpot { x, y }), &[MAIN], false).unwrap();
            assert_eq!(place.size, 96);
            assert!((0..=1920 - 96).contains(&place.x), "{place:?}");
            assert!((0..=1041 - 96).contains(&place.y), "{place:?}");
        }
    }

    #[test]
    fn only_windows_nothing_shines_through_let_it_rest() {
        for (style, extended, is_front, shines) in [
            (0xC0_0000, 0x20_0000, false, false), // a maximised browser
            (0, 0x20_0000, true, false),          // its full-screen video
            (0, 0x20_0000, false, true),
            (0xC0_0000, 0x20_0008, true, true), // the bar of a game, always on top
            (0xC0_0000, 0x8_0000, true, true),
            (0, 0, false, false), // a game
        ] {
            let answer =
                can_shine_through(WINDOW_STYLE(style), WINDOW_EX_STYLE(extended), is_front);
            assert_eq!(answer, shines, "{style:X} {extended:X}");
        }
    }

    #[test]
    fn there_is_a_monitor_with_a_size() {
        for screen in screens() {
            assert!(screen.bounds.right > screen.bounds.left && screen.scale >= 1.0);
        }
    }
}
