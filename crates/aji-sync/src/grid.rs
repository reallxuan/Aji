//! Finds the board's lines in a picture.
//!
//! A line is a long, thin run of pixels that differs from both its sides. Each column and row of
//! the picture is scored by how much of it looks like that, and the board is the evenly spaced
//! comb that fits the scores best. Nothing depends on a client's colours or its board's frame.

use aji_core::{BoardSize, Point};

use crate::Picture;

/// How much darker or lighter than both its sides a line is.
const CONTRAST: i32 = 16;
/// The board sizes looked for, largest first.
const SIZES: [u8; 3] = [19, 13, 9];
/// The closest two lines may be, in pixels: below this, stones have too few pixels to read.
const MIN_STEP: f32 = 12.0;
/// The first pixels of a run do not count. The side of a round stone gives a run this long, and
/// touching stones would otherwise draw a second grid between the lines.
const SHORT_RUN: usize = 8;
/// A peak reaches at least this share of the picture's side above the ordinary columns.
const PEAK: f32 = 0.04;

/// Where the board's lines are, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub size: BoardSize,
    /// The middle of the first column and row.
    pub left: f32,
    pub top: f32,
    pub step_x: f32,
    pub step_y: f32,
}

impl Grid {
    /// The middle of a point.
    pub fn point(&self, p: Point) -> (f32, f32) {
        (
            self.left + self.step_x * f32::from(p.x),
            self.top + self.step_y * f32::from(p.y),
        )
    }

    /// The distance between two lines: the smaller of the two directions.
    pub fn step(&self) -> f32 {
        self.step_x.min(self.step_y)
    }
}

/// Finds the board. Empty when the picture shows no grid that fits.
///
/// There is usually one answer. When stones hide an outer line, the board may as well be one line
/// further over, and only its stones can tell: the first answer that can be read is the board.
pub fn find(picture: &Picture) -> Vec<Grid> {
    let luma = Luma::of(picture);
    // Dark lines on a light board, or light lines on a dark one.
    let best = [1, -1]
        .into_iter()
        .filter_map(|sign| {
            let columns = peaks(&luma.line_scores(sign, Axis::Columns));
            let rows = peaks(&luma.line_scores(sign, Axis::Rows));
            SIZES
                .into_iter()
                .filter_map(|n| Some((n, fit(&columns, n)?, fit(&rows, n)?)))
                .filter(|(_, x, y)| (0.9..=1.1).contains(&(x.step / y.step)))
                .max_by(|a, b| (a.1.score + a.2.score).total_cmp(&(b.1.score + b.2.score)))
        })
        .max_by(|a, b| (a.1.score + a.2.score).total_cmp(&(b.1.score + b.2.score)));
    let Some((n, x, y)) = best else {
        return Vec::new();
    };
    let size = BoardSize::new(n).expect("a board size");
    y.places()
        .flat_map(|top| x.places().map(move |left| (left, top)))
        .map(|(left, top)| Grid {
            size,
            left,
            top,
            step_x: x.step,
            step_y: y.step,
        })
        .collect()
}

#[derive(Clone, Copy)]
enum Axis {
    Columns,
    Rows,
}

struct Luma {
    width: usize,
    height: usize,
    values: Vec<i32>,
}

impl Luma {
    fn of(picture: &Picture) -> Luma {
        let (width, height) = (picture.width(), picture.height());
        let values = (0..height)
            .flat_map(|y| (0..width).map(move |x| luma(picture.pixel(x, y)) as i32))
            .collect();
        Luma {
            width: width as usize,
            height: height as usize,
            values,
        }
    }

    /// For each column (or row), the share of its pixels in long runs that look like a line.
    fn line_scores(&self, sign: i32, axis: Axis) -> Vec<f32> {
        // Far enough to clear a line, near enough to miss the next one.
        let reach = (self.width.min(self.height) / 220).clamp(3, 9);
        let (across, along) = match axis {
            Axis::Columns => (self.width, self.height),
            Axis::Rows => (self.height, self.width),
        };
        let at = |i: usize, j: usize| match axis {
            Axis::Columns => self.values[j * self.width + i],
            Axis::Rows => self.values[i * self.width + j],
        };
        (0..across)
            .map(|i| {
                if i < reach || i + reach >= across {
                    return 0.0;
                }
                let (mut run, mut hits) = (0, 0);
                for j in 0..along {
                    let here = at(i, j) * sign;
                    let line = here + CONTRAST <= at(i - reach, j) * sign
                        && here + CONTRAST <= at(i + reach, j) * sign;
                    run = if line { run + 1 } else { 0 };
                    hits += usize::from(run > SHORT_RUN);
                }
                hits as f32 / along as f32
            })
            .collect()
    }
}

/// Perceived brightness, 0 to 255.
pub(crate) fn luma([r, g, b]: [u8; 3]) -> f32 {
    0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b)
}

