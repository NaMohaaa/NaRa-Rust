use crate::system::{Hive, Key};
use windows_version::OsVersion;

/// Whether Windows can lay a tinted picture of the wallpaper behind a window. Older ones leave such a window see-through.
pub fn has_mica() -> bool {
    OsVersion::current() >= OsVersion::new(10, 0, 0, 22523)
}

/// The colour that the user chose for Windows, as #RRGGBB.
pub fn accent_color() -> Option<String> {
    let key = Key::open(Hive::CurrentUser, r"Software\Microsoft\Windows\DWM")?;
    Some(hex(key.number("AccentColor")?))
}

/// Windows keeps it the other way round, with red in the lowest byte.
fn hex(stored: u32) -> String {
    let [red, green, blue, _] = stored.to_le_bytes();
    format!("#{red:02X}{green:02X}{blue:02X}")
}

#[cfg(test)]
mod tests {
    use super::hex;

    #[test]
    fn red_is_the_lowest_byte() {
        assert_eq!(hex(0xFFD4_7800), "#0078D4");
    }
}
