use super::{Film, NORMAL};
use std::sync::Arc;

const ONE: i32 = 256;
const GROUND: f64 = 0.12;
const CALM_HEIGHT: f64 = 0.66;
const CALM_WIDTH: f64 = 0.86;

/// Where in the film a row or column of the picture is.
#[derive(Clone, Copy)]
struct Spot {
    /// The point left of it, or above.
    from: usize,
    /// How far towards the next one, of 256.
    part: i32,
}

/// Paints the fire in one size, as pixels with premultiplied alpha (0xAARRGGBB). What is behind shines through.
pub struct Painter {
    film: Arc<Film>,
    side: usize,
    colors: Vec<u32>,
    columns: Vec<Option<Spot>>,
    rows: Vec<Option<Spot>>,
    line: Vec<i32>,
    calm: f64,
    last: Option<(usize, f64)>,
}

impl Painter {
    pub fn new(film: &Arc<Film>, side: usize) -> Self {
        let side = side.max(1);
        let color = |heat: usize| {
            let [red, green, blue] = film.color(heat);
            // Fire has no black. As opaque as it is bright, it looks on black exactly as it does in the icon.
            let alpha = red.max(green).max(blue);
            alpha << 24 | red << 16 | green << 8 | blue
        };
        let colors = (0..256).map(color).collect();
        let is_small = film.side >= side * 2;
        let film = if is_small {
            Arc::new(film.halved())
        } else {
            Arc::clone(film)
        };
        Self {
            side,
            colors,
            columns: vec![None; side],
            rows: vec![None; side],
            line: vec![0; film.side],
            calm: -1.0,
            last: None,
            film,
        }
    }

    pub fn side(&self) -> usize {
        self.side
    }

    /// False if this would be the picture that was painted last. A calm fire is so slow that this is often the case. `moment` is
    /// once through the loop from 0 to 1, and on from there. `pixels` are `side` times `side`.
    pub fn paint(&mut self, pixels: &mut [u32], moment: f64, strength: f64) -> bool {
        let strength = strength.clamp(0.0, 1.0);
        let frames = self.film.frames;
        let frame = ((moment - moment.floor()) * frames as f64) as usize % frames;
        let is_same =
            |(before, last): (usize, f64)| frame == before && (strength - last).abs() < 0.01;
        if self.last.is_some_and(is_same) {
            return false;
        }
        self.last = Some((frame, strength));

        // Below normal the same flames are squeezed together. Above, they are mixed with those of a wild fire.
        self.squeeze((1.0 - strength / NORMAL).max(0.0));
        let mix = ((strength - NORMAL).max(0.0) / (1.0 - NORMAL) * f64::from(ONE)).round() as i32;
        let normal = self.film.frame(0, frame);
        let wild = self.film.frame(self.film.strengths - 1, frame);
        let width = self.film.side;
        for (row, to) in self.rows.iter().zip(pixels.chunks_exact_mut(self.side)) {
            let Some(row) = row else {
                to.fill(self.colors[0]);
                continue;
            };
            let above = row.from * width;
            for (x, heat) in self.line.iter_mut().enumerate() {
                let at =
                    |at: usize| i32::from(normal[at]) * (ONE - mix) + i32::from(wild[at]) * mix;
                let (upper, lower) = (at(above + x), at(above + width + x));
                *heat = (upper * (ONE - row.part) + lower * row.part) >> 8;
            }
            for (column, pixel) in self.columns.iter().zip(to) {
                let heat = column.map_or(0, |c| {
                    (self.line[c.from] * (ONE - c.part) + self.line[c.from + 1] * c.part) >> 16
                });
                *pixel = self.colors[heat as usize];
            }
        }
        true
    }

    /// Notes for each row and column of the picture where in the film it is.
    fn squeeze(&mut self, calm: f64) {
        if calm == self.calm {
            return;
        }
        self.calm = calm;
        let height = 1.0 - calm * (1.0 - CALM_HEIGHT);
        let width = 1.0 - calm * (1.0 - CALM_WIDTH);
        let side = self.film.side;
        let find = |at: f64| {
            (0.0..=1.0).contains(&at).then(|| {
                let at = (at * side as f64 - 0.5).clamp(0.0, (side - 1) as f64);
                let from = (at as usize).min(side - 2);
                let part = ((at - from as f64) * f64::from(ONE)).round() as i32;
                Spot { from, part }
            })
        };
        for i in 0..self.side {
            let at = (i as f64 + 0.5) / self.side as f64;
            self.columns[i] = find(0.5 + (at - 0.5) / width);
            self.rows[i] = find(1.0 - GROUND + (at - 1.0 + GROUND) / height);
        }
    }
}
