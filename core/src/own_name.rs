//! NaRa was called NEXUS up to version 1.1.0. What it left on a PC under that name still belongs to it.

use crate::chars::same_ignoring_case;
use crate::discovery::file_name_without_extension;

pub const PUBLISHER: &str = "NaMoha";

pub fn is(name: &str) -> bool {
    ["NaRa", "NEXUS"]
        .iter()
        .any(|own| same_ignoring_case(own, name))
}

/// Other programs are called Nexus.exe too, so whoever has more than the path should look at the publisher as well.
pub fn is_program(file: &str) -> bool {
    file.rfind('.')
        .is_some_and(|dot| same_ignoring_case(&file[dot..], ".exe"))
        && is(file_name_without_extension(file))
}
