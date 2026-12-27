//! A small fire that stands on the desktop, behind every other window.

mod place;

use super::load::LoadMeter;
use super::window::AtTheBottom;
use nara_core::fire::{Film, Mood, Painter};
use nara_core::language::{Language, Value};
use nara_core::model::FlameSpot;
use nara_core::{lock, log};
use place::{SIZE, area, find, is_covered, screens};
use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE as Extent, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification,
    UnregisterPowerSettingNotification,
};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::UI::Controls::{
    NMTTDISPINFOW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTN_GETDISPINFOW, TTS_ALWAYSTIP,
    TTS_NOPREFIX, TTTOOLINFOW,
};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, w};

const FRAME_TIMER: usize = 1;
const SETTLE_TIMER: usize = 2;
const FRAME: Duration = Duration::from_millis(50);
const REST: Duration = Duration::from_millis(500);
const SETTLE_MS: u32 = 600;
const CHANGED: u32 = WM_APP + 1;
const PUT_OUT: u32 = WM_APP + 2;
const CLASS: PCWSTR = w!("NaRa.DesktopFlame");
const STACK: usize = 256 * 1024;

pub enum FlameEvent {
    Clicked,
    /// The user dragged it somewhere else.
    Moved(FlameSpot),
    /// The id of an entry of the menu.
    Chosen(&'static str),
}

/// A line of the menu. Without an id it is a separator. The first one is what a click does.
pub struct FlameEntry {
    pub id: &'static str,
    pub text: String,
}

pub struct FlameSetup {
    pub film: Arc<Film>,
    /// Where the user put it, or `None` for a corner of the desktop.
    pub spot: Option<FlameSpot>,
    pub animate: bool,
    pub follow_pc: bool,
    pub menu: Vec<FlameEntry>,
    pub language: Language,
    /// Called on the thread of the fire.
    pub on_event: Box<dyn Fn(FlameEvent) + Send>,
}

#[derive(Default)]
struct Shared {
    animate: AtomicBool,
    follow_pc: AtomicBool,
    /// The window as a number, or 0, and whether it is to go.
    window: Mutex<(isize, bool)>,
}

/// Burns until it is dropped. A plain window on a thread of its own, because one with a page in it would cost many times as much.
pub struct DesktopFlame(Arc<Shared>);

impl DesktopFlame {
    pub fn light(setup: FlameSetup) -> Self {
        let shared = Arc::new(Shared::default());
        shared.animate.store(setup.animate, Ordering::Relaxed);
        shared.follow_pc.store(setup.follow_pc, Ordering::Relaxed);
        let of_the_thread = Arc::clone(&shared);
        let work = move || {
            if let Err(error) = burn(&of_the_thread, setup) {
                log::error(format_args!("The fire on the desktop went out: {error}"));
            }
        };
        let thread = thread::Builder::new().name("Desktop fire".into());
        if let Err(error) = thread.stack_size(STACK).spawn(work) {
            log::error(format_args!(
                "The fire on the desktop cannot be lit: {error}"
            ));
        }
        Self(shared)
    }

