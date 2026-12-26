//! Moving and removing files with Explorer's own engine: it can be undone, and Windows asks for administrator rights where they are
//! needed.

use super::text::take;
use nara_core::discovery::is_on_server;
use nara_core::log;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use windows::Win32::Foundation::{
    E_ABORT, E_INVALIDARG, ERROR_ACCESS_DENIED, ERROR_CANCELLED, HANDLE, HWND,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, DELETE, FILE_ADD_FILE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_NAME_NORMALIZED, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetFinalPathNameByHandleW, OPEN_EXISTING,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, IBindCtx};
use windows::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, SetErrorMode,
};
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

/// Not there, although its drive is. A program on a drive that was pulled out is not gone.
pub(crate) fn is_gone_for_good(path: &str) -> bool {
    let has_drive = || match path.get(..3) {
        Some(root) if root.ends_with(":\\") => Path::new(root).is_dir(),
        _ => false,
    };
    !path.is_empty() && !is_there(path) && has_drive()
}

/// Where an open file really is, whatever its path says by now. As long as it is open without the right to delete it, nobody can move it
/// or a folder above it.
pub fn real_path(file: &File) -> io::Result<PathBuf> {
    let handle = HANDLE(file.as_raw_handle());
    let mut space = vec![0_u16; 1024];
    loop {
        // SAFETY: the handle is open as long as the file, and the space knows its length.
        let length = unsafe { GetFinalPathNameByHandleW(handle, &mut space, FILE_NAME_NORMALIZED) };
        let length = length as usize;
        if length == 0 {
            return Err(io::Error::last_os_error());
        }
        if length < space.len() {
            return Ok(PathBuf::from(OsString::from_wide(&space[..length])));
        }
        space.resize(length + 1, 0);
    }
}

/// The same without the marks that some programs do not understand.
pub(crate) fn plain_path(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    Some(match path.strip_prefix(r"\\?\UNC\") {
        Some(server) => format!(r"\\{server}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(path).to_owned(),
    })
}

/// Windows would stop the program with a question when it looks at a card reader without a card. Call it once, at the beginning.
pub fn never_ask_for_disks() {
    // SAFETY: a plain call.
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX) };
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::testing::TestFolder;

    #[test]
    fn what_was_on_a_drive_that_is_away_is_not_gone() {
        let test = TestFolder::new();
        assert!(is_gone_for_good(&test.at("nothing")));
        assert!(!is_gone_for_good(&test.file("something")));
        assert!(!is_gone_for_good(""));
        let mut letters = ('D'..='Z').map(|letter| format!(r"{letter}:\"));
        let Some(away) = letters.find(|root| !Path::new(root).exists()) else {
            return;
        };
        let app = format!(r"{away}Games\app.exe");
        assert!(!is_there(&app));
        assert!(!is_gone_for_good(&app));
    }

    #[test]
    fn an_open_file_knows_where_it_is() {
        let test = TestFolder::new();
        let name = "ق".repeat(200);
        let deep = format!(r"\\?\{}", test.at(&[&*name; 6].join(r"\")));
        fs::create_dir_all(&deep).unwrap();
        let path = format!(r"{deep}\file.txt");
        fs::write(&path, "x").unwrap();
        let file = File::open(&path).unwrap();
        assert_eq!(real_path(&file).unwrap(), fs::canonicalize(&path).unwrap());
        assert_eq!(plain_path(Path::new(r"\\?\C:\a")).unwrap(), r"C:\a");
        assert_eq!(plain_path(Path::new(r"\\?\UNC\a\b")).unwrap(), r"\\a\b");
    }
}
