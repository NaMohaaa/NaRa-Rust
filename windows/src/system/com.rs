use nara_core::log;
use std::marker::PhantomData;
use std::{panic, thread};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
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
