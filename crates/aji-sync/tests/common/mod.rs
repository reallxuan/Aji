//! Draws the boards the tests read. Nothing here comes from a Go client: real recordings stay
//! private (board sync design, "Tests").
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use aji_core::{BoardSize, Color, Point};
use aji_sync::Picture;

/// How the stones look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// One flat colour with a thin dark outline, and lines on whole pixels: Fox's flat stones.
    Flat,
    /// Shaded stones with a highlight and a shadow, and smooth lines.
    Shaded,
    /// Fox's raised stones, lit from the upper left: a white stone turns a warm grey on its far
    /// side, darker than the bright wood under it. Lines on whole pixels.
    Raised,
}

#[derive(Debug, Clone)]
pub struct Scene {
    pub size: u8,
    /// Pixels between two lines.
    pub step: f32,
    /// Pixels from the picture's edge to the first line.
    pub margin: f32,
    pub stones: Vec<(Color, Point)>,
    /// Numbers drawn on stones.
    pub numbers: Vec<(Point, u32)>,
    /// The colour of a point's number or dot, when not the usual contrast.
    pub inks: Vec<(Point, [u8; 3])>,
    /// Stones with a dot.
    pub dots: Vec<Point>,
    /// Stones drawn transparent, at `faint`.
    pub ghosts: Vec<Point>,
    pub faint: f32,
    pub look: Look,
    /// The most a channel strays at random.
    pub noise: u8,
}

impl Scene {
    pub fn new(size: u8, step: f32) -> Scene {
        Scene {
            size,
            step,
            margin: step * 0.9,
            stones: Vec::new(),
            numbers: Vec::new(),
            inks: Vec::new(),
            dots: Vec::new(),
            ghosts: Vec::new(),
            faint: 0.5,
            look: Look::Flat,
            noise: 0,
        }
    }

    pub fn board_size(&self) -> BoardSize {
        BoardSize::new(self.size).unwrap()
    }

    /// Where a line is drawn. A client that draws with whole pixels rounds it.
    pub fn line(&self, i: u8) -> f32 {
        let at = self.margin + self.step * f32::from(i);
        match self.look {
            Look::Flat | Look::Raised => at.round(),
            Look::Shaded => at,
        }
    }

    /// The stones, row by row, as a reading gives them.
    pub fn expected(&self) -> Vec<Option<Color>> {
        let n = usize::from(self.size);
        let mut cells = vec![None; n * n];
        for &(color, p) in &self.stones {
            cells[usize::from(p.y) * n + usize::from(p.x)] = Some(color);
        }
        cells
    }
}

/// A small random source (SplitMix64), so every run draws the same boards.
pub struct Random(pub u64);

impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[f32; 3]>,
}

impl Canvas {
    fn blend(&mut self, x: i64, y: i64, ink: [f32; 3], cover: f32) {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return;
        }
        let i = y as usize * self.width as usize + x as usize;
        for (value, ink) in self.pixels[i].iter_mut().zip(ink) {
            *value += (ink - *value) * cover.clamp(0.0, 1.0);
        }
    }

    pub fn fill(&mut self, x: f32, y: f32, width: f32, height: f32, ink: [f32; 3]) {
        for py in y.floor() as i64..=(y + height).ceil() as i64 {
            let cy = ((py as f32 + 1.0).min(y + height) - (py as f32).max(y)).clamp(0.0, 1.0);
            for px in x.floor() as i64..=(x + width).ceil() as i64 {
                let cx = ((px as f32 + 1.0).min(x + width) - (px as f32).max(x)).clamp(0.0, 1.0);
                self.blend(px, py, ink, cx * cy);
            }
        }
    }

    fn disc(&mut self, cx: f32, cy: f32, r: f32, opacity: f32, ink: impl Fn(f32, f32) -> [f32; 3]) {
        for y in (cy - r - 1.0).floor() as i64..=(cy + r + 1.0).ceil() as i64 {
            for x in (cx - r - 1.0).floor() as i64..=(cx + r + 1.0).ceil() as i64 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let cover = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
                self.blend(x, y, ink(dx / r, dy / r), cover * opacity);
            }
        }
    }

    pub fn picture(&self) -> Picture {
        let rgb = self
            .pixels
            .iter()
            .flat_map(|p| p.map(|v| v.round().clamp(0.0, 255.0) as u8))
            .collect();
        Picture::new(self.width, self.height, rgb).unwrap()
    }
}

