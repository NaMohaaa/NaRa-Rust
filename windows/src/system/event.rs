use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};
use windows::core::Result;

/// Something a thread can sleep on until it happens.
#[derive(Debug)]
pub struct Event(OwnedHandle);

impl Event {
    /// Goes back to "has not happened" once somebody has noticed it.
    pub fn new() -> Result<Self> {
        Self::create(false)
    }

    /// Stays as it is for everybody, once it has happened.
    pub fn lasting() -> Result<Self> {
        Self::create(true)
    }

    fn create(is_lasting: bool) -> Result<Self> {
        // SAFETY: nobody else has the new handle.
        unsafe {
            let handle = CreateEventW(None, is_lasting, false, None)?;
            Ok(Self(OwnedHandle::from_raw_handle(handle.0)))
        }
    }

    pub fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }

    pub fn set(&self) {
        // SAFETY: the handle is open as long as `self` lives.
        let _ = unsafe { SetEvent(self.handle()) };
    }

    /// Whether it has happened, without waiting for it.
    pub fn has_happened(&self) -> bool {
        // SAFETY: the handle is open as long as `self` lives.
        unsafe { WaitForSingleObject(self.handle(), 0) == WAIT_OBJECT_0 }
    }
}

/// How many handles Windows can wait for at once.
pub const MOST_AT_ONCE: usize = 64;

/// Sleeps until one of them has happened, and says which. That one counts as noticed. `None` when Windows cannot wait for them.
pub fn wait_for_any(events: &[&Event]) -> Option<usize> {
    let handles: Vec<_> = events.iter().map(|event| event.handle()).collect();
    // SAFETY: the handles are open as long as the events that own them, which the caller holds.
    let first = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
    let index = first.0.checked_sub(WAIT_OBJECT_0.0)? as usize;
    (index < events.len()).then_some(index)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn events_are_noticed_once_or_for_good() {
        let (once, lasting) = (Event::new().unwrap(), Event::lasting().unwrap());
        assert!(!once.has_happened() && !lasting.has_happened());
        once.set();
        assert_eq!(wait_for_any(&[&lasting, &once]), Some(1));
        assert!(!once.has_happened());
        lasting.set();
        assert_eq!(wait_for_any(&[&lasting, &once]), Some(0));
        assert!(lasting.has_happened());
        assert_eq!(wait_for_any(&[]), None);
    }
}
