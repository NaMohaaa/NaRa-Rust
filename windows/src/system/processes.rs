use super::text::Buffer;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::ProcessStatus::EnumProcesses;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::core::Result;

/// A process that keeps its number for as long as this lives.
pub(crate) struct Process(OwnedHandle);

impl Process {
    /// The numbers of all that run now.
    pub fn all() -> Vec<u32> {
        let mut ids = vec![0; 1024];
        loop {
            let mut used = 0;
            let size = u32::try_from(size_of_val(ids.as_slice())).unwrap_or(u32::MAX);
            // SAFETY: there is as much room as the size says.
            if unsafe { EnumProcesses(ids.as_mut_ptr(), size, &mut used) }.is_err() {
                return Vec::new();
            }
            // A full list may be cut short.
            if used == size && ids.len() < 1 << 20 {
                ids.resize(ids.len() * 2, 0);
                continue;
            }
            ids.truncate(used as usize / size_of::<u32>());
            return ids;
        }
    }

    /// `None` when it is gone, or belongs to somebody else.
    pub fn open(id: u32) -> Option<Self> {
        Self::open_for(id, PROCESS_QUERY_LIMITED_INFORMATION)
    }

    pub fn open_to_end(id: u32) -> Option<Self> {
        Self::open_for(id, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE)
    }

    fn open_for(id: u32, what: PROCESS_ACCESS_RIGHTS) -> Option<Self> {
        // SAFETY: nobody else has the new handle.
        unsafe {
            let handle = OpenProcess(what, false, id).ok()?;
            Some(Self(OwnedHandle::from_raw_handle(handle.0)))
        }
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }

    /// The file it was started from.
    pub fn path(&self) -> Option<String> {
        let mut path = Buffer::new(4096);
        let mut length = path.length();
        // SAFETY: the buffer is as long as `length` says.
        let result = unsafe {
            let to = path.pointer();
            QueryFullProcessImageNameW(self.handle(), PROCESS_NAME_WIN32, to, &mut length)
        };
        path.after(result)
    }

    pub fn end(&self) -> Result<()> {
        // SAFETY: the handle is open, and was opened for this or gives an error.
        unsafe { TerminateProcess(self.handle(), 1) }
    }
}

/// Whether the process ended in this time.
pub(crate) fn wait_for(process: &impl AsRawHandle, patience: Duration) -> bool {
    let limit = u32::try_from(patience.as_millis()).unwrap_or(u32::MAX - 1);
    // SAFETY: the handle is open as long as its owner lives.
    unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), limit) == WAIT_OBJECT_0 }
}
