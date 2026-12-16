//! A picture of a window, as plain RGB bytes.

use std::fs::File;
use std::io::{self, BufReader, BufWriter};
use std::path::Path;

/// How far a channel may stray in a picture that shows nothing.
const BLANK_SPREAD: u8 = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    width: u32,
    height: u32,
    /// Three bytes a pixel, row by row from the top left.
    rgb: Vec<u8>,
}

impl Picture {
    /// `None` when a side is 0 or `rgb` is not three bytes for every pixel.
    pub fn new(width: u32, height: u32, rgb: Vec<u8>) -> Option<Picture> {
        let bytes = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(3)?;
        (bytes > 0 && rgb.len() == bytes).then_some(Picture { width, height, rgb })
    }

    /// From the four bytes a pixel that Windows hands out: blue, green, red and one unused.
    pub fn from_bgrx(width: u32, height: u32, bgrx: &[u8]) -> Option<Picture> {
        let (pixels, rest) = bgrx.as_chunks::<4>();
        if !rest.is_empty() {
            return None;
        }
        let rgb = pixels.iter().flat_map(|&[b, g, r, _]| [r, g, b]).collect();
        Picture::new(width, height, rgb)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// The pixel at (`x`, `y`). Panics outside the picture.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        assert!(x < self.width && y < self.height);
        let i = (y as usize * self.width as usize + x as usize) * 3;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }

    /// The part `width` by `height` from (`x`, `y`); `None` when it is empty or not all inside.
    pub fn crop(&self, x: u32, y: u32, width: u32, height: u32) -> Option<Picture> {
        if x.checked_add(width)? > self.width || y.checked_add(height)? > self.height {
            return None;
        }
        let rgb = (y..y + height)
            .flat_map(|row| {
                let start = (row as usize * self.width as usize + x as usize) * 3;
                &self.rgb[start..start + width as usize * 3]
            })
            .copied()
            .collect();
        Picture::new(width, height, rgb)
    }

    /// True when the picture is one flat colour. A capture that does not work gives such a
    /// picture, usually black, instead of an error.
    pub fn is_blank(&self) -> bool {
        (0..3).all(|channel| {
            let values = self.rgb.iter().skip(channel).step_by(3);
            let (low, high) = values.fold((u8::MAX, u8::MIN), |(low, high), &v| {
                (low.min(v), high.max(v))
            });
            high - low <= BLANK_SPREAD
        })
    }

    pub fn load_png(path: &Path) -> io::Result<Picture> {
        let invalid = |message: String| io::Error::new(io::ErrorKind::InvalidData, message);
        let mut decoder = png::Decoder::new(BufReader::new(File::open(path)?));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(io::Error::from)?;
        let size = reader
            .output_buffer_size()
            .ok_or_else(|| invalid("the picture is too large".into()))?;
        let mut bytes = vec![0; size];
        let frame = reader.next_frame(&mut bytes).map_err(io::Error::from)?;
        bytes.truncate(frame.buffer_size());
        let rgb = match frame.color_type {
            png::ColorType::Rgb => bytes,
            png::ColorType::Rgba => {
                let (pixels, _) = bytes.as_chunks::<4>();
                pixels.iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect()
            }
            png::ColorType::Grayscale => bytes.iter().flat_map(|&g| [g; 3]).collect(),
            png::ColorType::GrayscaleAlpha => {
                let (pixels, _) = bytes.as_chunks::<2>();
                pixels.iter().flat_map(|&[g, _]| [g; 3]).collect()
            }
            other => return Err(invalid(format!("unexpected colour type {other:?}"))),
        };
        Picture::new(frame.width, frame.height, rgb)
            .ok_or_else(|| invalid("the picture has the wrong size".into()))
    }

    pub fn save_png(&self, path: &Path) -> io::Result<()> {
        let mut encoder =
            png::Encoder::new(BufWriter::new(File::create(path)?), self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(io::Error::from)?;
        writer
            .write_image_data(&self.rgb)
            .map_err(io::Error::from)?;
        writer.finish().map_err(io::Error::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(width: u32, height: u32, rgb: [u8; 3]) -> Picture {
        let bytes = rgb.repeat(width as usize * height as usize);
        Picture::new(width, height, bytes).unwrap()
    }

    #[test]
    fn a_picture_needs_three_bytes_for_every_pixel() {
        assert!(Picture::new(2, 2, vec![0; 12]).is_some());
        assert!(Picture::new(2, 2, vec![0; 11]).is_none());
        assert!(Picture::new(0, 2, vec![]).is_none());
        assert!(Picture::new(u32::MAX, u32::MAX, vec![]).is_none());
    }

    #[test]
    fn windows_pixels_become_rgb() {
        let p = Picture::from_bgrx(2, 1, &[1, 2, 3, 0, 4, 5, 6, 255]).unwrap();
        assert_eq!((p.pixel(0, 0), p.pixel(1, 0)), ([3, 2, 1], [6, 5, 4]));
        assert!(Picture::from_bgrx(2, 1, &[0; 7]).is_none());
        assert!(Picture::from_bgrx(2, 1, &[0; 12]).is_none());
    }

    #[test]
    fn a_crop_stays_inside() {
        let p = Picture::new(3, 2, (0..18).collect()).unwrap();
        let part = p.crop(1, 1, 2, 1).unwrap();
        assert_eq!((part.width(), part.height()), (2, 1));
        assert_eq!(part.pixel(0, 0), p.pixel(1, 1));
        assert!(p.crop(2, 0, 2, 1).is_none());
        assert!(p.crop(0, 0, 0, 1).is_none());
        assert!(p.crop(u32::MAX, 0, 2, 1).is_none());
    }

    #[test]
    fn one_flat_colour_is_blank() {
        assert!(flat(40, 40, [0; 3]).is_blank());
        assert!(flat(40, 40, [200, 10, 90]).is_blank());
        let mut noisy = flat(40, 40, [120; 3]);
        for (i, v) in noisy.rgb.iter_mut().enumerate() {
            *v = *v + (i % 7) as u8 - 3;
        }
        assert!(noisy.is_blank());
        noisy.rgb[0] = 160;
        assert!(!noisy.is_blank());
    }

    #[test]
    fn a_png_round_trip_is_equal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.png");
        let p = Picture::new(5, 3, (0..45).collect()).unwrap();
        p.save_png(&path).unwrap();
        assert_eq!(Picture::load_png(&path).unwrap(), p);
        std::fs::write(&path, b"not a picture").unwrap();
        assert!(Picture::load_png(&path).is_err());
    }

    #[test]
    fn a_png_with_alpha_loads() {
        let shot = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../src/board/__screenshots__/empty-19.png");
        let p = Picture::load_png(&shot).unwrap();
        assert_eq!((p.width(), p.height()), (560, 560));
        assert!(!p.is_blank());
    }
}
