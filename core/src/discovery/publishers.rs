use super::names;
use crate::chars;
use crate::pattern::Pattern;

/// A name fit for display, or `None` for certificate subjects, unresolved resources and what templates left behind.
pub fn clean(publisher: Option<&str>) -> Option<String> {
    let text = publisher?.trim().trim_matches('"').trim();
    (!text.is_empty() && chars::length(text) <= 100 && !UNUSABLE.is_match(text))
        .then(|| text.to_owned())
}

/// "Mozilla" and "Mozilla Corporation", "Microsoft" and "Microsoft Corporation" are the same company.
pub fn same(a: Option<&str>, b: Option<&str>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    let first = first_word(a);
    chars::length(&first) > 1 && first == first_word(b)
}

fn first_word(name: &str) -> String {
    name.split([' ', ',', '.', '(', '/'])
        .filter(|word| !word.is_empty())
        .find(|word| {
            !chars::same_ignoring_case(word, "the") && !chars::same_ignoring_case(word, "www")
        })
        .map_or_else(String::new, names::fold)
}

static UNUSABLE: Pattern = Pattern::new(&[
    r"^(?:CN|O|OU)=|ms-resource|^@\{|^todo|[\\]|^<.*>$|^(?:unknown|n/?a|none|default company(?: name)?|my company.*|your company.*|company(?: ?name)?|publisher)$|^\{?[0-9a-f]{8}-[0-9a-f\-]{27}\}?$",
]);

#[cfg(test)]
pub const PATTERNS: &[&Pattern] = &[&UNUSABLE];
