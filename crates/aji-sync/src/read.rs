//! Reads the stones on a board whose lines are known.
//!
//! A wrong stone is worse than no answer (board sync design, goal 4), so every point has to look
//! like a stone or like a bare crossing with its lines in sight. One point that looks like
//! neither rejects the whole picture.

use aji_core::{BoardSize, Color, Point};

use crate::grid::{self, Grid, luma};
use crate::picture::Picture;

/// The ring around a point that decides its colour, in steps. Numbers and marks stay inside it,
/// and a neighbour's stone outside it.
const RING: (f32, f32) = (0.33, 0.43);
/// Inside this, in steps, a stone may carry a number or a mark.
const INSIDE: f32 = 0.3;
/// The share of the ring that has to be the stone's colour. The corners of a wide number reach
/// into the ring, so it is not all of it.
const AGREE: f32 = 0.6;
/// The share of the ring that may look like bare board under a stone.
const BOARD: f32 = 0.1;
/// Where a line is looked for, in steps from a point: between a star point and the middle.
const NEAR: [f32; 4] = [0.28, 0.33, 0.38, 0.43];
/// The least a line stands out from the bare board beside it.
const LINE: f32 = 11.0;
/// The same, as a share of this board's clearest lines. A thin line that falls between two
/// pixels keeps half; the shading of a stone never comes near.
const CLEAR: f32 = 0.4;
/// The share of a stone's inside that has to differ for it to carry a mark, above what is usual
/// for the stones of its colour.
const MARK: f32 = 0.045;

/// What a picture of the board says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub size: BoardSize,
    /// Every point, row by row, as `aji_core::game::Board::stones` gives them.
    pub stones: Vec<Option<Color>>,
    /// Stones with a number or a mark on them.
    pub marked: Vec<Point>,
    /// The last move: the one stone with a mark. Several marked stones are a variation or a
    /// numbered game, and do not tell.
    pub last: Option<Point>,
}

/// Why a picture could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubt {
    /// One flat colour: the capture does not work.
    Blank,
    /// No board in the picture.
    NoGrid,
    /// The board is cut off, or the grid lies outside the picture.
    Outside,
    /// This point is neither a stone nor a bare crossing.
    Point(Point),
}

/// Finds the board and reads it.
pub fn read_board(picture: &Picture) -> Result<(Grid, Reading), Doubt> {
    if picture.is_blank() {
        return Err(Doubt::Blank);
    }
    let mut doubt = None;
    for grid in grid::find(picture) {
        match read(picture, &grid) {
            Ok(reading) => return Ok((grid, reading)),
            // The likeliest grid gives the reason.
            Err(e) => doubt = doubt.or(Some(e)),
        }
    }
    Err(doubt.unwrap_or(Doubt::NoGrid))
}

/// Reads the board at `grid`, which may come from an earlier picture of the same window.
pub fn read(picture: &Picture, grid: &Grid) -> Result<Reading, Doubt> {
    let n = grid.size.get();
    let points = (0..n).flat_map(|y| (0..n).map(move |x| Point { x, y }));
    let mut view = View {
        picture,
        grid,
        least: LINE,
    };
    let wood: Vec<Wood> = points
        .clone()
        .map(|p| view.wood(p))
        .collect::<Result<_, _>>()?;
    view.least = view.line_strength(points.clone().zip(wood.iter().copied()));
    let cells: Vec<Cell> = points
        .clone()
        .zip(wood)
        .map(|(p, wood)| view.cell(p, wood))
        .collect::<Result<_, _>>()?;

    if let Some(p) = view.open_side(&cells) {
        return Err(Doubt::Point(p));
    }

    // A stone that is fainter than the others of its colour is a hover or a hint, not a move.
    for color in [Color::Black, Color::White] {
        let mut tones: Vec<f32> = cells
            .iter()
            .filter(|c| c.stone == Some(color))
            .map(|c| c.tone)
            .collect();
        let Some(usual) = median(&mut tones) else {
            continue;
        };
        let odd = points
            .clone()
            .zip(&cells)
            .find(|(_, c)| c.stone == Some(color) && (c.tone - usual).abs() > 32.0);
        if let Some((p, _)) = odd {
            return Err(Doubt::Point(p));
        }
    }

    let mut marked = Vec::new();
    for color in [Color::Black, Color::White] {
        let mut drawn: Vec<f32> = cells
            .iter()
            .filter(|c| c.stone == Some(color))
            .map(|c| c.drawn)
            .collect();
        // With a number on every stone the usual is high, so never expect more than a highlight:
        // on Fox's raised black stones that is about a tenth of the middle.
        let usual = median(&mut drawn).unwrap_or(0.0).min(0.12);
        for (p, cell) in points.clone().zip(&cells) {
            if cell.stone == Some(color) && cell.drawn - usual >= MARK {
                marked.push(p);
            }
        }
    }
    marked.sort_unstable_by_key(|p| (p.y, p.x));
    let last = match marked.as_slice() {
        &[only] => Some(only),
        _ => None,
    };
    Ok(Reading {
        size: grid.size,
        stones: cells.iter().map(|c| c.stone).collect(),
        marked,
        last,
    })
}

