//! The shortcut that works in every app.

use crate::host::Host;
use crate::windows;
use nara_core::language::Value;
use nara_core::model::{Hotkey, HotkeyAction};
use nara_core::{lock, log};
use std::sync::Arc;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

/// Tried on the very first start when the usual one is taken. A global shortcut is taken away from every app: so not Ctrl+Space, which
/// completes code and switches Chinese input, not Ctrl+Alt with a letter, which types "ń" in Poland, and not Win+Alt+Space, which
/// opens the Command Palette of PowerToys.
const OTHERS: [&str; 2] = ["Win+Alt+N", "Ctrl+Shift+Space"];

fn code(key: u8) -> Option<Code> {
    let name = match key {
        b'A'..=b'Z' => format!("Key{}", char::from(key)),
        b'0'..=b'9' => format!("Digit{}", char::from(key)),
        0x70..=0x87 => format!("F{}", key - 0x6F),
        _ => match key {
            0x20 => "Space",
            0x09 => "Tab",
            0x0D => "Enter",
            0x08 => "Backspace",
            0x2D => "Insert",
            0x2E => "Delete",
            0x24 => "Home",
            0x23 => "End",
            0x21 => "PageUp",
            0x22 => "PageDown",
            0x25 => "ArrowLeft",
            0x26 => "ArrowUp",
            0x27 => "ArrowRight",
            0x28 => "ArrowDown",
            0xC0 => "Backquote",
            0xBD => "Minus",
            0xBB => "Equal",
            0xDB => "BracketLeft",
            0xDD => "BracketRight",
            0xDC => "Backslash",
            0xBA => "Semicolon",
            0xDE => "Quote",
            0xBC => "Comma",
            0xBE => "Period",
            0xBF => "Slash",
            _ => return None,
        }
        .to_owned(),
    };
    name.parse().ok()
}

fn shortcut(hotkey: &Hotkey) -> Option<Shortcut> {
    let mut held = Modifiers::empty();
    held.set(Modifiers::ALT, hotkey.alt);
    held.set(Modifiers::CONTROL, hotkey.ctrl);
    held.set(Modifiers::SHIFT, hotkey.shift);
    held.set(Modifiers::SUPER, hotkey.win);
    Some(Shortcut::new(Some(held), code(hotkey.key)?))
}

/// Takes the shortcut from the settings, instead of the one before.
pub fn apply(host: &Arc<Host>) {
    let settings = host.settings.current();
    let error = if settings.hotkey_enabled {
        register(host, &settings.hotkey).err()
    } else {
        release(host);
        None
    };
    if error.is_some() && !settings.first_run_done {
        // Rather than starting with a shortcut that does nothing.
        if let Some(free) = OTHERS.iter().find(|other| register(host, other).is_ok()) {
            log::info(format_args!(
                "{} is taken, using {free} instead",
                settings.hotkey
            ));
            // Which calls this again.
            host.settings.update(|s| s.hotkey = (*free).into());
            return;
        }
    }
    lock(&host.state).hotkey_error = error;
    host.tell("settings", crate::commands::settings::shown(host));
}

/// Nothing is registered, for example while a new shortcut is being recorded.
pub fn release(host: &Host) {
    if let Some(app) = host.app()
        && let Err(error) = app.global_shortcut().unregister_all()
    {
        log::warn(format_args!("Giving the shortcut back: {error}"));
    }
}

fn register(host: &Arc<Host>, text: &str) -> Result<(), String> {
    release(host);
    let language = host.language;
    let Some((app, shortcut)) = host
        .app()
        .zip(Hotkey::parse(text).as_ref().and_then(shortcut))
    else {
        return Err(language.text("That shortcut can't be used.").into());
    };
    let pressed = Arc::downgrade(host);
    let result = app
        .global_shortcut()
        .on_shortcut(shortcut, move |_, _, event| {
            if event.state == ShortcutState::Pressed
                && let Some(host) = pressed.upgrade()
            {
                on_pressed(&host);
            }
        });
    result.map_err(|error| {
        log::info(format_args!("{text}: {error}"));
        let english =
            "{0} is reserved by Windows or used by another app. Pick a different shortcut.";
        language.fill(english, &[Value::Text(text)])
    })
}

fn on_pressed(host: &Arc<Host>) {
    match host.settings.current().hotkey_action {
        HotkeyAction::QuickSearch => windows::toggle_quick(host),
        // Asks the window a question, which must not wait for this very thread.
        HotkeyAction::Dashboard => host.beside(windows::toggle_main),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn every_key_that_the_settings_know_can_be_registered() {
        let named = [
            "Space",
            "Tab",
            "Enter",
            "Backspace",
            "Insert",
            "Delete",
            "Home",
            "End",
            "PageUp",
            "PageDown",
            "Left",
            "Up",
            "Right",
            "Down",
            "`",
            "-",
            "=",
            "[",
            "]",
            "\\",
            ";",
            "'",
            ",",
            ".",
            "/",
        ];
        let letters = ('A'..='Z').chain('0'..='9').map(String::from);
        let functions = (1..=24).map(|number| format!("F{number}"));
        for name in named
            .map(String::from)
            .into_iter()
            .chain(letters)
            .chain(functions)
        {
            let hotkey = Hotkey::parse(&format!("Ctrl+Alt+{name}")).unwrap();
            assert!(shortcut(&hotkey).is_some(), "{name}");
        }
    }

    #[test]
    fn the_held_keys_come_along() {
        let shortcut = shortcut(&Hotkey::parse("Win+Shift+F5").unwrap()).unwrap();
        assert_eq!(shortcut.key, Code::F5);
        assert_eq!(shortcut.mods, Modifiers::SUPER | Modifiers::SHIFT);
        assert!(OTHERS.iter().all(|other| Hotkey::parse(other).is_some()));
    }
}