/// Digits, three wide and five high, a bit a pixel from the top left.
const DIGITS: [u16; 10] = [
    0b111_101_101_101_111,
    0b010_110_010_010_111,
    0b111_001_111_100_111,
    0b111_001_111_001_111,
    0b101_101_111_001_001,
    0b111_100_111_001_111,
    0b111_100_111_101_111,
    0b111_001_010_010_010,
    0b111_101_111_101_111,
    0b111_101_111_001_111,
];

fn number(canvas: &mut Canvas, cx: f32, cy: f32, step: f32, n: u32, ink: [f32; 3]) {
    let text = n.to_string();
    // As high as Fox's numbers: about half a step, whatever their length.
    let cell = step * 0.1;
    let columns = text.len() as f32 * 4.0 - 1.0;
    let squeeze = (0.62 * step / (columns * cell)).min(1.0);
    let (w, left) = (cell * squeeze, cx - columns * cell * squeeze / 2.0);
    for (place, digit) in text.bytes().enumerate() {
        let bits = DIGITS[usize::from(digit - b'0')];
        for row in 0..5u16 {
            for column in 0..3u16 {
                if bits >> (14 - row * 3 - column) & 1 == 1 {
                    let x = left + (place as f32 * 4.0 + f32::from(column)) * w;
                    let y = cy + (f32::from(row) - 2.5) * cell;
                    canvas.fill(x, y, w, cell, ink);
                }
            }
        }
    }
}

pub fn canvas(scene: &Scene) -> Canvas {
    let side = (scene.margin * 2.0 + scene.step * f32::from(scene.size - 1)).ceil() as u32;
    let pixels = (0..side * side)
        .map(|i| {
            let (x, y) = ((i % side) as f32, (i / side) as f32);
            let grain = ((x * 0.09 + (y * 0.013).sin() * 4.0).sin() + (x * 0.31).sin() * 0.5) * 4.0;
            let wood = match scene.look {
                Look::Raised => [245.0, 208.0, 125.0],
                Look::Flat | Look::Shaded => [222.0, 184.0, 122.0],
            };
            wood.map(|v| v + grain)
        })
        .collect();
    let mut c = Canvas {
        width: side,
        height: side,
        pixels,
    };
    let line = match scene.look {
        Look::Flat | Look::Raised => 1.0,
        Look::Shaded => (scene.step / 26.0).max(1.0),
    };
    let (first, last) = (scene.line(0), scene.line(scene.size - 1));
    for i in 0..scene.size {
        let at = scene.line(i);
        c.fill(at, first, line, last - first + line, [30.0, 24.0, 16.0]);
        c.fill(first, at, last - first + line, line, [30.0, 24.0, 16.0]);
    }
    // The stones sit on the middle of the lines.
    let centre = |i: u8| scene.line(i) + line / 2.0;
    let r = scene.step * 0.49;
    if scene.look == Look::Shaded {
        for &(_, p) in &scene.stones {
            let (x, y) = (centre(p.x) + r * 0.08, centre(p.y) + r * 0.12);
            c.disc(x, y, r, 0.35, |_, _| [40.0, 30.0, 20.0]);
        }
    }
    for &(color, p) in &scene.stones {
        let (x, y) = (centre(p.x), centre(p.y));
        let opacity = if scene.ghosts.contains(&p) {
            scene.faint
        } else {
            1.0
        };
        let flat = match color {
            Color::Black => [4.0; 3],
            Color::White => [253.0; 3],
        };
        match scene.look {
            Look::Flat => c.disc(x, y, r, opacity, |dx, dy| {
                if (dx * dx + dy * dy).sqrt() * r > r - 1.0 {
                    [12.0; 3]
                } else {
                    flat
                }
            }),
            Look::Shaded => c.disc(x, y, r, opacity, |dx, dy| {
                let light = (-dx * 0.5 - dy * 0.6).clamp(-1.0, 1.0);
                let spot = (1.0 - ((dx + 0.35).powi(2) + (dy + 0.4).powi(2)) * 7.0).max(0.0);
                match color {
                    Color::Black => [34.0 + light * 16.0 + spot * 80.0; 3],
                    Color::White => [226.0 + light * 24.0 + spot * 10.0; 3],
                }
            }),
            Look::Raised => c.disc(x, y, r, opacity, |dx, dy| {
                match color {
                    // A wide highlight near the upper left edge, up to about 150 there.
                    Color::Black => {
                        let spot =
                            (1.0 - ((dx + 0.45).powi(2) + (dy + 0.45).powi(2)) * 4.5).max(0.0);
                        [12.0 + spot * 140.0; 3]
                    }
                    // As measured on Fox: (231, 224, 209) in the middle, (168, 148, 119) at the
                    // lower right of the ring that decides the colour.
                    Color::White => {
                        let shade = (0.25 + (dx * 0.6 + dy * 0.45) * 1.2).clamp(0.0, 1.0);
                        [
                            255.0 - shade * 95.0,
                            255.0 - shade * 115.0,
                            255.0 - shade * 145.0,
                        ]
                    }
                }
            }),
        }
    }
    let ink = |p: Point| {
        let usual = match scene.stones.iter().find(|s| s.1 == p) {
            Some((Color::Black, _)) => [250; 3],
            _ => [5; 3],
        };
        let own = scene.inks.iter().find(|i| i.0 == p).map_or(usual, |i| i.1);
        own.map(f32::from)
    };
    for &p in &scene.dots {
        let paint = ink(p);
        c.disc(centre(p.x), centre(p.y), scene.step * 0.14, 1.0, |_, _| {
            paint
        });
    }
    for &(p, n) in &scene.numbers {
        number(&mut c, centre(p.x), centre(p.y), scene.step, n, ink(p));
    }
    if scene.noise > 0 {
        let mut random = Random(7);
        let spread = u64::from(scene.noise) * 2 + 1;
        for v in c.pixels.iter_mut().flatten() {
            *v += random.below(spread) as f32 - f32::from(scene.noise);
        }
    }
    c
}

