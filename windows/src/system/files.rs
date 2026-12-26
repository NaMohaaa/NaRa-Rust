//! Moving and removing files with Explorer's own engine: it can be undone, and Windows asks for administrator rights where they are
//! needed.

use super::text::take;
use nara_core::discovery::is_on_server;
use nara_core::log;
use std::fs;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use windows::Win32::Foundation::{
    E_ABORT, E_INVALIDARG, ERROR_ACCESS_DENIED, ERROR_CANCELLED, HWND,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, DELETE, FILE_ADD_FILE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, IBindCtx};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOFX_ADDUNDORECORD, FOFX_REQUIREELEVATION, FOFX_SHOWELEVATIONPROMPT,
    FileOperation as ShellOperation, IFileOperation, IFileOperationProgressSink,
    IFileOperationProgressSink_Impl, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{Error, HRESULT, HSTRING, PCWSTR, Ref, Result, implement};

/// Only a clear no is a no: what may not be looked at, or cannot be right now, is there.
pub(crate) fn is_there(path: &str) -> bool {
    const NOT_FOUND: [i32; 2] = [2, 3];
    !path.is_empty()
        && fs::symlink_metadata(path)
            .err()
            .is_none_or(|error| !error.raw_os_error().is_some_and(|e| NOT_FOUND.contains(&e)))
}

/// Whether this process may move the file or folder away, judged by asking for exactly that right.
pub(crate) fn can_move_away(path: &str) -> bool {
    may_open(path, DELETE.0)
}

/// Whether this process may make files in the folder.
pub(crate) fn can_add_to(folder: &str) -> bool {
    may_open(folder, FILE_ADD_FILE.0)
}

fn may_open(path: &str, access: u32) -> bool {
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let how = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    let path = HSTRING::from(path);
    // SAFETY: the path lives as long as the call, and nobody else has the handle, which is closed at once.
    let result = unsafe {
        CreateFileW(&path, access, share, None, OPEN_EXISTING, how, None)
            .map(|handle| OwnedHandle::from_raw_handle(handle.0))
    };
    // Only a refusal calls for administrator rights. They do not help against a file that is missing or in use.
    !matches!(result, Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult())
}

/// Hears what Windows is about to do and what it did, on the thread that performs the operation.
pub(crate) trait Watcher {
    /// The last word before something is removed. "No" ends the whole operation. `goes_to_bin` is false when Windows would delete it
    /// for good.
    fn may_remove(&self, _path: &str, _goes_to_bin: bool) -> bool {
        false
    }

    /// Also tells where it is in the Recycle Bin, if Windows knows.
    fn removed(&self, _path: &str, _place: Option<String>) {}

    fn moved(&self, _from: &str, _to: String) {}
}

pub(crate) struct FileOperation {
    operation: IFileOperation,
    cookie: u32,
    needs_admin: bool,
}

impl FileOperation {
    /// Needs an [`Apartment`](super::Apartment).
    pub fn new(
        how: FILEOPERATION_FLAGS,
        needs_admin: bool,
        owner: Option<isize>,
        watcher: Rc<dyn Watcher>,
    ) -> Result<Self> {
        let mut how = how | FOFX_ADDUNDORECORD;
        if needs_admin {
            // Without the first, being quiet about errors would also mean no question. The second skips the one that Explorer asks
            // before the one of Windows.
            how |= FOFX_SHOWELEVATIONPROMPT | FOFX_REQUIREELEVATION;
        }
        let sink: IFileOperationProgressSink = Sink(watcher).into();
        // SAFETY: plain calls. The operation keeps the sink alive for itself.
        unsafe {
            let operation: IFileOperation = CoCreateInstance(&ShellOperation, None, CLSCTX_ALL)?;
            operation.SetOperationFlags(how)?;
            if let Some(owner) = owner {
                // Without it the question opens somewhere, which is no reason to give up.
                let _ = operation.SetOwnerWindow(HWND(std::ptr::with_exposed_provenance_mut(
                    owner.cast_unsigned(),
                )));
            }
            let cookie = operation.Advise(&sink)?;
            Ok(Self {
                operation,
                cookie,
                needs_admin,
            })
        }
    }

