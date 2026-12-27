//! NaRa was called NEXUS up to version 1.1.0. What it left on a PC under that name still belongs to it.

use crate::chars::same_ignoring_case;
use crate::discovery::file_name_without_extension;

pub const PUBLISHER: &str = "NaMoha";

/// What this version calls itself where Windows or the disk needs a name. It is not simply "NaRa", so that it can be on a PC together
/// with the one written in C# without touching its things.
pub const NOW: &str = "NaRa Rust";

/// Every name under which NaRa has ever put something on a PC.
pub const ALL: [&str; 3] = ["NaRa", "NEXUS", NOW];

pub fn is(name: &str) -> bool {
    ALL.iter().any(|own| same_ignoring_case(own, name))
}

/// A name that cargo gives to a program has no spaces.
const BUILT: &str = "nara-rust";

/// Other programs are called Nexus.exe too, so whoever has more than the path should look at the publisher as well.
pub fn is_program(file: &str) -> bool {
    let name = file_name_without_extension(file);
    file.rfind('.')
        .is_some_and(|dot| same_ignoring_case(&file[dot..], ".exe"))
        && (is(name) || same_ignoring_case(name, BUILT))
}
