use nara_core::log;
use std::marker::PhantomData;
use std::{panic, thread};
use windows::Win32::System::Com::{
    CO_MTA_USAGE_COOKIE, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoDecrementMTAUsage,
    CoIncrementMTAUsage, CoInitializeEx, CoUninitialize,
};
use windows::core::Result;

/// Shell objects want a thread that said so beforehand. Whatever was made on it has to be gone before this is.
pub struct Apartment(PhantomData<*const ()>);

impl Apartment {
    pub fn enter() -> Result<Self> {
        // SAFETY: it is left on the same thread, since `Self` cannot be sent to another one.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok()?;
        Ok(Self(PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: entered on this thread, and once for each `Self`.
        unsafe { CoUninitialize() }
    }
}

/// As long as this is there, every thread that said nothing can use objects of other programs, and hand them to other such threads.
pub struct KeepMta(CO_MTA_USAGE_COOKIE);

// SAFETY: the cookie belongs to the process and not to a thread.
unsafe impl Send for KeepMta {}
// SAFETY: it is only used when it is dropped.
unsafe impl Sync for KeepMta {}

impl KeepMta {
    pub fn new() -> Result<Self> {
        // SAFETY: given back once, when this is dropped.
        unsafe { CoIncrementMTAUsage() }.map(Self)
    }
}

impl Drop for KeepMta {
    fn drop(&mut self) {
        // SAFETY: `new` got it.
        let _ = unsafe { CoDecrementMTAUsage(self.0) };
    }
}

/// Does something on a new thread that said nothing to Windows, and waits for it.
pub fn on_plain_thread<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    let result = thread::scope(|scope| scope.spawn(work).join());
    result.unwrap_or_else(|problem| panic::resume_unwind(problem))
}

/// Does something on a new thread that is ready for shell objects, and waits for it.
pub fn on_shell_thread<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    let work = || {
        let apartment = Apartment::enter();
        if let Err(error) = &apartment {
            log::warn(format_args!("A thread without the shell: {error}"));
        }
        work()
    };
    let result = thread::scope(|scope| scope.spawn(work).join());
    result.unwrap_or_else(|problem| panic::resume_unwind(problem))
}