#[derive(Debug, Clone, Copy)]
struct Peak {
    at: f32,
    height: f32,
}

/// The columns that stand out, each run of neighbours as one peak at its middle.
fn peaks(scores: &[f32]) -> Vec<Peak> {
    let mut sorted = scores.to_vec();
    sorted.sort_by(f32::total_cmp);
    let ordinary = sorted[sorted.len() / 2];
    let top = sorted[sorted.len() - 1] - ordinary;
    let floor = ordinary + PEAK.max(top * 0.12);
    let mut found = Vec::new();
    let mut i = 0;
    while i < scores.len() {
        if scores[i] < floor {
            i += 1;
            continue;
        }
        let start = i;
        while i < scores.len() && scores[i] >= floor {
            i += 1;
        }
        let run = &scores[start..i];
        let weight: f32 = run.iter().map(|s| s - ordinary).sum();
        let middle: f32 = run
            .iter()
            .zip(start..)
            .map(|(s, x)| (s - ordinary) * (x as f32 + 0.5))
            .sum();
        found.push(Peak {
            at: middle / weight,
            height: run.iter().copied().fold(0.0, f32::max) - ordinary,
        });
    }
    found
}

struct Comb {
    first: f32,
    step: f32,
    score: f32,
    /// Whether the first and the last line were seen.
    ends: (bool, bool),
}

impl Comb {
    /// Where the first line may be, likeliest first.
    fn places(&self) -> impl Iterator<Item = f32> + Clone + use<> {
        let (low, high) = self.ends;
        [
            Some(self.first),
            (!low).then_some(self.first + self.step),
            (!high).then_some(self.first - self.step),
        ]
        .into_iter()
        .flatten()
    }
}

/// The best row of `n` evenly spaced peaks.
fn fit(peaks: &[Peak], n: u8) -> Option<Comb> {
    let mut best: Option<Comb> = None;
    for (i, low) in peaks.iter().enumerate() {
        for high in &peaks[i + 1..] {
            // Stones can hide an outer line, so the pair may be its neighbours instead.
            for (before, after) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let step = (high.at - low.at) / f32::from(n - 1 - before - after);
                if step < MIN_STEP {
                    continue;
                }
                let first = low.at - step * f32::from(before);
                let Some(comb) = comb(peaks, n, first, step) else {
                    continue;
                };
                if best.as_ref().is_none_or(|b| comb.score > b.score) {
                    best = Some(comb);
                }
            }
        }
    }
    best
}

/// Scores `n` lines from `first`, `step` apart; `None` when they are not a whole board.
fn comb(peaks: &[Peak], n: u8, first: f32, step: f32) -> Option<Comb> {
    let last = first + step * f32::from(n - 1);
    let reach = (step * 0.07).max(1.3);
    let near = |want: f32| {
        peaks
            .iter()
            .filter(|p| (p.at - want).abs() <= reach)
            .max_by(|a, b| a.height.total_cmp(&b.height))
    };
    let matched: Vec<(f32, &Peak)> = (0..n)
        .filter_map(|k| Some((f32::from(k), near(first + step * f32::from(k))?)))
        .collect();
    // Stones can hide a few lines, never many.
    if matched.len() + usize::from(n / 6) < usize::from(n) {
        return None;
    }
    let explained: f32 = matched.iter().map(|(_, p)| p.height).sum();
    // Where the lines go on, this is a part of a larger board.
    let usual = explained / matched.len() as f32;
    let outside = [1.0, 2.0, 3.0].map(|k| [first - step * k, last + step * k]);
    if outside
        .iter()
        .flatten()
        .any(|&at| near(at).is_some_and(|p| p.height >= usual * 0.5))
    {
        return None;
    }
    let all: f32 = peaks
        .iter()
        .filter(|p| p.at >= first - reach && p.at <= last + reach)
        .map(|p| p.height)
        .sum();
    // Lines the comb steps over count against it: every second line is not a board.
    let score = explained - (all - explained);
    let (first, step) = straight(&matched);
    (score > 0.0).then_some(Comb {
        first,
        step,
        score,
        ends: (near(first).is_some(), near(last).is_some()),
    })
}

/// The first place and the step that fit the matched peaks best (least squares).
fn straight(matched: &[(f32, &Peak)]) -> (f32, f32) {
    let n = matched.len() as f32;
    let mean_k = matched.iter().map(|(k, _)| k).sum::<f32>() / n;
    let mean_at = matched.iter().map(|(_, p)| p.at).sum::<f32>() / n;
    let over: f32 = matched
        .iter()
        .map(|(k, p)| (k - mean_k) * (p.at - mean_at))
        .sum();
    let under: f32 = matched.iter().map(|(k, _)| (k - mean_k).powi(2)).sum();
    let step = over / under;
    (mean_at - mean_k * step, step)
}
