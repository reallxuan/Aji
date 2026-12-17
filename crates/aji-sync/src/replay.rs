//! Plays a recording back as the samples a live capture would give: the probe writes an entry
//! only when something changed, so the replay hands out the latest entry every 200 ms of
//! recorded time, as the capture loop looks at the window.

use std::io;
use std::path::{Path, PathBuf};

use crate::picture::Picture;
use crate::read::{Reading, read_board};
use crate::recording::{END, Entry, Method, WindowState, load};
use crate::track::Sample;

/// How often the capture loop looks, in recorded time.
pub const TICK_MS: u64 = 200;

#[derive(Debug, Clone)]
struct Shown {
    at_ms: u64,
    step: String,
    window: WindowState,
    title: String,
    picture: Option<String>,
    error: Option<String>,
}

/// A recording. Pictures are read when the replay reaches them, each once.
pub struct Replay {
    folder: PathBuf,
    shown: Vec<Shown>,
    end_ms: u64,
}

impl Replay {
    /// Reads a recording's `surface` entries, or another method's when it has none.
    pub fn open(folder: &Path) -> io::Result<Replay> {
        let entries = load(folder)?;
        let method = if entries.iter().any(|e| e.method == Method::Surface) {
            Method::Surface
        } else {
            entries.first().map_or(Method::Surface, |e| e.method)
        };
        let end_ms = entries.iter().map(|e| e.at_ms).max().unwrap_or(0);
        let shown = entries
            .into_iter()
            .filter(|e| e.method == method && e.step != END)
            .map(|entry: Entry| Shown {
                at_ms: entry.at_ms,
                step: entry.step,
                window: entry.window,
                title: entry.title,
                picture: entry.picture,
                error: entry.error,
            })
            .collect();
        Ok(Replay {
            folder: folder.to_owned(),
            shown,
            end_ms,
        })
    }

    fn reading(
        &self,
        shown: &Shown,
        cache: &mut Option<(String, Result<Reading, String>)>,
    ) -> Result<Reading, String> {
        let Some(name) = &shown.picture else {
            return Err(shown.error.clone().unwrap_or_else(|| "no picture".into()));
        };
        if let Some((cached, reading)) = cache.as_ref()
            && cached == name
        {
            return reading.clone();
        }
        let reading = Picture::load_png(&self.folder.join(name))
            .map_err(|e| e.to_string())
            .and_then(|picture| {
                read_board(&picture)
                    .map(|(_, reading)| reading)
                    .map_err(|doubt| format!("{doubt:?}"))
            });
        *cache = Some((name.clone(), reading.clone()));
        reading
    }

    /// The recording's length, from its first entry's time 0.
    pub fn duration_ms(&self) -> u64 {
        self.end_ms
    }

    /// Every tick of recorded time with the step it belongs to.
    pub fn timeline(&self) -> impl Iterator<Item = (&str, Sample)> + '_ {
        let start = self.shown.first().map_or(0, |s| s.at_ms);
        let mut at = 0;
        let mut cache = None;
        (start..self.end_ms)
            .step_by(TICK_MS as usize)
            .filter_map(move |t| {
                while at + 1 < self.shown.len() && self.shown[at + 1].at_ms <= t {
                    at += 1;
                }
                let shown = self.shown.get(at)?;
                let reading = self.reading(shown, &mut cache);
                Some((
                    shown.step.as_str(),
                    Sample {
                        at_ms: t,
                        window: shown.window,
                        title: shown.title.clone(),
                        reading,
                    },
                ))
            })
    }

    /// Every tick of recorded time, as the capture loop would have seen it.
    pub fn samples(&self) -> impl Iterator<Item = Sample> + '_ {
        self.timeline().map(|(_, sample)| sample)
    }
}
