//! Where the main window goes. All in pixels of the whole desktop.

use nara_core::model::WindowPlacement;

pub const WIDTH: f64 = 1240.0;
pub const HEIGHT: f64 = 800.0;
pub const LEAST_WIDTH: f64 = 620.0;
pub const LEAST_HEIGHT: f64 = 460.0;
/// So much of the window must be on a monitor, or it is placed anew.
const VISIBLE_SHARE: f64 = 0.6;
const TITLE_BAR: i64 = 52;

/// The part of a monitor that the taskbar leaves free.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: Option<String>,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// 1 is 96 dots per inch.
    pub scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Screen {
    /// The part of `bounds` on this screen, in pixels.
    fn overlap(&self, bounds: &Bounds) -> i64 {
        let along = |a: i32, length: i32, b: i32, other: i32| {
            let end = (i64::from(a) + i64::from(length)).min(i64::from(b) + i64::from(other));
            (end - i64::from(a.max(b))).max(0)
        };
        along(self.x, self.width, bounds.x, bounds.width)
            * along(self.y, self.height, bounds.y, bounds.height)
    }

    /// Another program can make a window smaller than its user could, and that place is remembered like any other.
    fn at_least(&self, bounds: Bounds) -> Bounds {
        let least = |least: f64, most: i32| ((least * self.scale).round() as i32).min(most);
        let width = bounds.width.max(least(LEAST_WIDTH, self.width));
        let height = bounds.height.max(least(LEAST_HEIGHT, self.height));
        // Only what had to grow moves, and only as far as it must to stay on the screen.
        let along = |place: i32, was: i32, is: i32, start: i32, length: i32| {
            if is == was {
                place
            } else {
                place.min(start + length - is).max(start)
            }
        };
        Bounds {
            x: along(bounds.x, bounds.width, width, self.x, self.width),
            y: along(bounds.y, bounds.height, height, self.y, self.height),
            width,
            height,
        }
    }

    fn center(&self, width: f64, height: f64) -> Bounds {
        let fit = |wanted: f64, most: i32| (wanted.round() as i32).min(most);
        let (width, height) = (fit(width, self.width), fit(height, self.height));
        Bounds {
            x: self.x + (self.width - width) / 2,
            y: self.y + (self.height - height) / 2,
            width,
            height,
        }
    }
}

/// `current` is the screen with the mouse pointer.
pub fn place(
    saved: Option<&WindowPlacement>,
    screens: &[Screen],
    current: usize,
) -> Option<Bounds> {
    let bounds = place_as_saved(saved, screens, current)?;
    let on = screens.iter().max_by_key(|s| s.overlap(&bounds))?;
    Some(on.at_least(bounds))
}

fn place_as_saved(
    saved: Option<&WindowPlacement>,
    screens: &[Screen],
    current: usize,
) -> Option<Bounds> {
    let here = screens.get(current).or(screens.first())?;
    let Some(saved) = saved.filter(|s| s.width > 0 && s.height > 0) else {
        return Some(here.center(WIDTH * here.scale, HEIGHT * here.scale));
    };
    let bounds = Bounds {
        x: saved.x,
        y: saved.y,
        width: saved.width,
        height: saved.height,
    };
    let area = i64::from(bounds.width) * i64::from(bounds.height);
    let seen: i64 = screens.iter().map(|s| s.overlap(&bounds)).sum();
    let title = Bounds {
        height: TITLE_BAR as i32,
        ..bounds
    };
    let title_seen: i64 = screens.iter().map(|s| s.overlap(&title)).sum();
    let is_reachable =
        title_seen as f64 >= VISIBLE_SHARE * (i64::from(title.width) * TITLE_BAR) as f64;
    let home = screens
        .iter()
        .find(|s| s.name.is_some() && s.name == saved.monitor);
    let is_same_scale = home.is_none_or(|s| (s.scale * 96.0).round() as i32 == saved.dpi);
    if seen as f64 >= VISIBLE_SHARE * area as f64 && is_reachable && is_same_scale {
        return Some(bounds);
    }
    let screen = home.unwrap_or(here);
    let ratio = screen.scale * 96.0 / f64::from(saved.dpi.max(1));
    Some(screen.center(
        f64::from(saved.width) * ratio,
        f64::from(saved.height) * ratio,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(name: &str, x: i32, scale: f64) -> Screen {
        Screen {
            name: Some(name.into()),
            x,
            y: 0,
            width: 1920,
            height: 1040,
            scale,
        }
    }

    fn saved(x: i32, monitor: &str) -> WindowPlacement {
        WindowPlacement {
            x,
            y: 100,
            width: 1000,
            height: 700,
            maximized: false,
            monitor: Some(monitor.into()),
            dpi: 96,
        }
    }

    #[test]
    fn it_never_opens_smaller_than_it_can_be_used() {
        let tiny = |x, scale| {
            let place = WindowPlacement {
                width: 100,
                height: 100,
                dpi: (scale * 96.0) as i32,
                ..saved(x, "A")
            };
            super::place(Some(&place), &[screen("A", 0, scale)], 0)
        };
        let bounds = |x, y, width, height| {
            Some(Bounds {
                x,
                y,
                width,
                height,
            })
        };
        assert_eq!(tiny(20, 1.0), bounds(20, 100, 620, 460));
        assert_eq!(tiny(1800, 1.5), bounds(990, 100, 930, 690));
        assert_eq!(tiny(20, 4.0), bounds(0, 0, 1920, 1040));
    }

    #[test]
    fn the_first_time_it_is_in_the_middle_and_never_larger_than_the_screen() {
        let bounds = place(None, &[screen("A", 0, 1.0), screen("B", 1920, 1.0)], 1);
        assert_eq!(
            bounds,
            Some(Bounds {
                x: 2260,
                y: 120,
                width: 1240,
                height: 800
            })
        );
        let bounds = place(None, &[screen("A", 0, 2.0)], 0);
        assert_eq!(
            bounds,
            Some(Bounds {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040
            })
        );
        assert_eq!(place(None, &[], 0), None);
    }

    #[test]
    fn it_comes_back_where_it_was_as_long_as_it_can_be_reached() {
        let screens = [screen("A", 0, 1.0), screen("B", 1920, 1.0)];
        assert_eq!(
            place(Some(&saved(2000, "B")), &screens, 0).map(|b| b.x),
            Some(2000)
        );
        // Half on each is fine too.
        assert_eq!(
            place(Some(&saved(1420, "A")), &screens, 0).map(|b| b.x),
            Some(1420)
        );
        // Its screen is gone: on the one with the pointer.
        assert_eq!(
            place(Some(&saved(2000, "B")), &screens[..1], 0).map(|b| b.x),
            Some(460)
        );
    }

    #[test]
    fn it_keeps_its_size_for_the_eye_when_the_scaling_changes() {
        let bounds = place(Some(&saved(100, "A")), &[screen("A", 0, 1.25)], 0);
        assert_eq!(bounds.map(|b| (b.width, b.height)), Some((1250, 875)));
    }
}
