use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;
use std::fmt;

const VERSION: u8 = 1;
const COLORS: usize = 256;
const HIGHEST_SIDE: usize = 256;
const MOST_FRAMES: usize = 120;
const MOST_STRENGTHS: usize = 8;

/// How hot every point is, for a loop of frames in several strengths. Heat instead of pictures, because it stays sharp when it is
/// enlarged before it gets its colours, and because two strengths can be mixed.
pub struct Film {
    pub strengths: usize,
    pub frames: usize,
    pub side: usize,
    /// Red, green and blue for each heat, from black to nearly white.
    ramp: Vec<u8>,
    heat: Vec<u8>,
}

/// It is not such a film, or an incomplete one.
#[derive(Debug, PartialEq, Eq)]
pub struct NoFilm(&'static str);

impl fmt::Display for NoFilm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for NoFilm {}

impl Film {
    pub fn read(file: &[u8]) -> Result<Self, NoFilm> {
        let [VERSION, strengths, frames, side, packed @ ..] = file else {
            return Err(NoFilm("not a film of fire"));
        };
        let (strengths, frames) = (usize::from(*strengths), usize::from(*frames));
        let side = usize::from(*side);
        let is_possible = (1..=MOST_STRENGTHS).contains(&strengths)
            && (1..=MOST_FRAMES).contains(&frames)
            && (4..=HIGHEST_SIDE).contains(&side);
        if !is_possible {
            return Err(NoFilm("a film of impossible size"));
        }
        let points = side * side;
        let whole = COLORS * 3 + strengths * frames * points;
        let mut ramp = decompress_to_vec_zlib_with_limit(packed, whole)
            .map_err(|_| NoFilm("the film cannot be unpacked"))?;
        if ramp.len() < whole {
            return Err(NoFilm("the film ends too early"));
        }
        let mut heat = ramp.split_off(COLORS * 3);
        // Stored as differences to the mean of the neighbours left and above.
        for frame in heat.chunks_exact_mut(points) {
            for at in 0..points {
                let left = if at % side > 0 {
                    u16::from(frame[at - 1])
                } else {
                    0
                };
                let above = if at >= side {
                    u16::from(frame[at - side])
                } else {
                    0
                };
                frame[at] = frame[at].wrapping_add(((left + above) / 2) as u8);
            }
        }
        Ok(Self {
            strengths,
            frames,
            side,
            ramp,
            heat,
        })
    }

    /// Rows from top to bottom.
    pub(super) fn frame(&self, strength: usize, frame: usize) -> &[u8] {
        let points = self.side * self.side;
        let from = (strength * self.frames + frame) * points;
        &self.heat[from..from + points]
    }

    pub(super) fn color(&self, heat: usize) -> [u32; 3] {
        let at = heat * 3;
        [self.ramp[at], self.ramp[at + 1], self.ramp[at + 2]].map(u32::from)
    }

    /// For flames so small that they would skip points of the large one, which flickers.
    pub(super) fn halved(&self) -> Self {
        let side = self.side / 2;
        let mut heat = Vec::with_capacity(self.strengths * self.frames * side * side);
        for from in self.heat.chunks_exact(self.side * self.side) {
            for y in 0..side {
                for x in 0..side {
                    let at = 2 * (y * self.side + x);
                    let four = [at, at + 1, at + self.side, at + self.side + 1];
                    let sum: u16 = four.iter().map(|&at| u16::from(from[at])).sum();
                    heat.push(((sum + 2) / 4) as u8);
                }
            }
        }
        Self {
            side,
            heat,
            ramp: self.ramp.clone(),
            ..*self
        }
    }
}
