//! Keeps the fire on the desktop as the settings want it. While it is switched off there is nothing.

use crate::host::Host;
use crate::windows;
use nara_core::fire::Film;
use nara_core::model::DesktopMode;
use nara_core::{lock, log};
use nara_windows::integration::{DesktopFlame, FlameEntry, FlameEvent, FlameSetup};
use std::sync::{Arc, Weak};

/// The same one that burns in the window.
const FILM: &[u8] = include_bytes!("../ui/nara.fire");

pub fn apply(host: &Arc<Host>) {
    if host.is_quitting() {
        return;
    }
    let settings = host.settings.current();
    // NaRa as the desktop fills the same place, and only one window can be the lowest.
    let is_wanted = settings.flame_on_desktop && settings.desktop_mode != DesktopMode::Replace;
    let mut fire = lock(&host.fire);
    match &*fire {
        Some(fire) if is_wanted => fire.set(settings.animations, settings.flame_follows_pc),
        None if is_wanted => *fire = light(host),
        _ => *fire = None,
    }
}

fn light(host: &Arc<Host>) -> Option<DesktopFlame> {
    let film = match Film::read(FILM) {
        Ok(film) => Arc::new(film),
        Err(error) => {
            log::error(format_args!("The fire on the desktop: {error}"));
            return None;
        }
    };
    let language = host.language;
    let entry = |id, english: &str| FlameEntry {
        id,
        text: language.text(english).into(),
    };
    let settings = host.settings.current();
    let heard = Arc::downgrade(host);
    Some(DesktopFlame::light(FlameSetup {
        film,
        spot: settings.flame_spot,
        animate: settings.animations,
        follow_pc: settings.flame_follows_pc,
        menu: vec![
            entry("open", "Open NaRa"),
            entry("search", "Quick search"),
            entry("", ""),
            entry("hide", "Hide this fire"),
        ],
        language,
        on_event: Box::new(move |event| on_event(&heard, event)),
    }))
}

/// On the thread of the fire, which goes on burning meanwhile.
fn on_event(host: &Weak<Host>, event: FlameEvent) {
    let Some(host) = host.upgrade() else { return };
    host.beside(move |host| match event {
        FlameEvent::Clicked | FlameEvent::Chosen("open") => windows::show_main(host),
        FlameEvent::Chosen("search") => windows::show_quick(host),
        FlameEvent::Chosen(_) => {
            host.settings
                .update(|settings| settings.flame_on_desktop = false);
        }
        FlameEvent::Moved(spot) => {
            host.settings
                .update(|settings| settings.flame_spot = Some(spot));
        }
    });
}
