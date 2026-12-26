use crate::language::{Language, Value};

/// What went wrong, as far as it changes what the user can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreError {
    Unreachable,
    Gone,
    TermsNotAccepted,
    /// At the question of Windows whether the setup may change the PC.
    Declined,
    NotTheAnnouncedFile,
    TakenByScanner,
    RunsAsAdministrator,
    AppIsOpen,
    FileInUse,
    NoSpace,
    RestartFirst,
    ForbiddenByAdministrator,
    AlreadyInstalled,
    DownloadFailed,
    /// The app's own setup, with its exit code.
    Setup(u32),
    /// An HRESULT that nobody has words for.
    Windows(u32),
    Unfinished,
    /// NaRa's own mistake.
    Unknown,
}

/// The setup did its work, and only a restart of Windows is missing. WinGet has a field for that, but never fills it in.
pub fn is_restart(error: u32, installer: u32) -> bool {
    error == 0x8A15_010B || matches!(installer, 3010 | 1641)
}

impl StoreError {
    /// From the name of WinGet's `InstallResultStatus`, its HRESULT and the exit code of the app's own setup. Empty or 0 when there
    /// is none.
    pub fn explain(status: &str, error: u32, installer: u32) -> Self {
        match (error, installer, status) {
            // As such, from the setup, or as the message of msiexec.
            (0x8007_04C7 | 0x8A15_010C, _, _) | (_, 1223 | 1602, _) => Self::Declined,
            (0x8A15_0011, _, _) => Self::NotTheAnnouncedFile,
            (0x8007_00E1 | 0x8007_00E2 | 0x8A15_002D, _, _) => Self::TakenByScanner,
            (0x8A15_0056, _, _) => Self::RunsAsAdministrator,
            (0x8A15_0101 | 0x8A15_0102, _, _) | (_, 1618, _) => Self::AppIsOpen,
            (0x8A15_0103 | 0x8A15_0111, _, _) => Self::FileInUse,
            (0x8A15_0105 | 0x8007_0070, _, _) => Self::NoSpace,
            (0x8A15_010A | 0x8A15_0109, _, _) => Self::RestartFirst,
            (0x8A15_010F | 0x8A15_003A, _, _) | (_, _, "BlockedByPolicy") => {
                Self::ForbiddenByAdministrator
            }
            (0x8A15_010D, _, _) | (_, _, "NoApplicableUpgrade") => Self::AlreadyInstalled,
            (_, _, "NoApplicableInstallers") => Self::Gone,
            (0x8A15_0107, _, _) | (_, _, "DownloadError") => Self::DownloadFailed,
            (_, _, "PackageAgreementsNotAccepted") => Self::TermsNotAccepted,
            (0, 0, _) => Self::Unfinished,
            (_, 0, _) => Self::Windows(error),
            _ => Self::Setup(installer),
        }
    }

    /// A sentence that says what to do.
    pub fn text(self, language: Language) -> String {
        let text = match self {
            Self::Unreachable => language.text(
                "NaRa can't reach the list of apps. Check your internet connection and try again.",
            ),
            Self::Gone => language.text("This app is no longer offered for this PC."),
            Self::TermsNotAccepted => {
                language.text("This app has terms that have to be accepted first. Try again.")
            }
            Self::Declined => language.text("It was cancelled."),
            Self::NotTheAnnouncedFile => language.text(
                "The downloaded file is not the one the maker announced, so it was not opened. Try again in a day or two.",
            ),
            Self::TakenByScanner => language.text(
                "Windows or your virus scanner blocked the downloaded file, so it was not opened.",
            ),
            Self::RunsAsAdministrator => language.text(
                "This app can't be installed while NaRa runs as administrator. Start NaRa normally and try again.",
            ),
            Self::AppIsOpen => language.text(
                "The app is open, or another installation is running. Close it and try again.",
            ),
            Self::FileInUse => {
                language.text("A file of the app is in use. Close the app and try again.")
            }
            Self::NoSpace => language.text("There is not enough space on the drive."),
            Self::RestartFirst => language.text("Restart Windows and try again."),
            Self::ForbiddenByAdministrator => {
                language.text("An administrator has blocked this on this PC.")
            }
            Self::AlreadyInstalled => language.text("It is already installed."),
            Self::DownloadFailed => language.text(
                "The download didn't finish. Check your internet connection and try again.",
            ),
            Self::Setup(code) => {
                let code = [Value::Number(code.into())];
                return language.fill("The app's own setup stopped with error {0}.", &code);
            }
            Self::Windows(error) => {
                let error = format!("0x{error:08X}");
                return language.fill("Windows reports error {0}.", &[Value::Text(&error)]);
            }
            Self::Unfinished => language.text("The installation didn't finish."),
            Self::Unknown => language.text("That didn't work."),
        };
        text.to_owned()
    }
}