    pub fn remove(&self, path: &str) -> Result<()> {
        // SAFETY: a plain call.
        unsafe { self.operation.DeleteItem(&item(path)?, None) }
    }

    pub fn move_to(&self, path: &str, folder: &str, name: &str) -> Result<()> {
        let name = HSTRING::from(name);
        // SAFETY: the name lives as long as the call.
        unsafe {
            self.operation
                .MoveItem(&item(path)?, &item(folder)?, &name, None)
        }
    }

    /// Whether the user stopped it. What was done, the disk knows better than Windows.
    pub fn perform(self) -> bool {
        // SAFETY: plain calls.
        let (result, was_aborted) = unsafe {
            let result = self.operation.PerformOperations();
            let was_aborted = self.operation.GetAnyOperationsAborted();
            let _ = self.operation.Unadvise(self.cookie);
            (result, was_aborted.is_ok_and(|aborted| aborted.as_bool()))
        };
        const COPY_ENGINE_CANCELLED: HRESULT = HRESULT(0x8027_0000_u32.cast_signed());
        let error = result.err().map(|error| error.code());
        let is_stopped = error.is_some_and(|code| {
            code == ERROR_CANCELLED.to_hresult() || code == COPY_ENGINE_CANCELLED || code == E_ABORT
        }) || was_aborted && self.needs_admin;
        if let Some(code) = error.filter(|_| !is_stopped) {
            log::warn(format_args!(
                "Moving or removing files ended with 0x{:08X}",
                code.0
            ));
        }
        is_stopped
    }
}

fn item(path: &str) -> Result<IShellItem> {
    // The shell takes other texts for places of its own.
    let is_full =
        matches!(path.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic());
    if !is_full && !is_on_server(path) {
        return Err(E_INVALIDARG.into());
    }
    // SAFETY: the path lives as long as the call.
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>) }
}

/// Not "agile": Windows then calls it on the thread it was made on, also when the work is done by a process with administrator rights.
#[implement(IFileOperationProgressSink, Agile = false)]
struct Sink(Rc<dyn Watcher>);

fn path_of(item: &Ref<'_, IShellItem>) -> Option<String> {
    // SAFETY: Windows keeps the item alive for this call, and `take` frees the text.
    take(unsafe { item.as_ref()?.GetDisplayName(SIGDN_FILESYSPATH) }.ok()?)
}

impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn PreDeleteItem(&self, flags: u32, item: Ref<'_, IShellItem>) -> Result<()> {
        let goes_to_bin = flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0.cast_unsigned() != 0;
        let path = path_of(&item);
        let may = |path: String| {
            catch_unwind(AssertUnwindSafe(|| self.0.may_remove(&path, goes_to_bin)))
                .unwrap_or(false)
        };
        path.is_some_and(may)
            .then_some(())
            .ok_or_else(|| Error::from(E_ABORT))
    }

    fn PostDeleteItem(
        &self,
        _: u32,
        item: Ref<'_, IShellItem>,
        result: HRESULT,
        created: Ref<'_, IShellItem>,
    ) -> Result<()> {
        let path = path_of(&item);
        match path {
            Some(path) if result.is_ok() => self.0.removed(&path, path_of(&created)),
            path => log::warn(format_args!(
                "Windows did not remove {} (0x{:08X})",
                path.unwrap_or_default(),
                result.0
            )),
        }
        Ok(())
    }

    fn PostMoveItem(
        &self,
        _: u32,
        item: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        result: HRESULT,
        created: Ref<'_, IShellItem>,
    ) -> Result<()> {
        let from = path_of(&item).unwrap_or_default();
        if result.is_err() {
            log::warn(format_args!(
                "Windows did not move {from} (0x{:08X})",
                result.0
            ));
        } else if let Some(to) = path_of(&created) {
            self.0.moved(&from, to);
        }
        Ok(())
    }

    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }

    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }

    fn PreRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Result<()> {
        Ok(())
    }

    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> Result<()> {
        Ok(())
    }

    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> Result<()> {
        Ok(())
    }

    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Result<()> {
        Ok(())
    }

    fn PreNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Result<()> {
        Ok(())
    }

    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }

    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }

    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }

    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}
