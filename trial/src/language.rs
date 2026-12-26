#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Arabic,
}

impl Language {
    /// `--lang ar` opens the trial in Arabic. Everything else is English.
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Self {
        let mut args = args.into_iter().skip_while(|arg| arg != "--lang").skip(1);
        match args.next().as_deref() {
            Some("ar") => Self::Arabic,
            _ => Self::English,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Arabic => "ar",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(args: &[&str]) -> Language {
        Language::from_args(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn only_ar_after_lang_means_arabic() {
        assert_eq!(of(&["nara", "--lang", "ar"]), Language::Arabic);
        assert_eq!(of(&["nara", "--lang", "en"]), Language::English);
        assert_eq!(of(&["nara", "--lang"]), Language::English);
        assert_eq!(of(&["nara", "ar"]), Language::English);
        assert_eq!(of(&[]), Language::English);
    }
}