    pub fn set(&self, animate: bool, follow_pc: bool) {
        self.0.animate.store(animate, Ordering::Relaxed);
        self.0.follow_pc.store(follow_pc, Ordering::Relaxed);
        self.0.post(CHANGED);
    }
}

impl Drop for DesktopFlame {
    fn drop(&mut self) {
        lock(&self.0.window).1 = true;
        self.0.post(PUT_OUT);
    }
}

impl Shared {
    fn post(&self, message: u32) {
        // Held, so that the window cannot go meanwhile and its number belong to another one.
        let window = lock(&self.window);
        if window.0 != 0 {
            // SAFETY: a message without anything in it, to our own window.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(window.0 as *mut _)),
                    message,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    }
}

// ---- Its thread --------------------------------------------------------------------------------

thread_local! {
    /// The fire of this thread. Windows calls `procedure` without anything of ours.
    static BURNING: RefCell<Option<Rc<Flame>>> = const { RefCell::new(None) };
}

fn burn(shared: &Arc<Shared>, setup: FlameSetup) -> windows::core::Result<()> {
    let window = Window::new()?;
    let flame = Rc::new(Flame::new(window.0, Arc::clone(shared), setup)?);
    BURNING.set(Some(Rc::clone(&flame)));
    lock(&shared.window).0 = window.0.0 as isize;
    // Taken back before the window goes, and in every case.
    let _end = OnEnd(|| {
        lock(&shared.window).0 = 0;
        BURNING.set(None);
    });
    let _bottom = AtTheBottom::keep(window.0.0 as isize);
    flame.settle();
    // SAFETY: our own window, on its own thread.
    let _ = unsafe { ShowWindow(window.0, SW_SHOWNA) };
    // Both only save work. Without them it burns on where nobody sees it.
    let _watch = Watch::over(window.0);
    flame.rest();
    if lock(&shared.window).1 {
        shared.post(PUT_OUT);
    }
    let mut message = MSG::default();
    // SAFETY: the usual loop. The structure lives as long as the calls.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

struct OnEnd<F: FnMut()>(F);

impl<F: FnMut()> Drop for OnEnd<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

struct Window(HWND);

impl Window {
    fn new() -> windows::core::Result<Self> {
        let style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        // SAFETY: the class and its texts live forever, and `procedure` has the signature Windows wants.
        unsafe {
            let program = GetModuleHandleW(None)?.into();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: program,
                hCursor: LoadCursorW(None, IDC_HAND)?,
                lpszClassName: CLASS,
                ..Default::default()
            };
            // It stays for the next fire. That it is there already is no trouble.
            RegisterClassExW(&class);
            CreateWindowExW(
                style,
                CLASS,
                w!("NaRa"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(program),
                None,
            )
            .map(Self)
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: our own window, on its own thread.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// Windows tells when the session is locked and when the screen goes dark.
struct Watch(HWND, Option<HPOWERNOTIFY>);

impl Watch {
    fn over(window: HWND) -> Self {
        // SAFETY: our own window, and a name that lives as long as the call. Both are taken back in `drop`.
        unsafe {
            let _ = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
            let display = RegisterPowerSettingNotification(
                window.into(),
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            );
            Self(window, display.ok())
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: takes back what `over` has asked for.
        unsafe {
            let _ = WTSUnRegisterSessionNotification(self.0);
            if let Some(display) = self.1.take() {
                let _ = UnregisterPowerSettingNotification(display);
            }
        }
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    let flame = BURNING
        .try_with(|flame| flame.try_borrow().ok()?.clone())
        .ok()
        .flatten();
    if let Some(flame) = flame.filter(|flame| flame.window == window) {
        // A panic must not travel through the frames of Windows; that ends the program without a trace.
        match catch_unwind(AssertUnwindSafe(|| flame.react(message, first, second))) {
            Ok(Some(answer)) => return answer,
            Ok(None) => {}
            Err(_) => log::error(format_args!(
                "The desktop fire failed at message 0x{message:X}"
            )),
        }
    }
    // SAFETY: passes on what Windows gave us.
    unsafe { DefWindowProcW(window, message, first, second) }
}

// ---- The fire ----------------------------------------------------------------------------------

/// The picture in the memory that Windows shows.
struct Picture {
    painter: Painter,
    bitmap: HBITMAP,
    pixels: *mut u32,
}

struct Flame {
    window: HWND,
    shared: Arc<Shared>,
    setup: FlameSetup,
    canvas: HDC,
    taskbar_created: u32,
    picture: RefCell<Option<Picture>>,
    mood: RefCell<Mood>,
    meter: RefCell<Option<LoadMeter>>,
    spot: Cell<Option<FlameSpot>>,
    interval: Cell<Duration>,
    last_step: Cell<Instant>,
    last_look: Cell<Instant>,
    is_covered: Cell<bool>,
    is_locked: Cell<bool>,
    is_dark: Cell<bool>,
    is_pressed: Cell<bool>,
    is_dragging: Cell<bool>,
    is_menu_open: Cell<bool>,
    /// Where the pointer holds it.
    grip: Cell<(i32, i32)>,
    has_tip: Cell<bool>,
}

impl Flame {
    fn new(window: HWND, shared: Arc<Shared>, setup: FlameSetup) -> windows::core::Result<Self> {
        // SAFETY: a canvas of our own, given back in `drop`, and a text that lives forever.
        let (canvas, taskbar_created) = unsafe {
            (
                CreateCompatibleDC(None),
                RegisterWindowMessageW(w!("TaskbarCreated")),
            )
        };
        if canvas.is_invalid() {
            return Err(windows::core::Error::from_thread());
        }
        let now = Instant::now();
        Ok(Self {
            window,
            shared,
            canvas,
            taskbar_created,
            picture: RefCell::default(),
            mood: RefCell::default(),
            meter: RefCell::default(),
            spot: Cell::new(setup.spot),
            setup,
            interval: Cell::default(),
            last_step: Cell::new(now),
            last_look: Cell::new(now),
            is_covered: Cell::default(),
            is_locked: Cell::default(),
            is_dark: Cell::default(),
            is_pressed: Cell::default(),
            is_dragging: Cell::default(),
            is_menu_open: Cell::default(),
            grip: Cell::default(),
            has_tip: Cell::default(),
        })
    }

    fn react(&self, message: u32, first: WPARAM, second: LPARAM) -> Option<LRESULT> {
        let done = Some(LRESULT(0));
        match message {
            WM_TIMER if first.0 == FRAME_TIMER => self.tick(),
            WM_TIMER if first.0 == SETTLE_TIMER => {
                self.stop_timer(SETTLE_TIMER);
                if !self.is_pressed.get() {
                    self.settle();
                }
            }
            CHANGED => self.rest(),
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_LBUTTONDOWN => self.press(),
            WM_MOUSEMOVE => {
                if self.is_pressed.get() {
                    self.drag();
                } else if !self.has_tip.replace(true) {
                    self.make_tip();
                }
                return None;
            }
            WM_LBUTTONUP if self.is_pressed.get() => {
                let is_click = !self.is_dragging.get();
                // Which sends WM_CAPTURECHANGED before it comes back.
                // SAFETY: gives back what `press` took.
                let _ = unsafe { ReleaseCapture() };
                if is_click {
                    (self.setup.on_event)(FlameEvent::Clicked);
                }
            }
            WM_CAPTURECHANGED if self.is_pressed.get() => self.let_go(),
            WM_CONTEXTMENU => self.open_menu(second),
            WM_NOTIFY => {
                self.answer_tip(second);
                return None;
            }
            WM_DPICHANGED if self.is_dragging.get() => self.carry_over(first.0 & 0xFFFF),
            // Monitors come and go one after the other. The place the user chose is kept, so the fire returns with its monitor.
            WM_DPICHANGED | WM_DISPLAYCHANGE => self.settle_soon(),
            WM_SETTINGCHANGE => {
                if first.0 == SPI_SETWORKAREA.0 as usize {
                    self.settle_soon();
                }
                self.rest();
            }
            WM_WTSSESSION_CHANGE => {
                match first.0 as u32 {
                    WTS_SESSION_LOCK => self.is_locked.set(true),
                    WTS_SESSION_UNLOCK => self.is_locked.set(false),
                    _ => return done,
                }
                self.rest();
            }
            WM_POWERBROADCAST if first.0 == PBT_POWERSETTINGCHANGE as usize => {
                // SAFETY: with this message Windows gives the address of such a structure, which lives as long as the call.
                let news = unsafe { &*(second.0 as *const POWERBROADCAST_SETTING) };
                if news.PowerSetting != GUID_CONSOLE_DISPLAY_STATE {
                    return None;
                }
                // The first byte of a number, of which 0 means off.
                self.is_dark.set(news.Data[0] == 0);
                self.rest();
                return Some(LRESULT(1));
            }
            // SAFETY: ends the loop of this thread.
            PUT_OUT => unsafe { PostQuitMessage(0) },
            // Alt+F4 was meant for another window. The settings and the menu put it out.
            WM_CLOSE => {}
            _ => {
                // A new desktop after a restart of Explorer may have come up over the fire.
                if message == self.taskbar_created && message != 0 {
                    self.settle_soon();
                }
                return None;
            }
        }
        done
    }

    fn start_timer(&self, id: usize, after: u32) {
        // SAFETY: a timer of our own window, without a function.
        unsafe { SetTimer(Some(self.window), id, after, None) };
    }

    fn stop_timer(&self, id: usize) {
        // SAFETY: our own timer. One that does not run only gives an error.
        let _ = unsafe { KillTimer(Some(self.window), id) };
    }

    // ---- Burning ----

    fn tick(&self) {
        let now = Instant::now();
        if now - self.last_look.get() >= REST {
            self.last_look.set(now);
            self.is_covered
                .set(!self.is_dragging.get() && is_covered(self.window));
            self.rest();
        }
        if self.interval.get() != FRAME {
            return;
        }
        let load = self.meter.borrow().as_ref().and_then(LoadMeter::current);
        let mut mood = self.mood.borrow_mut();
        if !self.shared.follow_pc.load(Ordering::Relaxed) {
            mood.relax();
        } else if let Some(load) = load {
            mood.feel(load.highest());
        }
        mood.step((now - self.last_step.replace(now)).as_secs_f64());
        drop(mood);
        self.show();
    }

    /// Decides how often there is something to do. A fire that nobody can see does not move, and nothing is measured for it.
    fn rest(&self) {
        let is_lively = self.shared.animate.load(Ordering::Relaxed) && are_animations_wanted();
        let interval = if !is_lively || self.is_locked.get() || self.is_dark.get() {
            Duration::ZERO
        } else if self.is_covered.get() {
            REST
        } else {
            FRAME
        };
        if self.interval.replace(interval) != interval {
            if interval.is_zero() {
                self.stop_timer(FRAME_TIMER);
            } else {
                self.start_timer(FRAME_TIMER, interval.as_millis() as u32);
            }
        }
        let is_measured = interval == FRAME && self.shared.follow_pc.load(Ordering::Relaxed);
        if is_measured != self.meter.borrow().is_some() {
            let meter = is_measured.then(LoadMeter::start);
            drop(self.meter.replace(meter));
        }
    }

    fn show(&self) {
        let mut picture = self.picture.borrow_mut();
        let Some(Picture {
            painter, pixels, ..
        }) = &mut *picture
        else {
            return;
        };
        let side = painter.side();
        // SAFETY: `resize` made a picture of exactly this size, which lives as long as `Picture`. Nobody else writes to it.
        let pixels = unsafe { std::slice::from_raw_parts_mut(*pixels, side * side) };
        let mood = *self.mood.borrow();
        if !painter.paint(pixels, mood.moment(), mood.strength()) {
            return;
        }
        let size = Extent {
            cx: side as i32,
            cy: side as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        // SAFETY: the canvas holds the picture of that size, and everything lives as long as the call.
        let _ = unsafe {
            UpdateLayeredWindow(
                self.window,
                None,
                None,
                Some(&size),
                Some(self.canvas),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        };
    }

    fn resize(&self, side: usize) {
        if self
            .picture
            .borrow()
            .as_ref()
            .is_some_and(|old| old.painter.side() == side)
        {
            return;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side as i32,
                // From top to bottom.
                biHeight: -(side as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = std::ptr::null_mut();
        // SAFETY: the structures live as long as the call.
        let made = unsafe {
            CreateDIBSection(
                Some(self.canvas),
                &info,
                DIB_RGB_COLORS,
                &mut pixels,
                None,
                0,
            )
        };
        let bitmap = match made {
            Ok(bitmap) if !pixels.is_null() => bitmap,
            _ => return log::error("There is no memory for the picture of the fire"),
        };
        // SAFETY: both are ours. The one before is no longer on the canvas after this and goes with its `Picture`.
        unsafe { SelectObject(self.canvas, bitmap.into()) };
        let picture = Picture {
            painter: Painter::new(&self.setup.film, side),
            bitmap,
            pixels: pixels.cast(),
        };
        drop(self.picture.replace(Some(picture)));
        self.show();
    }

    // ---- Its place ----

    fn settle_soon(&self) {
        self.start_timer(SETTLE_TIMER, SETTLE_MS);
    }

    fn settle(&self) {
        let is_left = self.setup.language == Language::Arabic;
        if let Some(place) = find(self.spot.get(), &screens(), is_left) {
            self.resize(place.size as usize);
            self.go_to(place.x, place.y);
        }
    }

    fn go_to(&self, x: i32, y: i32) {
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: a call with nothing but values.
        let _ = unsafe { SetWindowPos(self.window, None, x, y, 0, 0, flags) };
    }

    /// Where the pointer is, and the upper left corner of the fire.
    fn places(&self) -> Option<(POINT, (i32, i32))> {
        let mut pointer = POINT::default();
        // SAFETY: the structure lives as long as the call.
        unsafe { GetCursorPos(&mut pointer) }.ok()?;
        let area = area(self.window)?;
        Some((pointer, (area.left, area.top)))
    }

    fn press(&self) {
        let Some((pointer, (left, top))) = self.places() else {
            return;
        };
        self.grip.set((pointer.x - left, pointer.y - top));
        self.is_pressed.set(true);
        self.is_dragging.set(false);
        // SAFETY: our own window. It gets the pointer until the button goes up.
        unsafe { SetCapture(self.window) };
    }

    fn drag(&self) {
        let Some((pointer, (left, top))) = self.places() else {
            return;
        };
        let grip = self.grip.get();
        let (x, y) = (pointer.x - grip.0, pointer.y - grip.1);
        // A hand is never quite still while it clicks.
        // SAFETY: plain questions.
        let slack = unsafe { GetSystemMetricsForDpi(SM_CXDRAG, GetDpiForWindow(self.window)) };
        if !self.is_dragging.get() && (x - left).abs().max((y - top).abs()) <= slack {
            return;
        }
        self.is_dragging.set(true);
        self.go_to(x, y);
    }

    /// Carried to a monitor with other scaling. It keeps the point under the pointer.
    fn carry_over(&self, dpi: usize) {
        let before = self
            .picture
            .borrow()
            .as_ref()
            .map_or(1, |p| p.painter.side() as i32);
        let side = (SIZE * dpi as f64 / 96.0).round() as i32;
        self.resize(side.max(1) as usize);
        let (x, y) = self.grip.get();
        self.grip.set((x * side / before, y * side / before));
        self.drag();
    }

    fn let_go(&self) {
        self.is_pressed.set(false);
        if !self.is_dragging.replace(false) {
            return;
        }
        let here = || {
            area(self.window).map(|area| FlameSpot {
                x: area.left,
                y: area.top,
            })
        };
        let Some(spot) = here() else { return };
        self.spot.set(Some(spot));
        self.settle();
        let spot = here().unwrap_or(spot);
        self.spot.set(Some(spot));
        (self.setup.on_event)(FlameEvent::Moved(spot));
    }

    // ---- Its menu ----

    fn open_menu(&self, place: LPARAM) {
        if self.setup.menu.is_empty() || self.is_menu_open.replace(true) {
            return;
        }
        let [x, y] = [place.0, place.0 >> 16].map(|part| i32::from(part as i16));
        // SAFETY: a plain question.
        let before = unsafe { GetForegroundWindow() };
        let chosen = self.ask(x, y);
        self.is_menu_open.set(false);
        if let Some(entry) = chosen {
            (self.setup.on_event)(FlameEvent::Chosen(entry));
            return;
        }
        // A menu needs the keyboard. Whoever had it gets it back.
        // SAFETY: windows that are gone only give an error.
        unsafe {
            if !before.is_invalid() && GetForegroundWindow() == self.window {
                let _ = SetForegroundWindow(before);
            }
        }
    }

    /// Waits for the choice. `None` when the menu was dismissed.
    fn ask(&self, x: i32, y: i32) -> Option<&'static str> {
        let mut flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN;
        if self.setup.language == Language::Arabic {
            flags |= TPM_LAYOUTRTL;
        }
        // SAFETY: the menu is ours until the end, and every text lives as long as the call that copies it.
        let chosen = unsafe {
            let menu = CreatePopupMenu().ok()?;
            for (at, entry) in self.setup.menu.iter().enumerate() {
                let kind = if entry.id.is_empty() {
                    MF_SEPARATOR
                } else {
                    MF_STRING
                };
                let _ = AppendMenuW(menu, kind, at + 1, &HSTRING::from(&entry.text));
            }
            let _ = SetMenuDefaultItem(menu, 1, 0);
            // Without being the window in front, the menu would not close when the user clicks somewhere else.
            let _ = SetForegroundWindow(self.window);
            let BOOL(chosen) = TrackPopupMenuEx(menu, flags.0, x, y, self.window, None);
            // Documented companion of the line above: lets the menu end cleanly before the next click arrives.
            let _ = PostMessageW(Some(self.window), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            chosen
        };
        let at = usize::try_from(chosen).ok()?.checked_sub(1)?;
        self.setup.menu.get(at).map(|entry| entry.id)
    }

    // ---- "CPU 34%, graphics 12%" ----

    fn make_tip(&self) {
        let is_mirrored = self.setup.language == Language::Arabic;
        let mirrored = if is_mirrored {
            WS_EX_LAYOUTRTL
        } else {
            WINDOW_EX_STYLE(0)
        };
        let style = WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX);
        let tool = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            hwnd: self.window,
            uId: self.window.0 as usize,
            // Asks for its text every time it is about to appear.
            lpszText: PWSTR(usize::MAX as *mut _),
            ..Default::default()
        };
        // SAFETY: a class of Windows, owned by our window and gone with it. The structure lives as long as the call that copies it.
        unsafe {
            let tip = CreateWindowExW(
                WS_EX_TOPMOST | mirrored,
                w!("tooltips_class32"),
                None,
                style,
                0,
                0,
                0,
                0,
                Some(self.window),
                None,
                None,
                None,
            );
            if let Ok(tip) = tip {
                let tool = LPARAM(&raw const tool as isize);
                SendMessageW(tip, TTM_ADDTOOLW, Some(WPARAM(0)), Some(tool));
            }
        }
    }

    /// Without a text the tip stays away.
    fn answer_tip(&self, question: LPARAM) {
        let question = question.0 as *mut NMTTDISPINFOW;
        // SAFETY: with WM_NOTIFY Windows gives the address of a structure that begins with this header.
        if unsafe { (*question).hdr.code } != TTN_GETDISPINFOW {
            return;
        }
        let percent = |part: f64| Value::Number((part * 100.0).round() as i64);
        let load = self.meter.borrow().as_ref().and_then(LoadMeter::current);
        let language = self.setup.language;
        let text = load.map_or_else(String::new, |load| {
            let cpu = percent(load.processor);
            match load.graphics {
                Some(graphics) => {
                    language.fill("CPU {0}%, graphics {1}%", &[cpu, percent(graphics)])
                }
                None => language.fill("CPU {0}%", &[cpu]),
            }
        });
        // SAFETY: for this code the structure is a whole NMTTDISPINFOW, ours to fill in until we come back.
        let question = unsafe { &mut *question };
        let mut buffer = [0u16; 80];
        for (to, unit) in buffer[..79].iter_mut().zip(text.encode_utf16()) {
            *to = unit;
        }
        question.szText = buffer;
        question.lpszText = PWSTR(question.szText.as_mut_ptr());
    }
}

impl Drop for Flame {
    fn drop(&mut self) {
        // SAFETY: our own canvas. What was on it is no longer used after this.
        let _ = unsafe { DeleteDC(self.canvas) };
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        // SAFETY: our own picture. The canvas has another one, or is gone too.
        let _ = unsafe { DeleteObject(HGDIOBJ::from(self.bitmap)) };
    }
}

/// Whether the user has left the animations of Windows switched on.
pub fn are_animations_wanted() -> bool {
    let mut is_on = BOOL(1);
    // SAFETY: the question wants the address of such a value, which lives as long as the call.
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut is_on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    is_on.as_bool()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::{DesktopFlame, FlameSetup};
    use nara_core::fire::Film;
    use nara_core::language::Language;
    use nara_core::lock;
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    #[test]
    fn it_can_be_lit_and_put_out_at_any_moment() {
        let film = include_bytes!("../../../app/ui/nara.fire");
        let film = Arc::new(Film::read(film).unwrap());
        let light = || {
            DesktopFlame::light(FlameSetup {
                film: Arc::clone(&film),
                spot: None,
                animate: false,
                follow_pc: false,
                menu: Vec::new(),
                language: Language::English,
                on_event: Box::new(|_| {}),
            })
        };
        // Dropped before it has a window, and while it burns.
        drop(light());
        let flame = light();
        let shared = Arc::clone(&flame.0);
        let window = || lock(&shared.window).0;
        let wait = |is_done: &dyn Fn() -> bool| {
            let begun = Instant::now();
            while !is_done() && begun.elapsed() < Duration::from_secs(5) {
                thread::sleep(Duration::from_millis(10));
            }
            is_done()
        };
        // A PC without a desktop, such as a build server, cannot show it.
        if !wait(&|| window() != 0) {
            return;
        }
        flame.set(true, false);
        drop(flame);
        assert!(wait(&|| window() == 0 && Arc::strong_count(&shared) == 1));
    }
}
