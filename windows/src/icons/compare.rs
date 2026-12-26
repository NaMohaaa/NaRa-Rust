use super::composer::{VISIBLE, draw};
use super::frames;
use super::picture::{Area, Picture};
use crate::system::Buffer;
use nara_core::log;
use std::sync::OnceLock;
use windows::Win32::UI::Shell::{
    SHGSI_ICONLOCATION, SHGetStockIconInfo, SHSTOCKICONINFO, SIID_APPLICATION, SIID_DOCASSOC,
    SIID_DOCNOASSOC,
};

const SIDE: usize = 24;

/// A picture in small, to compare it with others as the eye does. What is empty does not count.
pub struct Signature(Vec<[u8; 4]>);

impl Signature {
    /// `None` for an empty picture.
    pub fn of(picture: &Picture) -> Option<Self> {
        let area = picture.area(VISIBLE)?;
        let fit = |size: usize| {
            let size = size as f64 / area.side() as f64 * SIDE as f64;
            size.round_ties_even().max(1.0) as usize
        };
        let (width, height) = (fit(area.width), fit(area.height));
        let to = Area {
            x: (SIDE - width) / 2,
            y: (SIDE - height) / 2,
            width,
            height,
        };
        let mut pixels = draw(picture, area, SIDE, to).pixels;
        for [colours @ .., alpha] in &mut pixels {
            for colour in colours {
                *colour = (u32::from(*colour) * u32::from(*alpha) / 255) as u8;
            }
        }
        Some(Self(pixels))
    }

    /// The mean of all channels, from 0 to 255.
    fn difference(&self, other: &Self) -> f64 {
        let (a, b) = (self.0.as_flattened(), other.0.as_flattened());
        let sum: u64 = a
            .iter()
            .zip(b)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        sum as f64 / a.len() as f64
    }

    /// The same picture, perhaps from another size.
    pub fn is_like(&self, other: &Self) -> bool {
        self.difference(other) < 14.0
    }

    /// What Windows shows for "some program" and "some document". An app that only has this has no icon.
    pub fn is_generic(&self) -> bool {
        static GENERIC: OnceLock<Vec<Signature>> = OnceLock::new();
        let generic = GENERIC.get_or_init(load_generic);
        generic.iter().any(|icon| self.difference(icon) < 4.0)
    }
}

fn load_generic() -> Vec<Signature> {
    let icons = [SIID_DOCNOASSOC, SIID_DOCASSOC, SIID_APPLICATION].into_iter();
    let icons = icons.filter_map(|id| {
        let mut info = SHSTOCKICONINFO {
            cbSize: size_of::<SHSTOCKICONINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: the size says how much room there is.
        let result = unsafe { SHGetStockIconInfo(id, SHGSI_ICONLOCATION, &mut info) };
        let path = Buffer::from(info.szPath.to_vec()).after(result)?;
        let icon = frames::from_program(&path, info.iIcon)
            .inspect_err(|e| log::warn(format_args!("Cannot read stock icon {}: {e}", id.0)));
        Signature::of(&icon.ok()??)
    });
    icons.collect()
}

/// Small icons come back from the shell in their true size in the middle, with a faint frame around the edge, as in Explorer's view of
/// extra large icons. This takes the frame away, so that only the icon itself is measured and made larger.
pub fn remove_frame(mut picture: Picture) -> Picture {
    const WIDTH: usize = 6;
    const FAINT: u8 = 128;
    let side = picture.width;
    if side != picture.height || side < 128 {
        return picture;
    }
    let (far, middle) = (side - 1, side / 2);
    let from_edge = |index: usize| {
        let (x, y) = (index % side, index / side);
        x.min(y).min(far - x).min(far - y)
    };
    // It is closed, so it can be seen in the middle of all four edges, and nowhere strong.
    let edges = [(0, middle), (far, middle), (middle, 0), (middle, far)];
    let is_closed = edges.iter().all(|&(x, y)| picture.alpha(x, y) != 0);
    let is_frame = is_closed
        && picture
            .pixels
            .iter()
            .enumerate()
            .all(|(index, pixel)| match from_edge(index) {
                ..WIDTH => pixel[3] < FAINT,
                WIDTH..12 => pixel[3] == 0,
                _ => true,
            });
    if is_frame {
        for (index, pixel) in picture.pixels.iter_mut().enumerate() {
            if from_edge(index) < WIDTH {
                *pixel = [0; 4];
            }
        }
    }
    picture
}
