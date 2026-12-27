//! Answers like GitHub, from a list of addresses. Anything not on it fails the test, so nothing goes online.

#![allow(clippy::unwrap_used)]
#![allow(dead_code)] // every test file uses only a part

use nara_core::updates::{Answer, Feed, Update, Version, Web, WebError};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{self, Cursor, Read};
use std::sync::Mutex;
use std::time::Duration;
use url::Url;

pub const FEED: Feed = Feed {
    repository: "NaMohaaa/NEXUS",
    setups: &["NaRa-Setup-", "NEXUS-Setup-"],
};
pub const API: &str = "https://api.github.com/repos/NaMohaaa/NEXUS/releases/latest";
pub const STORAGE: &str = "https://release-assets.githubusercontent.com/setup?token=1";

type Reply = Box<dyn Fn() -> Result<Answer, WebError> + Send + Sync>;

#[derive(Default)]
pub struct FakeGitHub {
    answers: Mutex<HashMap<String, Reply>>,
    /// The addresses that were asked for, with the headers.
    pub requests: Mutex<Vec<(String, Vec<String>)>>,
}

impl FakeGitHub {
    pub fn on(
        &self,
        address: &str,
        answer: impl Fn() -> Result<Answer, WebError> + Send + Sync + 'static,
    ) {
        let mut answers = self.answers.lock().unwrap();
        answers.insert(address.into(), Box::new(answer));
    }

    pub fn asked(&self) -> Vec<String> {
        let requests = self.requests.lock().unwrap();
        requests
            .iter()
            .map(|(address, _)| address.clone())
            .collect()
    }

    pub fn count_of(&self, address: &str) -> usize {
        self.asked().iter().filter(|a| *a == address).count()
    }
}

impl Web for FakeGitHub {
    fn get(
        &self,
        address: &Url,
        headers: &[(&str, &str)],
        _: Duration,
    ) -> Result<Answer, WebError> {
        let headers = headers.iter().map(|(n, v)| format!("{n}: {v}")).collect();
        let request = (address.to_string(), headers);
        self.requests.lock().unwrap().push(request);
        let answers = self.answers.lock().unwrap();
        let answer = answers.get(address.as_str());
        answer.unwrap_or_else(|| panic!("Unexpected request: {address}"))()
    }
}

pub fn setup() -> Vec<u8> {
    (0..300_000_u32).map(|i| (i * 7 % 251) as u8).collect()
}

pub fn sha256(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn address_of(version: &str) -> String {
    format!(
        "https://github.com/NaMohaaa/NEXUS/releases/download/v{version}/NaRa-Setup-{version}.exe"
    )
}

/// A release the way GitHub describes it. The tests change one thing at a time.
pub fn release(version: &str) -> Value {
    json!({
        "tag_name": format!("v{version}"), "draft": false, "prerelease": false, "body": "New things",
        "assets": [{ "name": "Source.zip", "size": 1 }, {
            "name": format!("NaRa-Setup-{version}.exe"),
            "size": 300_000,
            "browser_download_url": address_of(version),
            "digest": format!("sha256:{}", sha256(&setup())),
        }],
    })
}

pub fn with(mut release: Value, name: &str, value: Value) -> Value {
    release[name] = value;
    release
}

pub fn with_asset(mut release: Value, name: &str, value: Value) -> Value {
    release["assets"][1][name] = value;
    release
}

pub fn update(version: &str) -> Update {
    let json = release(version).to_string();
    let update = FEED.parse(json.as_bytes(), Version(1, 1, 0));
    update.unwrap().unwrap()
}

pub fn reply(status: u16, body: impl Read + Send + 'static) -> Answer {
    Answer {
        status,
        location: None,
        length: None,
        body: Box::new(body),
    }
}

/// Without a length, as a server may send it, so that only counting reveals what is wrong.
pub fn body(bytes: Vec<u8>) -> Result<Answer, WebError> {
    Ok(reply(200, Cursor::new(bytes)))
}

pub fn json_reply(json: &Value) -> Result<Answer, WebError> {
    body(json.to_string().into_bytes())
}

pub fn status(status: u16) -> Result<Answer, WebError> {
    Ok(reply(status, Cursor::new(b"{\"message\":\"no\"}")))
}

pub fn redirect(address: &str) -> Result<Answer, WebError> {
    Ok(Answer {
        location: Some(address.into()),
        ..reply(302, io::empty())
    })
}

/// Delivers some bytes and then does what the test says: break, or wait.
pub struct Troubled<F>(pub Option<Vec<u8>>, pub F);

impl<F: FnMut() -> io::Result<usize>> Read for Troubled<F> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self.0.take() {
            Some(start) => {
                buffer[..start.len()].copy_from_slice(&start);
                Ok(start.len())
            }
            None => self.1(),
        }
    }
}
