//! Reads every picture of a recording and compares the result with the game's record: the answer
//! to whether board sync can be built (board sync design, section 8).

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::Path;

use aji_core::game::Game;
use aji_core::{Color, Point};

use crate::read::{Doubt, read_board};
use crate::recording::{END, Method, WindowState, load};
use crate::title::{self, FoxTitle};
use crate::{Picture, Reading};

/// A picture that stayed this long was there for two samples in a row, which is when Aji would
/// use it.
const STEADY_MS: u64 = 400;
/// The step the gate is judged on.
const WATCH: &str = "watch";
/// The share of steady pictures that must be read.
const GATE: f32 = 0.95;

/// How a board that was read compares with the game's record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The position at the title's move number.
    Right,
    /// The position this many moves after the title's number, or before it when negative.
    Off(i64),
    /// A position of the game, under a title without a number.
    Unnumbered,
    /// No position of the game.
    Wrong,
}

/// One entry of the recording and what became of it.
#[derive(Debug, Clone)]
pub struct Line {
    pub at_ms: u64,
    pub step: String,
    pub method: Method,
    pub window: WindowState,
    pub title: String,
    pub picture: Option<String>,
    pub steady: bool,
    pub reading: Result<Reading, String>,
    /// `None` without a record or a reading.
    pub verdict: Option<Verdict>,
}

/// The counts for one step and one method, over its steady pictures.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts {
    /// All entries with a picture, steady or not.
    pub pictures: u32,
    pub steady: u32,
    pub read: u32,
    /// Why the others were not read.
    pub refused: BTreeMap<String, u32>,
    pub right: u32,
    /// By how many moves off.
    pub off: BTreeMap<i64, u32>,
    pub unnumbered: u32,
    pub wrong: u32,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub lines: Vec<Line>,
    pub compared: bool,
}

/// Checks the recording in `folder`, against the game's record when there is one.
pub fn check(folder: &Path, game: Option<&Game>) -> io::Result<Report> {
    let positions: Vec<(i64, Vec<Option<Color>>)> = game
        .map(|game| {
            game.main_line()
                .iter()
                .map(|&node| {
                    let number = i64::from(game.move_number(node));
                    (number, game.board_at(node).stones())
                })
                .collect()
        })
        .unwrap_or_default();
    let entries = load(folder)?;
    // Pictures are shared between entries, and reading one is the slow part.
    let mut read: BTreeMap<String, Result<Reading, String>> = BTreeMap::new();
    let mut lines = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        if entry.step == END {
            continue;
        }
        let until = entries[i + 1..]
            .iter()
            .find(|e| e.method == entry.method)
            .map(|e| e.at_ms);
        let reading = match (&entry.picture, &entry.error) {
            (Some(name), _) => read
                .entry(name.clone())
                .or_insert_with(|| {
                    let picture =
                        Picture::load_png(&folder.join(name)).map_err(|e| e.to_string())?;
                    read_board(&picture)
                        .map(|(_, reading)| reading)
                        .map_err(describe)
                })
                .clone(),
            (None, Some(error)) => Err(error.clone()),
            (None, None) => Err("no picture".into()),
        };
        let verdict = match &reading {
            Ok(reading) if !positions.is_empty() => {
                Some(judge(reading, number(&entry.title), &positions))
            }
            _ => None,
        };
        lines.push(Line {
            at_ms: entry.at_ms,
            step: entry.step.clone(),
            method: entry.method,
            window: entry.window,
            title: entry.title.clone(),
            picture: entry.picture.clone(),
            steady: until.is_some_and(|until| until.saturating_sub(entry.at_ms) >= STEADY_MS),
            reading,
            verdict,
        });
    }
    Ok(Report {
        lines,
        compared: !positions.is_empty(),
    })
}

fn describe(doubt: Doubt) -> String {
    match doubt {
        Doubt::Blank => "blank".into(),
        Doubt::NoGrid => "no board".into(),
        Doubt::Outside => "cut off".into(),
        Doubt::Point(_) => "a doubtful point".into(),
    }
}

/// The move number a title shows.
fn number(title: &str) -> Option<i64> {
    match title::parse(title)? {
        FoxTitle::Room { number, .. } => number.map(i64::from),
        // The end of a record names only its length.
        FoxTitle::Record { number, total } => number.or(total).map(i64::from),
    }
}

fn judge(
    reading: &Reading,
    number: Option<i64>,
    positions: &[(i64, Vec<Option<Color>>)],
) -> Verdict {
    let same = positions
        .iter()
        .filter(|(_, stones)| *stones == reading.stones)
        .map(|&(at, _)| at);
    let Some(number) = number else {
        return if same.count() > 0 {
            Verdict::Unnumbered
        } else {
            Verdict::Wrong
        };
    };
    match same
        .map(|at| at - number)
        .min_by_key(|off| off.unsigned_abs())
    {
        Some(0) => Verdict::Right,
        Some(off) => Verdict::Off(off),
        None => Verdict::Wrong,
    }
}

