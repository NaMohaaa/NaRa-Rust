use std::io;

/// A picture with 32 bits per pixel: the top row first, blue, green, red, alpha. The colours are not multiplied by the alpha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl Area {
    /// The longer one.
    pub fn side(self) -> usize {
        self.width.max(self.height)
    }
}

impl Picture {
    pub fn empty(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0; 4]; width * height],
        }
    }

    /// `None` when there are not enough bytes for that size.
    pub fn from_bytes(width: usize, height: usize, bytes: &[u8]) -> Option<Self> {
        let pixels = bytes.as_chunks().0;
        (pixels.len() == width * height).then(|| Self {
            width,
            height,
            pixels: pixels.to_vec(),
        })
    }

    pub fn alpha(&self, x: usize, y: usize) -> u8 {
        self.pixels[y * self.width + x][3]
    }

    /// The smallest area with every pixel that is at least this opaque. `None` when there is none.
    pub fn area(&self, alpha: u8) -> Option<Area> {
        let (mut left, mut top, mut right, mut bottom) = (usize::MAX, usize::MAX, 0, 0);
        for (y, row) in self.pixels.chunks(self.width.max(1)).enumerate() {
            let is_seen = |pixel: &[u8; 4]| pixel[3] >= alpha;
            let Some(first) = row.iter().position(is_seen) else {
                continue;
            };
            let last = row.iter().rposition(is_seen).unwrap_or(first);
            (left, right) = (left.min(first), right.max(last));
            (top, bottom) = (top.min(y), y);
        }
        (left <= right).then(|| Area {
            x: left,
            y: top,
            width: right - left + 1,
            height: bottom - top + 1,
        })
    }

    /// For colours that were multiplied by their alpha.
    pub fn unmultiply(&mut self) {
        for [colours @ .., alpha] in &mut self.pixels {
            let alpha = u32::from(*alpha);
            if !matches!(alpha, 0 | 255) {
                for colour in colours {
                    let plain = (u32::from(*colour) * 255 + alpha / 2) / alpha;
                    *colour = plain.min(255) as u8;
                }
            }
        }
    }

    pub fn to_png(&self) -> io::Result<Vec<u8>> {
        let mut file = Vec::new();
        let (width, height) = (self.width as u32, self.height as u32);
        let mut encoder = png::Encoder::new(&mut file, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_filter(png::Filter::Adaptive);
        let rgba: Vec<u8> = self
            .pixels
            .iter()
            .flat_map(|&[b, g, r, a]| [r, g, b, a])
            .collect();
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&rgba)?;
        writer.finish()?;
        Ok(file)
    }
}
