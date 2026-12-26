//! Draws an icon anew on a square, so that those from different places look equally large: empty margins go, the shape is in the middle,
//! and full tiles get a little less room than round or irregular shapes, which look smaller at the same width.

use super::picture::{Area, Picture};

const TILE_SCALE: f64 = 0.90;
const SHAPE_SCALE: f64 = 0.97;
const TILE_COVERAGE: f64 = 0.93;
const SHAPE_COVERAGE: f64 = 0.78;

/// Soft shadows may not be cut off, but they are no part of the shape that is measured.
pub const VISIBLE: u8 = 4;
const SOLID: u8 = 48;

/// Whole and even numbers keep straight edges sharp and the middle exact.
fn even(size: f64) -> usize {
    (size / 2.0).round_ties_even().max(1.0) as usize * 2
}

pub fn compose(source: &Picture, canvas: usize) -> Option<Picture> {
    let all = source.area(VISIBLE)?;
    if let Some(plate) = Plate::of(source) {
        return Some(plate.draw(source, all, canvas));
    }
    let core = source.area(SOLID).unwrap_or(all);
    let room = canvas as f64;
    let scale = (room * scale_of(source, core) / core.side() as f64).min(room / all.side() as f64);
    let width = even(all.width as f64 * scale).min(canvas);
    let height = even(all.height as f64 * scale).min(canvas);

    // The middle of the shape rather than that of the shape with its shadow, as far as the canvas allows.
    let place = |size: usize, all: (usize, usize), core: (usize, usize)| {
        let middle = (core.0 - all.0) as f64 + core.1 as f64 / 2.0;
        let start = room / 2.0 - middle / all.1 as f64 * size as f64;
        (start.round_ties_even().max(0.0) as usize).min(canvas - size)
    };
    let to = Area {
        x: place(width, (all.x, all.width), (core.x, core.width)),
        y: place(height, (all.y, all.height), (core.y, core.height)),
        width,
        height,
    };
    Some(draw(source, all, canvas, to))
}

/// How much of the canvas the longer side gets, from how much of its square the shape fills.
fn scale_of(source: &Picture, area: Area) -> f64 {
    let rows = source
        .pixels
        .chunks(source.width)
        .skip(area.y)
        .take(area.height);
    let pixels = rows.flat_map(|row| &row[area.x..area.x + area.width]);
    let alpha: u64 = pixels.map(|pixel| u64::from(pixel[3])).sum();
    let side = area.side() as f64;
    let coverage = alpha as f64 / 255.0 / (side * side);
    let towards_tile = (coverage - SHAPE_COVERAGE) / (TILE_COVERAGE - SHAPE_COVERAGE);
    SHAPE_SCALE + (TILE_SCALE - SHAPE_SCALE) * towards_tile.clamp(0.0, 1.0)
}

/// A neutral tile behind icons that are only white or only black. They were drawn for one theme of Windows, and nobody sees them on the
/// other, while NaRa can go from one to the other at any time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plate {
    Dark,
    Light,
}

impl Plate {
    const SIDE: f64 = 0.90;
    const CORNER: f64 = 0.22;
    const GLYPH: f64 = 0.60;
    const NEARLY_ALL: f64 = 0.985;

    /// `None` for nearly all, which have colours or contrast of their own.
    pub fn of(picture: &Picture) -> Option<Self> {
        let (mut total, mut white, mut black) = (0, 0, 0);
        for &[b, g, r, a] in &picture.pixels {
            let weight = u64::from(a);
            total += weight;
            if r.min(g).min(b) >= 215 {
                white += weight;
            } else if r.max(g).max(b) <= 48 {
                black += weight;
            }
        }
        let is_nearly_all = |part: u64| part as f64 >= total as f64 * Self::NEARLY_ALL;
        match total {
            0 => None,
            _ if is_nearly_all(white) => Some(Self::Dark),
            _ if is_nearly_all(black) => Some(Self::Light),
            _ => None,
        }
    }

    fn colour(self) -> [u8; 3] {
        match self {
            Self::Dark => [0x42, 0x37, 0x33],
            Self::Light => [0xF5, 0xF2, 0xF1],
        }
    }