impl Report {
    /// The counts for each step, in the recording's order, and each method.
    pub fn counts(&self) -> Vec<(&str, Method, Counts)> {
        let mut steps: Vec<&str> = Vec::new();
        for line in &self.lines {
            if !steps.contains(&line.step.as_str()) {
                steps.push(&line.step);
            }
        }
        let mut all = Vec::new();
        for step in steps {
            for method in Method::ALL {
                let mut counts = Counts::default();
                let lines = self
                    .lines
                    .iter()
                    .filter(|l| l.step == step && l.method == method);
                let mut any = false;
                for line in lines {
                    any = true;
                    counts.add(line);
                }
                if any {
                    all.push((step, method, counts));
                }
            }
        }
        all
    }

    /// Whether `method` reads well enough to build board sync on: nothing wrong, and nearly
    /// every steady picture read, while the owner just watched.
    pub fn passes(&self, method: Method) -> bool {
        self.counts().iter().any(|(step, m, counts)| {
            *step == WATCH
                && *m == method
                && counts.steady > 0
                && counts.wrong == 0
                && counts.read as f32 >= counts.steady as f32 * GATE
        })
    }

    /// Every entry, one a line.
    pub fn timeline(&self) -> impl fmt::Display + '_ {
        struct Timeline<'a>(&'a Report);
        impl fmt::Display for Timeline<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                for line in &self.0.lines {
                    writeln!(f, "{line}")?;
                }
                Ok(())
            }
        }
        Timeline(self)
    }
}

impl Counts {
    fn add(&mut self, line: &Line) {
        self.pictures += u32::from(line.picture.is_some());
        if !line.steady {
            return;
        }
        self.steady += 1;
        match &line.reading {
            Ok(_) => self.read += 1,
            Err(why) => *self.refused.entry(why.clone()).or_default() += 1,
        }
        match line.verdict {
            Some(Verdict::Right) => self.right += 1,
            Some(Verdict::Off(by)) => *self.off.entry(by).or_default() += 1,
            Some(Verdict::Unnumbered) => self.unnumbered += 1,
            Some(Verdict::Wrong) => self.wrong += 1,
            None => {}
        }
    }
}

fn coordinate(p: Point, size: u8) -> String {
    // Letters skip I, and rows count from the bottom.
    let letter = char::from(b'A' + p.x + u8::from(p.x >= 8));
    format!("{letter}{}", size - p.y)
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.at_ms as f64 / 1000.0;
        write!(
            f,
            "{seconds:8.1}s {:<10} {:<16} {:<9} ",
            self.step,
            self.method.name(),
            format!("{:?}", self.window).to_lowercase(),
        )?;
        match &self.reading {
            Ok(reading) => {
                let count = |color| reading.stones.iter().filter(|s| **s == Some(color)).count();
                write!(
                    f,
                    "{} black, {} white, {} marked, last {}",
                    count(Color::Black),
                    count(Color::White),
                    reading.marked.len(),
                    reading
                        .last
                        .map_or("unknown".into(), |p| coordinate(p, reading.size.get())),
                )?;
            }
            Err(why) => write!(f, "not read: {why}")?,
        }
        match self.verdict {
            Some(Verdict::Right) => write!(f, "; right")?,
            Some(Verdict::Off(by)) => write!(f, "; {by:+} moves from the title")?,
            Some(Verdict::Unnumbered) => write!(f, "; in the game")?,
            Some(Verdict::Wrong) => write!(f, "; WRONG")?,
            None => {}
        }
        if !self.steady {
            write!(f, "; brief")?;
        }
        write!(f, " | {}", self.title)?;
        if let Some(picture) = &self.picture {
            write!(f, " | {picture}")?;
        }
        Ok(())
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (step, method, c) in self.counts() {
            writeln!(
                f,
                "{step}, {}: {} pictures, {} steady, {} read",
                method.name(),
                c.pictures,
                c.steady,
                c.read
            )?;
            for (why, count) in &c.refused {
                writeln!(f, "    {count} not read: {why}")?;
            }
            if self.compared && c.read > 0 {
                write!(f, "    against the record: {} right", c.right)?;
                for (by, count) in &c.off {
                    write!(f, ", {count} at {by:+} moves")?;
                }
                if c.unnumbered > 0 {
                    write!(f, ", {} in the game without a number", c.unnumbered)?;
                }
                writeln!(f, ", {} wrong", c.wrong)?;
            }
        }
        let wrong: Vec<&Line> = self
            .lines
            .iter()
            .filter(|l| l.steady && l.step == WATCH && l.verdict == Some(Verdict::Wrong))
            .collect();
        if !wrong.is_empty() {
            writeln!(f, "\nWrong while watching:")?;
            for line in wrong {
                writeln!(f, "{line}")?;
            }
        }
        writeln!(f)?;
        for method in Method::ALL {
            let watched = self
                .lines
                .iter()
                .any(|l| l.step == WATCH && l.method == method);
            let verdict = match (self.passes(method), self.compared) {
                _ if !watched => "not recorded while watching",
                (true, true) => "passes",
                (true, false) => "reads well; give the game's SGF to check it is right",
                (false, _) => "does not pass",
            };
            writeln!(f, "{}: {verdict}", method.name())?;
        }
        Ok(())
    }
}
