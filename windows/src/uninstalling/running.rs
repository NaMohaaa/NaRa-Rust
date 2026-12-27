//! Finds and closes programs that run from a folder. Only the file that a process was started from counts, never its name.

use crate::system::{Process, is_own_program};
use nara_core::chars::same_ignoring_case;
use nara_core::discovery::{file_name_without_extension, is_under, is_windows_path, same_path};
use nara_core::log;
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    WM_CLOSE,
};
use windows::core::BOOL;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningProgram {
    pub id: u32,
    pub name: String,
    pub path: String,
}

/// `home` is a folder, or a single program file.
pub fn from(home: &str) -> Vec<RunningProgram> {
    let programs = Process::all().into_iter().filter_map(|id| {
        let path = Process::open(id)?.path()?;
        is_meant(id, &path, home).then(|| RunningProgram {
            id,
            name: file_name_without_extension(&path).to_owned(),
            path,
        })
    });
    programs.collect()
}

/// Asks the windows to close, waits, and ends what is left. Returns what still runs.
pub fn close(home: &str, patience: Duration) -> Vec<RunningProgram> {
    let ids: Vec<_> = from(home).iter().map(|program| program.id).collect();
    if ids.is_empty() {
        return Vec::new();
    }
    for window in windows_of(&ids) {
        // SAFETY: a message without addresses in it; a window that is gone only gives an error.
        let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    let start = Instant::now();
    while start.elapsed() < patience && !from(home).is_empty() {
        thread::sleep(Duration::from_millis(250));
    }
    for program in from(home) {
        let Some(process) = Process::open_to_end(program.id) else {
            continue;
        };
        // Asked again through the handle that ends it: the number may belong to another program by now.
        let path = process.path();
        if path.is_some_and(|path| is_meant(program.id, &path, home)) && process.end().is_ok() {
            log::info(format_args!("Ended {}", program.path));
        }
    }
    thread::sleep(Duration::from_millis(300));
    from(home)
}

fn is_meant(id: u32, path: &str, home: &str) -> bool {
    let own = std::env::current_exe().ok();
    let is_this = own.is_some_and(|own| own.to_str().is_some_and(|o| same_ignoring_case(o, path)));
    id != std::process::id()
        && !is_this
        && !is_own_program(path)
        && !is_windows_path(path)
        && (is_under(path, home) || same_path(path, home))
}

/// The windows that the user sees as those of the programs, without the dialogs that belong to them.
fn windows_of(programs: &[u32]) -> Vec<HWND> {
    struct Search<'a> {
        programs: &'a [u32],
        found: Vec<HWND>,
    }
    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `EnumWindows` passes on the address it got below, during that call and on that thread.
        let search = unsafe { &mut *(search.0 as *mut Search<'_>) };
        let mut program = 0;
        // SAFETY: plain questions about a window.
        let is_main = unsafe {
            GetWindowThreadProcessId(window, Some(&mut program));
            IsWindowVisible(window).as_bool() && GetWindow(window, GW_OWNER).is_err()
        };
        if is_main && search.programs.contains(&program) {
            search.found.push(window);
        }
        true.into()
    }
    let mut search = Search {
        programs,
        found: Vec::new(),
    };
    // SAFETY: the search lives longer than the call, and nobody else uses it meanwhile.
    let _ = unsafe { EnumWindows(Some(look), LPARAM(&raw mut search as isize)) };
    search.found
}