    fn draw(self, glyph: &Picture, area: Area, canvas: usize) -> Picture {
        let room = canvas as f64;
        // One that fills its square already would leave a bare white tile. Smaller, on the plate, it can be read.
        let fit = |size: usize| even(room * Self::GLYPH * size as f64 / area.side() as f64);
        let (width, height) = (fit(area.width), fit(area.height));
        let to = Area {
            x: (canvas - width) / 2,
            y: (canvas - height) / 2,
            width,
            height,
        };
        let mut drawn = draw(glyph, area, canvas, to);

        let half = (room * Self::SIDE / 2.0).round_ties_even();
        let radius = half * 2.0 * Self::CORNER;
        // How far it is into the corner; the last pixel of the plate fades out.
        let into = |at: usize| ((at as f64 + 0.5 - room / 2.0).abs() - (half - radius)).max(0.0);
        for (index, pixel) in drawn.pixels.iter_mut().enumerate() {
            let (x, y) = (into(index % canvas), into(index / canvas));
            let plate = (radius - (x * x + y * y).sqrt() + 0.5).clamp(0.0, 1.0);
            let over = f64::from(pixel[3]) / 255.0;
            let below = plate * (1.0 - over);
            let alpha = over + below;
            if alpha <= 0.0 {
                continue;
            }
            for (colour, plate) in pixel.iter_mut().zip(self.colour()) {
                let mixed = (f64::from(*colour) * over + f64::from(plate) * below) / alpha;
                *colour = mixed.round_ties_even() as u8;
            }
            pixel[3] = (alpha * 255.0).round_ties_even() as u8;
        }
        drawn
    }
}

// ---- Scaling ------------------------------------------------------------------------------------

/// Which places of the source count for one of the result, and how much.
struct Weights {
    start: i64,
    values: Vec<f32>,
}

impl Weights {
    /// The place in the source, and its weight, for those that are inside.
    fn inside(&self, limit: usize) -> impl Iterator<Item = (usize, f32)> {
        let places = (self.start..).zip(&self.values);
        let places = places.filter_map(|(at, weight)| Some((usize::try_from(at).ok()?, *weight)));
        places.take_while(move |(at, _)| *at < limit)
    }
}

/// Draws a part of the source into a part of an otherwise empty square. Bicubic, on colours multiplied by their alpha, so that empty
/// pixels never bleed into the edges.
pub fn draw(source: &Picture, from: Area, canvas: usize, to: Area) -> Picture {
    let columns = weights(from.x, from.width, to.width, source.width);
    let rows = weights(from.y, from.height, to.height, source.height);

    // First every row of the source by itself, into the new width.
    let mut middle = vec![[0f32; 4]; source.height * to.width];
    for (row, middle) in source
        .pixels
        .chunks(source.width)
        .zip(middle.chunks_mut(to.width))
    {
        for (sum, weights) in middle.iter_mut().zip(&columns) {
            for (at, weight) in weights.inside(source.width) {
                let [b, g, r, a] = row[at];
                let weighted = weight * f32::from(a) / 255.0;
                sum[0] += f32::from(b) * weighted;
                sum[1] += f32::from(g) * weighted;
                sum[2] += f32::from(r) * weighted;
                sum[3] += weighted;
            }
        }
    }

    let mut result = Picture::empty(canvas, canvas);
    for (y, weights) in rows.iter().enumerate() {
        let start = (to.y + y) * canvas + to.x;
        for (x, pixel) in result.pixels[start..start + to.width]
            .iter_mut()
            .enumerate()
        {
            let mut sum = [0f32; 4];
            for (at, weight) in weights.inside(source.height) {
                let part = middle[at * to.width + x];
                sum.iter_mut()
                    .zip(part)
                    .for_each(|(sum, part)| *sum += part * weight);
            }
            let [b, g, r, a] = sum;
            // Some of the weights are below zero, so that a hard edge can lead out of the range.
            if a > 0.5 / 255.0 {
                let a = a.min(1.0);
                let channel = |value: f32| (value + 0.5).clamp(0.0, 255.0) as u8;
                *pixel = [
                    channel(b / a),
                    channel(g / a),
                    channel(r / a),
                    channel(a * 255.0),
                ];
            }
        }
    }
    result
}

fn weights(from: usize, from_size: usize, to_size: usize, limit: usize) -> Vec<Weights> {
    let step = from_size as f64 / to_size as f64;
    // Going smaller makes the filter wider, so that every pixel counts.
    let stretch = step.max(1.0);
    let radius = 2.0 * stretch;
    let one = |index: usize| {
        let centre = from as f64 + (index as f64 + 0.5) * step - 0.5;
        let mut start = (centre - radius).ceil() as i64;
        let mut end = (centre + radius).floor() as i64;
        // An opaque picture that fills its file has nothing around it, and would fade out at its edges.
        if from == 0 && from_size == limit {
            (start, end) = (start.max(0), end.min(limit as i64 - 1));
        }
        let values = (start..=end).map(|at| catmull_rom((at as f64 - centre) / stretch) as f32);
        let mut values: Vec<_> = values.collect();
        let sum: f64 = values.iter().map(|&value| f64::from(value)).sum();
        values.iter_mut().for_each(|value| *value /= sum as f32);
        Weights { start, values }
    };
    (0..to_size).map(one).collect()
}

fn catmull_rom(x: f64) -> f64 {
    let x = x.abs();
    if x < 1.0 {
        1.5 * x * x * x - 2.5 * x * x + 1.0
    } else if x < 2.0 {
        -0.5 * x * x * x + 2.5 * x * x - 4.0 * x + 2.0
    } else {
        0.0
    }
}
