#![allow(clippy::unwrap_used)]

use super::*;
use crate::testing::TestFolder;
use nara_core::updates::{Web, WebError};
use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use url::Url;

#[test]
fn the_setup_is_told_where_this_copy_is() {
    let command = command(
        Path::new(r"C:\Data\NaRa-Setup-1.2.0.exe"),
        Path::new(r"C:\My Programs\NaRa\"),
    );
    let arguments: Vec<_> = command.get_args().collect();
    let expected = [
        "/SILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
        "/UPDATE=1",
        r"/DIR=C:\My Programs\NaRa",
    ];
    assert_eq!(arguments, expected.map(OsStr::new));
    let command = super::command(Path::new("a.exe"), Path::new(r"D:\"));
    assert_eq!(command.get_args().last(), Some(OsStr::new(r"/DIR=D:\")));
}

#[test]
fn only_a_copy_with_an_uninstaller_was_installed() {
    let test = TestFolder::new();
    let folder = test.folder("app");
    assert!(!is_installed(Path::new(&folder)));
    test.file(r"app\unins000.exe");
    assert!(is_installed(Path::new(&folder)));
}

/// With a harmless program of Windows in place of the setup: it does not know the arguments and ends with an error.
#[test]
fn a_file_that_is_locked_against_changes_can_still_be_started() {
    let test = TestFolder::new();
    let copy = test.at("NaRa-Setup-1.2.0.exe");
    fs::copy(
        format!(r"{}\where.exe", crate::system::system_folder()),
        &copy,
    )
    .unwrap();
    let locked = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&copy)
        .unwrap();
    let status = run(Path::new(&copy), Path::new(&test.at("app"))).unwrap();
    assert!(!status.success());
    drop(locked);
}

#[test]
fn what_windows_does_not_start_is_an_error_for_the_user() {
    let test = TestFolder::new();
    let broken = test.write("NaRa-Setup-1.2.0.exe", b"not a program");
    let result = run(Path::new(&broken), Path::new(&broken));
    assert_eq!(result.unwrap_err(), UpdateError::NotStarted);
}

/// Answers once with these bytes, and says what it was asked.
fn serve(answer: &'static str, pause: Duration) -> (Url, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (sender, asked) = mpsc::channel();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut text = Vec::new();
        let mut byte = [0];
        while !text.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
            text.push(byte[0]);
        }
        sender.send(String::from_utf8(text).unwrap()).unwrap();
        stream.write_all(answer.as_bytes()).unwrap();
        thread::sleep(pause);
    });
    let address = format!("http://127.0.0.1:{port}/a%20b?c=d");
    (Url::parse(&address).unwrap(), asked)
}

const PLAIN: WinHttp = WinHttp { allows_plain: true };
const SECOND: Duration = Duration::from_secs(1);

#[test]
fn asks_with_these_headers_and_reads_the_answer() {
    let (address, asked) = serve(
        "HTTP/1.1 302 Found\r\nLocation: https://elsewhere.test/x\r\nSet-Cookie: a=b\r\nContent-Length: 5\r\n\r\nhello",
        Duration::ZERO,
    );
    let headers = [("User-Agent", "NaRa/1.2.3"), ("Accept", "text/plain")];
    let mut answer = PLAIN.get(&address, &headers, 5 * SECOND).unwrap();
    assert_eq!(answer.status, 302);
    assert_eq!(answer.location.as_deref(), Some("https://elsewhere.test/x"));
    assert_eq!(answer.length, Some(5));
    let mut body = String::new();
    answer.body.read_to_string(&mut body).unwrap();
    assert_eq!(body, "hello");
    let asked = asked.recv().unwrap();
    assert!(asked.starts_with("GET /a%20b?c=d HTTP/1.1\r\n"), "{asked}");
    assert!(asked.contains("User-Agent: NaRa/1.2.3\r\n"));
    assert!(asked.contains("Accept: text/plain\r\n"));
    assert!(!asked.contains("Cookie"));
}

#[test]
fn silence_ends_the_reading() {
    let (address, _asked) = serve(
        "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhello",
        10 * SECOND,
    );
    let mut answer = PLAIN.get(&address, &[], SECOND).unwrap();
    let start = Instant::now();
    let mut body = Vec::new();
    assert!(answer.body.read_to_end(&mut body).is_err());
    assert_eq!(body, b"hello");
    assert!(start.elapsed() < 5 * SECOND);
}

/// Slow is not silent: every part that has arrived counts.
#[test]
fn a_slow_answer_is_read_piece_by_piece() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/", listener.local_addr().unwrap());
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]).unwrap();
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n")
            .unwrap();
        for byte in b"slow" {
            thread::sleep(SECOND * 2 / 5);
            stream.write_all(&[*byte]).unwrap();
        }
    });
    let mut answer = PLAIN
        .get(&Url::parse(&address).unwrap(), &[], SECOND)
        .unwrap();
    let mut space = vec![0; 128 * 1024];
    assert_eq!(answer.body.read(&mut space).unwrap(), 1);
    let mut rest = String::new();
    answer.body.read_to_string(&mut rest).unwrap();
    assert_eq!(rest, "low");
}

#[test]
fn a_connection_that_breaks_off_is_an_error() {
    let (address, _asked) = serve(
        "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhello",
        Duration::ZERO,
    );
    let mut answer = PLAIN.get(&address, &[], 5 * SECOND).unwrap();
    assert!(answer.body.read_to_end(&mut Vec::new()).is_err());
}

#[test]
fn nobody_there_and_not_secure_are_told_apart() {
    let get = |web: &WinHttp, address: &str| {
        let result = web.get(&Url::parse(address).unwrap(), &[], SECOND);
        result.err().unwrap()
    };
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let nobody = format!("https://127.0.0.1:{port}/");
    assert_eq!(get(&WinHttp::default(), &nobody), WebError::NoConnection);
    // It is not even asked without encryption.
    assert_eq!(
        get(&WinHttp::default(), "http://127.0.0.1/"),
        WebError::NotSecure
    );
    // And somebody who does not know how to encrypt is not GitHub.
    let (address, _asked) = serve("HTTP/1.1 200 OK\r\n\r\n", Duration::ZERO);
    let address = address.as_str().replace("http:", "https:");
    let _ = get(&WinHttp::default(), &address);
}

/// Goes online: `cargo test -p nara-windows -- --ignored github`.
#[test]
#[ignore = "goes online"]
fn github_answers() {
    let address =
        Url::parse("https://api.github.com/repos/NaMohaaa/NEXUS/releases/latest").unwrap();
    let mut answer = WinHttp::default()
        .get(&address, &[("User-Agent", "NaRa/0.0.0")], 30 * SECOND)
        .unwrap();
    assert_eq!(answer.status, 200);
    let mut body = String::new();
    answer.body.read_to_string(&mut body).unwrap();
    assert!(body.contains("tag_name"));
    let wrong = Url::parse("https://wrong.host.badssl.com/").unwrap();
    let error = WinHttp::default().get(&wrong, &[], 30 * SECOND).err();
    assert_eq!(error, Some(WebError::NotSecure));
}
