use super::event::Event;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FILE_ACTION, FILE_ACTION_MODIFIED, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, ReadDirectoryChangesW,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

/// In numbers of 32 bits, since that is how the entries are laid out. More than 64 KB is refused by servers.
const SPACE: usize = 8 * 1024;

/// One change in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// From the watched folder on.
    pub name: String,
    /// Only the content is new. Otherwise something came, went or got another name.
    pub is_content: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Folders,
    FilesAndFolders,
}

/// Asks Windows to tell of the changes in a folder. The thread that asks has to go on living.
pub struct FolderChanges {
    folder: File,
    is_deep: bool,
    what: What,
    event: Event,
    /// Windows writes into both while a request is under way, so they have a place that does not move.
    space: Box<[u32; SPACE]>,
    request: Box<OVERLAPPED>,
    is_asking: bool,
}

impl FolderChanges {
    pub fn new(folder: &str, is_deep: bool, what: What) -> io::Result<Self> {
        let folder = OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY.0)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
            .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED).0)
            .open(folder)?;
        let mut changes = Self {
            folder,
            is_deep,
            what,
            event: Event::new()?,
            space: Box::new([0; SPACE]),
            request: Box::default(),
            is_asking: false,
        };
        changes.ask()?;
        Ok(changes)
    }

    /// Happens when there are [`changes`](Self::changes).
    pub fn event(&self) -> &Event {
        &self.event
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.folder.as_raw_handle())
    }

    fn ask(&mut self) -> io::Result<()> {
        *self.request = OVERLAPPED {
            hEvent: self.event.handle(),
            ..Default::default()
        };
        let what: FILE_NOTIFY_CHANGE = match self.what {
            What::Folders => FILE_NOTIFY_CHANGE_DIR_NAME,
            What::FilesAndFolders => {
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_DIR_NAME
                    | FILE_NOTIFY_CHANGE_LAST_WRITE
                    | FILE_NOTIFY_CHANGE_SIZE
            }
        };
        let to = self.space.as_mut_ptr().cast();
        let length = size_of_val(&*self.space) as u32;
        let request = Some(&raw mut *self.request);
        // SAFETY: no other request is under way, and `space` and `request` stay where they are until this one has ended, for which
        // `changes` and `drop` wait.
        unsafe {
            ReadDirectoryChangesW(
                self.handle(),
                to,
                length,
                self.is_deep,
                what,
                None,
                request,
                None,
            )
        }?;
        self.is_asking = true;
        Ok(())
    }

    /// What has changed since the last time. An error means that changes were lost, or that the folder is gone.
    pub fn changes(&mut self) -> io::Result<Vec<Change>> {
        let length = self.finish()?;
        if length == 0 {
            return Err(io::Error::other("Too much changed at once"));
        }
        let changes = read(&self.space[..], length as usize);
        self.ask()?;
        Ok(changes)
    }

    fn finish(&mut self) -> io::Result<u32> {
        if !self.is_asking {
            return Err(io::Error::other("Nobody has asked"));
        }
        let mut length = 0;
        // SAFETY: the request that `ask` made with this folder; waiting for its end is what makes `space` ours again.
        let result =
            unsafe { GetOverlappedResult(self.handle(), &*self.request, &mut length, true) };
        self.is_asking = false;
        result?;
        Ok(length)
    }
}

impl Drop for FolderChanges {
    fn drop(&mut self) {
        // SAFETY: the folder is open and the request is where it was made.
        let _ = unsafe { CancelIoEx(self.handle(), Some(&raw const *self.request)) };
        let _ = self.finish();
    }
}

/// Each entry: how far it is to the next one, what happened, the length of the name in bytes, the name.
fn read(space: &[u32], length: usize) -> Vec<Change> {
    // A name with an odd number of letters ends in the middle of a number.
    let space = &space[..length.div_ceil(4).min(space.len())];
    let (mut changes, mut at) = (Vec::new(), 0);
    while let Some([next, action, bytes, name @ ..]) = space.get(at..) {
        let units = name
            .iter()
            .flat_map(|two| [*two as u16, (two >> 16) as u16]);
        let units: Vec<u16> = units.take(*bytes as usize / 2).collect();
        changes.push(Change {
            name: String::from_utf16_lossy(&units),
            is_content: FILE_ACTION(*action) == FILE_ACTION_MODIFIED,
        });
        if *next == 0 {
            break;
        }
        at += *next as usize / 4;
    }
    changes
}
