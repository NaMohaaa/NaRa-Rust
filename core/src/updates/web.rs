use super::UpdateError;
use crate::log;
use crate::sync::Cancellation;
use std::io::{self, ErrorKind, Read};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread;
use std::time::{Duration, Instant};
use url::Url;

/// The part that goes online. It follows no redirect by itself, keeps no cookies and checks certificates.
pub trait Web: Send + Sync {
    /// Connecting and every single read of the body have to end by themselves after `patience`: whoever asked may be gone long
    /// before, and then only this closes the connection.
    fn get(
        &self,
        address: &Url,
        headers: &[(&str, &str)],
        patience: Duration,
    ) -> Result<Answer, WebError>;
}

pub struct Answer {
    pub status: u16,
    /// Where a redirect leads, as it was sent.
    pub location: Option<String>,
    /// Only when the server says it.
    pub length: Option<u64>,
    pub body: Box<dyn Read + Send>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebError {
    NoConnection,
    /// The certificate is not right: a network puts itself between NaRa and GitHub.
    NotSecure,
}

/// What stopped the reading of an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stop {
    Broken,
    Cancelled,
}

/// How often to look whether the user changed their mind.
pub(super) const LOOK: Duration = Duration::from_millis(50);
const PART: usize = 1 << 17;

/// An answer whose body arrives in parts, read by a thread of its own: a server that says nothing holds up nobody who has given up.
pub(super) struct Response {
    pub status: u16,
    pub location: Option<String>,
    pub length: Option<u64>,
    parts: Receiver<io::Result<Vec<u8>>>,
}

type Head = (u16, Option<String>, Option<u64>);

pub(super) fn get(
    web: &Arc<dyn Web>,
    address: &Url,
    headers: &[(&'static str, String)],
    patience: Duration,
    cancellation: &Cancellation,
) -> Result<Response, UpdateError> {
    let deadline = Instant::now() + patience;
    let (head_to, head) = mpsc::sync_channel(1);
    let (parts_to, parts) = mpsc::sync_channel(1);
    let (web, address, headers) = (Arc::clone(web), address.clone(), headers.to_vec());
    let reader = thread::Builder::new().name("download".into());
    let started = reader.spawn(move || {
        let headers: Vec<_> = headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
        match web.get(&address, &headers, patience) {
            Ok(answer) => {
                let head: Head = (answer.status, answer.location, answer.length);
                if head_to.send(Ok(head)).is_ok() {
                    pass_on(answer.body, &parts_to);
                }
            }
            Err(error) => drop(head_to.send(Err(error))),
        }
    });
    started.map_err(|error| {
        log::error(format_args!("Going online: {error}"));
        UpdateError::NoConnection
    })?;
    match wait(&head, deadline, cancellation) {
        Ok(Some(Ok((status, location, length)))) => Ok(Response {
            status,
            location,
            length,
            parts,
        }),
        Ok(Some(Err(WebError::NotSecure))) => Err(UpdateError::NotGitHub),
        Ok(Some(Err(WebError::NoConnection)) | None) => Err(UpdateError::NoConnection),
        Err(Stop::Cancelled) => Err(UpdateError::Cancelled),
        Err(Stop::Broken) => Err(UpdateError::Interrupted),
    }
}

fn pass_on(mut body: Box<dyn Read + Send>, to: &SyncSender<io::Result<Vec<u8>>>) {
    let mut buffer = vec![0; PART];
    loop {
        let part = match body.read(&mut buffer) {
            Ok(0) => return,
            Ok(count) => Ok(buffer[..count].to_vec()),
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => Err(error),
        };
        let is_last = part.is_err();
        if to.send(part).is_err() || is_last {
            return;
        }
    }
}

/// `None` when nothing more comes.
fn wait<T>(
    from: &Receiver<T>,
    deadline: Instant,
    cancellation: &Cancellation,
) -> Result<Option<T>, Stop> {
    loop {
        if cancellation.is_cancelled() {
            return Err(Stop::Cancelled);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        match from.recv_timeout(left.min(LOOK)) {
            Ok(value) => return Ok(Some(value)),
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
            Err(RecvTimeoutError::Timeout) if left.is_zero() => return Err(Stop::Broken),
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

impl Response {
    /// The next part of the body, `None` at its end.
    pub fn next(
        &self,
        deadline: Instant,
        cancellation: &Cancellation,
    ) -> Result<Option<Vec<u8>>, Stop> {
        match wait(&self.parts, deadline, cancellation)? {
            Some(Ok(part)) => Ok(Some(part)),
            Some(Err(error)) => {
                log::warn(format_args!("The connection broke: {error}"));
                Err(Stop::Broken)
            }
            None => Ok(None),
        }
    }
}
