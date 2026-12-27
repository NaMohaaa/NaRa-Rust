//! The living flame follows how hard the PC works. That is only measured while somebody can see it.

use crate::host::Host;
use crate::windows::is_main_visible;
use nara_core::lock;
use nara_windows::integration::LoadMeter;
use std::sync::Arc;
use std::time::Duration;

const LOOK_EVERY: Duration = Duration::from_secs(2);

/// Begins or ends measuring, after the window has come or gone or the settings have changed.
pub fn follow(host: &Arc<Host>) {
    let settings = host.settings.current();
    let is_wanted = is_main_visible(host) && settings.flame_follows_pc && settings.animations;
    {
        let mut meter = lock(&host.meter);
        if is_wanted == meter.is_some() {
            return;
        }
        *meter = is_wanted.then(LoadMeter::start);
    }
    if is_wanted {
        host.later("load", LOOK_EVERY, tell);
    } else {
        host.schedule.cancel("load");
        host.tell("load", None::<f64>);
    }
}

fn tell(host: &Arc<Host>) {
    let usage = match &*lock(&host.meter) {
        Some(meter) => meter.current(),
        None => return,
    };
    host.tell("load", usage.map(|usage| usage.highest()));
    host.later("load", LOOK_EVERY, tell);
}