fn median(values: &mut [f32]) -> Option<f32> {
    values.sort_by(f32::total_cmp);
    values.get(values.len() / 2).copied()
}

/// How far a pixel is from grey.
fn chroma([r, g, b]: [u8; 3]) -> f32 {
    f32::from(r.max(g).max(b) - r.min(g).min(b))
}

/// The bare board around a point.
#[derive(Debug, Clone, Copy)]
struct Wood {
    luma: f32,
    chroma: f32,
}

#[derive(Debug, Clone, Copy)]
struct Cell {
    stone: Option<Color>,
    wood: Wood,
    /// The brightness of the stone's ring.
    tone: f32,
    /// The share of the inside that differs from the ring.
    drawn: f32,
}

struct View<'a> {
    picture: &'a Picture,
    grid: &'a Grid,
    /// What a line has to stand out by on this board.
    least: f32,
}

impl View<'_> {
    /// The pixel at a place in the picture.
    fn at(&self, x: f32, y: f32) -> Result<[u8; 3], Doubt> {
        let inside = x >= 0.0
            && y >= 0.0
            && x < self.picture.width() as f32
            && y < self.picture.height() as f32;
        if !inside {
            return Err(Doubt::Outside);
        }
        Ok(self.picture.pixel(x as u32, y as u32))
    }

    /// The pixels between `from` and `to` steps of a point that are in the picture. A board
    /// drawn to the very edge cuts the outer stones a little.
    fn ring(&self, p: Point, from: f32, to: f32) -> Vec<[u8; 3]> {
        let (cx, cy) = self.grid.point(p);
        let (rx, ry) = (self.grid.step_x * to, self.grid.step_y * to);
        let mut pixels = Vec::new();
        for y in (cy - ry).floor().max(0.0) as u32..=(cy + ry).ceil().max(0.0) as u32 {
            for x in (cx - rx).floor().max(0.0) as u32..=(cx + rx).ceil().max(0.0) as u32 {
                if x >= self.picture.width() || y >= self.picture.height() {
                    continue;
                }
                let dx = (x as f32 + 0.5 - cx) / self.grid.step_x;
                let dy = (y as f32 + 0.5 - cy) / self.grid.step_y;
                let d = (dx * dx + dy * dy).sqrt();
                if d >= from && d <= to {
                    pixels.push(self.picture.pixel(x, y));
                }
            }
        }
        pixels
    }

    /// The directions a line leaves the point in, or with `there` false, those where the board
    /// ends.
    fn lines(&self, p: Point, there: bool) -> impl Iterator<Item = (f32, f32)> {
        let last = self.grid.size.get() - 1;
        [
            (p.x > 0, (-1.0, 0.0)),
            (p.x < last, (1.0, 0.0)),
            (p.y > 0, (0.0, -1.0)),
            (p.y < last, (0.0, 1.0)),
        ]
        .into_iter()
        .filter_map(move |(leaves, way)| (leaves == there).then_some(way))
    }

    /// The bare board in the middles of the cells around the point, which no stone reaches.
    fn wood(&self, p: Point) -> Result<Wood, Doubt> {
        let last = self.grid.size.get() - 1;
        let (cx, cy) = self.grid.point(p);
        let mut patches = Vec::new();
        for (there_x, way_x) in [(p.x > 0, -0.5), (p.x < last, 0.5)] {
            for (there_y, way_y) in [(p.y > 0, -0.5), (p.y < last, 0.5)] {
                if !(there_x && there_y) {
                    continue;
                }
                let (x, y) = (cx + way_x * self.grid.step_x, cy + way_y * self.grid.step_y);
                let reach = (self.grid.step() * 0.07).round().max(1.0) as i32;
                let (mut light, mut tint, mut count) = (0.0, 0.0, 0.0);
                for dy in -reach..=reach {
                    for dx in -reach..=reach {
                        let pixel = self.at(x + dx as f32, y + dy as f32)?;
                        light += luma(pixel);
                        tint += chroma(pixel);
                        count += 1.0;
                    }
                }
                patches.push(Wood {
                    luma: light / count,
                    chroma: tint / count,
                });
            }
        }
        let low = patches.iter().map(|w| w.luma).fold(f32::MAX, f32::min);
        let high = patches.iter().map(|w| w.luma).fold(f32::MIN, f32::max);
        // The edge of something that covers the board.
        if high - low > 55.0 {
            return Err(Doubt::Point(p));
        }
        let count = patches.len() as f32;
        Ok(Wood {
            luma: patches.iter().map(|w| w.luma).sum::<f32>() / count,
            chroma: patches.iter().map(|w| w.chroma).sum::<f32>() / count,
        })
    }

    fn cell(&self, p: Point, wood: Wood) -> Result<Cell, Doubt> {
        let ring = self.ring(p, RING.0, RING.1);
        if ring.is_empty() {
            return Err(Doubt::Outside);
        }
        let share = |test: &dyn Fn([u8; 3]) -> bool| {
            ring.iter().filter(|&&pixel| test(pixel)).count() as f32 / ring.len() as f32
        };
        // A black stone is far below half the board's brightness; a half transparent one is not.
        let dark = share(&|pixel| {
            chroma(pixel) <= 60.0 && luma(pixel) <= (wood.luma * 0.42).max(wood.luma - 130.0)
        });
        // A white stone is brighter than the board, or as bright and without its colour. Fox's
        // raised stones turn a warm grey on their far side, darker than bright wood but still far
        // less coloured than it.
        let light = share(&|pixel| {
            let (l, c) = (luma(pixel), chroma(pixel));
            c <= 60.0
                && (l >= wood.luma + 40.0
                    || (l >= wood.luma - 12.0 && c <= wood.chroma * 0.35)
                    || (l >= wood.luma * 0.6 && c <= wood.chroma * 0.45))
        });
        let board = share(&|pixel| {
            (luma(pixel) - wood.luma).abs() <= 16.0 && (chroma(pixel) - wood.chroma).abs() <= 24.0
        });
        let stone = if self.bare(p, wood) {
            None
        } else if board > BOARD || self.shows_through(p) {
            return Err(Doubt::Point(p));
        } else if dark >= AGREE {
            Some(Color::Black)
        } else if light >= AGREE {
            Some(Color::White)
        } else {
            return Err(Doubt::Point(p));
        };
        let tone = ring.iter().map(|&pixel| luma(pixel)).sum::<f32>() / ring.len() as f32;
        let inside = self.ring(p, 0.0, INSIDE);
        let within = |test: &dyn Fn([u8; 3]) -> bool| {
            inside.iter().filter(|&&pixel| test(pixel)).count() as f32 / inside.len().max(1) as f32
        };
        Ok(Cell {
            stone,
            wood,
            tone,
            drawn: within(&|pixel| (luma(pixel) - tone).abs() > 70.0 || chroma(pixel) > 90.0),
        })
    }

    /// The brightness beside a line, at `place` steps from the point and `by` pixels across.
    fn across(&self, p: Point, way: (f32, f32), place: f32, by: f32) -> Option<f32> {
        let (cx, cy) = self.grid.point(p);
        let x = cx + way.0 * self.grid.step_x * place + way.1 * by;
        let y = cy + way.1 * self.grid.step_y * place + way.0 * by;
        self.at(x, y).ok().map(luma)
    }

    /// How much the line that leaves the point in `way` stands out from what is beside it, and how
    /// much that differs from the board. `None` where the picture ends.
    fn line(&self, p: Point, way: (f32, f32), wood: Wood, places: &[f32]) -> Option<(f32, f32)> {
        let step = self.grid.step();
        let reach = (step * 0.06).ceil().max(2.0) as i32;
        // Beside an outer line is the margin, where clients draw labels and signs.
        let last = self.grid.size.get() - 1;
        let margin = |by: f32| {
            let (x, y) = (way.1 * by, way.0 * by);
            (x < 0.0 && p.x == 0)
                || (x > 0.0 && p.x == last)
                || (y < 0.0 && p.y == 0)
                || (y > 0.0 && p.y == last)
        };
        let sides = [-step * 0.2, step * 0.2];
        let (mut line, mut beside, mut off_board) = (0.0, 0.0, 0.0);
        for &place in places {
            let mut most: f32 = 0.0;
            for by in -reach..=reach {
                let off = self.across(p, way, place, by as f32)? - wood.luma;
                if off.abs() > most.abs() {
                    most = off;
                }
            }
            line += most;
            let (mut sum, mut far, mut count) = (0.0, 0.0f32, 0.0);
            for by in sides.into_iter().filter(|&by| !margin(by)) {
                let off = self.across(p, way, place, by)? - wood.luma;
                sum += off;
                far = far.max(off.abs());
                count += 1.0;
            }
            beside += sum / count;
            off_board += far;
        }
        let places = places.len() as f32;
        Some(((line - beside).abs() / places, off_board / places))
    }

    /// True when the point is empty: the board's own colour, and every line that leaves the point
    /// in sight. A window over the board has no lines, so it never passes.
    fn bare(&self, p: Point, wood: Wood) -> bool {
        self.lines(p, true).all(|way| {
            self.line(p, way, wood, &NEAR)
                .is_some_and(|(line, beside)| line >= self.least && beside <= 24.0)
        })
    }

    /// What a line has to stand out by, from the board's clearest lines.
    fn line_strength(&self, points: impl Iterator<Item = (Point, Wood)>) -> f32 {
        let mut seen: Vec<f32> = points
            .flat_map(|(p, wood)| {
                self.lines(p, true)
                    .filter_map(move |way| self.line(p, way, wood, &NEAR))
            })
            .filter(|&(line, beside)| line >= LINE && beside <= 24.0)
            .map(|(line, _)| line)
            .collect();
        seen.sort_by(f32::total_cmp);
        seen.get(seen.len() * 4 / 5)
            .map_or(LINE, |clear| LINE.max(clear * CLEAR))
    }

    /// A side of the board its lines run on from: this is the part of a larger board that a
    /// window over the rest leaves in sight. One point says nothing, since clients draw labels
    /// and signs in the margin.
    fn open_side(&self, cells: &[Cell]) -> Option<Point> {
        let n = self.grid.size.get();
        let sides: [(f32, f32); 4] = [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)];
        sides.into_iter().find_map(|way| {
            let side = (0..n).map(|i| match way {
                (x, _) if x < 0.0 => Point { x: 0, y: i },
                (x, _) if x > 0.0 => Point { x: n - 1, y: i },
                (_, y) if y < 0.0 => Point { x: i, y: 0 },
                _ => Point { x: i, y: n - 1 },
            });
            let (mut empty, mut on) = (0, 0);
            let mut first = None;
            for p in side {
                let cell = &cells[usize::from(p.y) * usize::from(n) + usize::from(p.x)];
                if cell.stone.is_some() {
                    continue;
                }
                empty += 1;
                let inner = self.line(p, (-way.0, -way.1), cell.wood, &NEAR);
                let outer = self.line(p, way, cell.wood, &[0.15, 0.2, 0.25, 0.3]);
                // The grain of the wood is never half as strong as a line.
                if let (Some((inner, _)), Some((outer, _))) = (inner, outer)
                    && outer >= inner * 0.5
                {
                    on += 1;
                    first = first.or(Some(p));
                }
            }
            first.filter(|_| on * 2 > empty)
        })
    }

    /// True when the board's lines can be seen through what lies on the point: a stone that
    /// follows the mouse, or a hint.
    fn shows_through(&self, p: Point) -> bool {
        // Clear of a stone's rim, which is blurred when Windows scales the window.
        const PLACES: [f32; 3] = [0.28, 0.32, 0.36];
        let step = self.grid.step();
        let beside = (step * 0.12).max(2.0);
        self.lines(p, true).all(|way| {
            let contrast: Option<f32> = PLACES
                .iter()
                .map(|&place| {
                    let middle = [-1.0, 0.0, 1.0]
                        .iter()
                        .map(|&by| self.across(p, way, place, by))
                        .try_fold(f32::MAX, |low, value| Some(low.min(value?)))?;
                    let sides = self
                        .across(p, way, place, -beside)?
                        .min(self.across(p, way, place, beside)?);
                    Some(sides - middle)
                })
                .sum();
            contrast.is_some_and(|sum| sum / PLACES.len() as f32 >= 9.0)
        })
    }
}