pub fn draw(scene: &Scene) -> Picture {
    canvas(scene).picture()
}

/// Samsung Cup 2025, final, game 2 (public domain), after move 58, White at H18: the position in
/// Aji's own board screenshots.
pub const SAMSUNG_58: [&str; 19] = [
    "...................",
    ".XO..O.OX..........",
    "..XO.XOOOXXO.O.....",
    ".XXOOOXOX...OXXXX..",
    "X.XO.XXOX.X..OXO...",
    ".XO..XOX........X..",
    ".OO...O.X.O..O.....",
    "...................",
    "...................",
    "...................",
    "...................",
    "...................",
    "...................",
    "..X................",
    "................X..",
    "...X..........O....",
    ".....O.........O...",
    "...................",
    "...................",
];

/// Its last move, H18.
pub const SAMSUNG_58_LAST: Point = Point { x: 7, y: 1 };

pub fn stones(rows: &[&str]) -> Vec<(Color, Point)> {
    let mut stones = Vec::new();
    for (y, row) in rows.iter().enumerate() {
        for (x, c) in row.bytes().enumerate() {
            let p = Point {
                x: x as u8,
                y: y as u8,
            };
            match c {
                b'X' => stones.push((Color::Black, p)),
                b'O' => stones.push((Color::White, p)),
                _ => {}
            }
        }
    }
    stones
}

pub fn samsung(step: f32, look: Look) -> Scene {
    Scene {
        stones: stones(&SAMSUNG_58),
        look,
        ..Scene::new(19, step)
    }
}

/// One of the pictures Aji's board tests draw.
pub fn screenshot(name: &str) -> Picture {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src/board/__screenshots__")
        .join(name);
    Picture::load_png(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The picture as Windows shows a window that does not handle display scaling: stretched, with
/// each pixel mixed from its neighbours.
pub fn stretched(picture: &Picture, factor: f32) -> Picture {
    let side = |length: u32| (length as f32 * factor).round() as u32;
    let (width, height) = (side(picture.width()), side(picture.height()));
    let from = |i: u32, length: u32| {
        let at = ((i as f32 + 0.5) / factor - 0.5).clamp(0.0, length as f32 - 1.0);
        let low = at.floor() as u32;
        (low, (low + 1).min(length - 1), at.fract())
    };
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        let (y0, y1, fy) = from(y, picture.height());
        for x in 0..width {
            let (x0, x1, fx) = from(x, picture.width());
            for channel in 0..3 {
                let at = |x, y| f32::from(picture.pixel(x, y)[channel]);
                let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
                let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
                rgb.push((top * (1.0 - fy) + bottom * fy).round() as u8);
            }
        }
    }
    Picture::new(width, height, rgb).unwrap()
}
