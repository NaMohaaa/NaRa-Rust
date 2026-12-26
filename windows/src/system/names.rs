use nara_core::chars;
use std::cmp::Ordering;
use windows::Win32::Globalization::{
    COMPARE_STRING_FLAGS, CSTR_EQUAL, CSTR_GREATER_THAN, CSTR_LESS_THAN, CompareStringEx,
    NORM_IGNORECASE, SORT_DIGITSASNUMBERS,
};
use windows::core::{HSTRING, PCWSTR};

/// The order in which people look for a name in their own language, with "App 2" before "App 10".
pub fn compare_names(a: &str, b: &str) -> Ordering {
    let how = COMPARE_STRING_FLAGS(NORM_IGNORECASE.0 | SORT_DIGITSASNUMBERS.0);
    let (first, second) = (HSTRING::from(a), HSTRING::from(b));
    // SAFETY: the texts live as long as the call, and no language means that of the user.
    let result = unsafe { CompareStringEx(PCWSTR::null(), how, &first, &second, None, None, None) };
    match result {
        CSTR_LESS_THAN => Ordering::Less,
        CSTR_EQUAL => Ordering::Equal,
        CSTR_GREATER_THAN => Ordering::Greater,
        _ => chars::compare_ignoring_case(a, b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sorted_the_way_people_look_for_them() {
        let mut names = [
            "app 10",
            "Zoom",
            "App 2",
            "édit",
            "Editor",
            "ديسكورد",
            "app 2",
        ];
        names.sort_by(|a, b| compare_names(a, b));
        let place = |name: &str| names.iter().position(|n| *n == name);
        assert!(place("App 2") < place("app 10"));
        assert!(place("édit") < place("Editor") && place("Editor") < place("Zoom"));
        assert_eq!(compare_names("STEAM", "steam"), Ordering::Equal);
    }
}
