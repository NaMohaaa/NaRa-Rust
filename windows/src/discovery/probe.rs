use nara_core::catalog;
use nara_core::chars;
use nara_core::discovery::{PathProbe, PathState, is_on_server};
use std::collections::HashMap;
use std::path::{Component, Path};
use std::sync::mpsc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::WindowsProgramming::DRIVE_REMOTE;
use windows::core::HSTRING;

/// A server that is off takes 20 seconds and more to say so.
const PATIENCE: Duration = Duration::from_secs(4);

/// Asks the disk, and each question only once. Meant for one scan.
#[derive(Default)]
pub struct DiskProbe {
    paths: Mutex<HashMap<String, PathState>>,
    drives: Mutex<HashMap<String, PathState>>,
    connected: Mutex<HashMap<String, bool>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn remember<T: Copy>(known: &Mutex<HashMap<String, T>>, key: &str, ask: impl FnOnce() -> T) -> T {
    let key = chars::upper(key);
    if let Some(answer) = lock(known).get(&key) {
        return *answer;
    }
    // Not under the lock, since asking can take long.
    let answer = ask();
    lock(known).insert(key, answer);
    answer
}

/// `C:` of `C:\a\b`.
fn drive(path: &str) -> Option<&str> {
    matches!(path.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic())
        .then(|| &path[..2])
}

fn is_network_drive(drive: &str) -> bool {
    // SAFETY: the text lives as long as the call.
    unsafe { GetDriveTypeW(&HSTRING::from(format!(r"{drive}\"))) == DRIVE_REMOTE }
}

/// On a server or a network drive. The server is not asked.
pub fn is_remote(path: &str) -> bool {
    is_on_server(path) || drive(path).is_some_and(is_network_drive)
}

impl PathProbe for DiskProbe {
    fn check(&self, path: &str) -> PathState {
        remember(&self.paths, path, || {
            // A dead server would hold everything up, so what is on the network is believed to be there.
            if is_on_server(path) {
                return PathState::Away;
            }
            let Some(drive) = drive(path).filter(|_| path.len() > 2) else {
                return PathState::Missing;
            };
            let state = remember(&self.drives, drive, || {
                let root = format!(r"{drive}\");
                if is_network_drive(drive) || !Path::new(&root).is_dir() {
                    PathState::Away
                } else {
                    PathState::Exists
                }
            });
            match state {
                PathState::Exists if !Path::new(path).exists() => PathState::Missing,
                state => state,
            }
        })
    }
}

impl catalog::DiskProbe for DiskProbe {
    /// Asks servers too, but does not wait for them for long.
    fn is_connected(&self, path: &str) -> bool {
        let mut parts = Path::new(path).components();
        let Some(Component::Prefix(prefix)) = parts.next() else {
            return false;
        };
        let mut root = prefix.as_os_str().to_owned();
        root.push(r"\");
        let name = root.to_string_lossy().into_owned();
        remember(&self.connected, &name, || {
            let (to_answer, answer) = mpsc::channel();
            thread::spawn(move || to_answer.send(Path::new(&root).is_dir()));
            answer.recv_timeout(PATIENCE).unwrap_or(false)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nara_core::catalog::DiskProbe as _;

    #[test]
    fn missing_files_are_told_from_missing_drives() {
        let probe = DiskProbe::default();
        let windows = std::env::var("SystemRoot").unwrap_or_default();
        let unused = ('D'..='Z').find(|d| !Path::new(&format!(r"{d}:\")).is_dir());
        assert_eq!(probe.check(&windows), PathState::Exists);
        assert_eq!(
            probe.check(&format!(r"{windows}\nothing here")),
            PathState::Missing
        );
        assert_eq!(probe.check(r"\\server\share\a.exe"), PathState::Away);
        for text in ["", "C:", "a.exe", "::{1}", "ü:\\a"] {
            assert_eq!(probe.check(text), PathState::Missing, "{text}");
        }
        assert!(probe.is_connected(&windows));
        assert!(!probe.is_connected("a.exe"));
        if let Some(drive) = unused {
            assert_eq!(probe.check(&format!(r"{drive}:\a.exe")), PathState::Away);
            assert!(!probe.is_connected(&format!(r"{drive}:\a.exe")));
        }
    }
}
