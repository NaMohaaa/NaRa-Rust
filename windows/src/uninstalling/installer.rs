//! Windows Installer does one thing at a time and turns the next one away, without a word when that one runs by itself.

use nara_core::Cancellation;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    MUTEX_MODIFY_STATE, OpenMutexW, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject,
};
use windows::core::w;

pub fn is_busy() -> bool {
    let what = SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE;
    // SAFETY: nobody else has the new handle.
    let mutex = unsafe {
        OpenMutexW(what, false, w!(r"Global\_MSIExecute"))
            .map(|handle| OwnedHandle::from_raw_handle(handle.0))
    };
    let mutex = match mutex {
        Ok(mutex) => mutex,
        // Not ours to open: then somebody else has it.
        Err(error) => return error.code() == ERROR_ACCESS_DENIED.to_hresult(),
    };
    let handle = HANDLE(mutex.as_raw_handle());
    // SAFETY: the handle is open. What this thread gets hold of, it gives back at once.
    unsafe {
        let is_free = matches!(
            WaitForSingleObject(handle, 0),
            WAIT_OBJECT_0 | WAIT_ABANDONED
        );
        if is_free {
            let _ = ReleaseMutex(handle);
        }
        !is_free
    }
}

/// Waits until it is free. Gives up after a while: then the installer says so itself. False when it was cancelled.
pub fn wait(patience: Duration, cancellation: &Cancellation) -> bool {
    let start = Instant::now();
    while !cancellation.is_cancelled() && start.elapsed() < patience && is_busy() {
        thread::sleep(Duration::from_millis(500));
    }
    !cancellation.is_cancelled()
}
