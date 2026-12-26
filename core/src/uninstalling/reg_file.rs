//! Text of the .reg files NaRa writes itself. Whole keys are exported by Windows' own reg.exe.

use super::Leftover;

const HEADER: &str = "Windows Registry Editor Version 5.00\r\n";

/// Puts one text value back when it is opened.
pub fn value(key: &str, name: &str, text: &str, is_expandable: bool) -> String {
    // Text with line breaks cannot be written in quotes; the byte form can hold anything.
    let data = if is_expandable || text.contains(char::is_control) {
        let bytes: Vec<_> = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let kind = if is_expandable { 2 } else { 1 };
        format!("hex({kind}):{}", bytes.join(","))
    } else {
        format!("\"{}\"", escape(text))
    };
    format!("{HEADER}\r\n[{key}]\r\n\"{}\"={data}\r\n", escape(name))
}

/// Removes exactly these keys and values when it is imported.
pub fn removal(items: &[Leftover]) -> String {
    let items = items.iter().map(|item| match &item.value_name {
        None => format!("\r\n[-{}]\r\n", item.path),
        Some(name) => format!("\r\n[{}]\r\n\"{}\"=-\r\n", item.path, escape(name)),
    });
    std::iter::once(HEADER.to_owned()).chain(items).collect()
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}
