#![allow(clippy::unwrap_used)]

use super::*;
use windows::Win32::Foundation::E_ACCESSDENIED;

#[test]
fn errors_while_connecting_say_what_is_missing() {
    let states = [
        REGDB_E_CLASSNOTREG,
        E_NOINTERFACE,
        BY_POLICY,
        E_ACCESSDENIED,
    ]
    .map(state_after);
    let expected = [
        StoreState::Missing,
        StoreState::Outdated,
        StoreState::Blocked,
        StoreState::Offline,
    ];
    assert_eq!(states, expected);
}

#[test]
fn progress_is_a_share_of_the_total() {
    let step = |state, done, total| {
        translate(InstallProgress {
            State: state,
            BytesDownloaded: done,
            BytesRequired: total,
            ..InstallProgress::default()
        })
    };
    use PackageInstallProgressState as State;
    use StoreProgress::{Downloading, Finishing, Installing, Waiting};
    assert_eq!(step(State::Queued, 0, 0), Waiting);
    assert_eq!(step(State::Downloading, 5, 0), Downloading(None));
    assert_eq!(step(State::Downloading, 1, 3), Downloading(Some(0.33)));
    assert_eq!(step(State::Downloading, 9, 3), Downloading(Some(1.0)));
    assert_eq!(step(State::Installing, 0, 0), Installing);
    assert_eq!(step(State::PostInstall, 0, 0), Finishing);
    assert_eq!(step(State::Finished, 0, 0), Finishing);
}

#[test]
fn nothing_is_not_an_error() {
    assert_eq!(optional::<u8>(Err(Error::empty())).unwrap(), None);
    assert_eq!(optional(Ok(1)).unwrap(), Some(1));
    assert!(optional::<u8>(Err(E_ACCESSDENIED.into())).is_err());
}

/// Goes online, so only when it is asked for: `cargo test -p nara-windows -- --ignored winget`. It installs nothing.
#[test]
#[ignore = "goes online"]
fn winget_answers() {
    let description = env::current_exe().unwrap().with_file_name(DESCRIPTION);
    let original = concat!(env!("CARGO_MANIFEST_DIR"), "/winget/");
    std::fs::copy(format!("{original}{DESCRIPTION}"), description).unwrap();
    let store = WingetStore::new();
    let start = Instant::now();
    assert_eq!(store.open(), StoreState::Ready);
    println!("connected after {:?}", start.elapsed());
    let ids = ["Discord.Discord", "Nobody.HasThis", "valve.steam"].map(String::from);
    let found = store.find(&ids).unwrap();
    let names: Vec<_> = found.iter().map(|app| app.name.as_str()).collect();
    assert_eq!(names, ["Discord", "Steam"]);
    let found = store.search(" vlc ").unwrap();
    assert_eq!(found[0].id, "VideoLAN.VLC");
    assert!(found.len() <= MOST_RESULTS);
    println!("searched after {:?}", start.elapsed());
    let details = store.details("Valve.Steam").unwrap().unwrap();
    assert_eq!(
        (&*details.name, &*details.publisher),
        ("Steam", "Valve Corporation")
    );
    assert!(!details.version.is_empty());
    assert_eq!(store.details("Nobody.HasThis").unwrap(), None);
    println!("{details:?} after {:?}", start.elapsed());
    let installed = store.installed().unwrap();
    assert!(!installed.is_empty());
    assert!(installed.iter().all(|app| app.installed.is_some()));
    println!("{} installed after {:?}", installed.len(), start.elapsed());
    // Nothing is installed that is not there, or whose terms are others than those that were accepted.
    let nobody = Cancellation::default();
    let install = |id, terms: &[StoreTerms]| store.install(id, terms, &|_| {}, &nobody);
    let failed = StoreResult::Failed;
    assert_eq!(install("Nobody.HasThis", &[]), failed(StoreError::Gone));
    let terms = [StoreTerms {
        title: Some("Another one".into()),
        text: None,
        url: None,
    }];
    let result = install("Valve.Steam", &terms);
    assert_eq!(result, failed(StoreError::TermsNotAccepted));
    nobody.cancel();
    assert_eq!(
        store.install("Valve.Steam", &details.terms, &|_| {}, &nobody),
        StoreResult::Cancelled
    );
}
