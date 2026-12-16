//! What a Go client's window showed over time: pictures of its board, its titles and its states,
//! in a folder. `aji-sync-probe` writes recordings and `aji-sync-check` reads them.
//!
//! A recording shows other people's games. It stays on the owner's machines and never enters git
//! (board sync design, anti-goals).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Picture;

/// The file that lists a recording's entries, one JSON object a line.
pub const ENTRIES: &str = "recording.jsonl";
/// The step of the entries that close a recording.
pub const END: &str = "end";

/// A way to get a picture of a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Method {
    /// Copying the board window's own drawing surface.
    Surface,
    /// Windows Graphics Capture.
    GraphicsCapture,
    /// `PrintWindow` with full-content rendering.
    PrintWindow,
}

impl Method {
    pub const ALL: [Method; 3] = [
        Method::Surface,
        Method::GraphicsCapture,
        Method::PrintWindow,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Method::Surface => "surface",
            Method::GraphicsCapture => "graphics-capture",
            Method::PrintWindow => "print-window",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowState {
    Normal,
    Minimised,
    /// Closed.
    Gone,
}

/// What one method saw from `at_ms` until its next entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Since the recording started.
    pub at_ms: u64,
    /// What the owner was asked to do.
    pub step: String,
    pub method: Method,
    pub window: WindowState,
    pub title: String,
    /// The picture's file in the folder.
    pub picture: Option<String>,
    /// Why there is no picture.
    pub error: Option<String>,
}

/// One look at the window.
#[derive(Debug, Clone)]
pub struct Sample<'a> {
    pub at_ms: u64,
    pub step: &'a str,
    pub method: Method,
    pub window: WindowState,
    pub title: &'a str,
    pub picture: Result<Picture, String>,
}

/// Writes a recording.
pub struct Recorder {
    folder: PathBuf,
    entries: File,
    pictures: u32,
    last: BTreeMap<Method, (Entry, Option<Picture>)>,
}

impl Recorder {
    /// Starts a recording in a new folder.
    pub fn create(folder: &Path) -> io::Result<Recorder> {
        std::fs::create_dir(folder)?;
        Ok(Recorder {
            folder: folder.to_owned(),
            entries: File::create_new(folder.join(ENTRIES))?,
            pictures: 0,
            last: BTreeMap::new(),
        })
    }

    /// Adds a sample if anything changed since the method's last one. Returns whether it did.
    pub fn add(&mut self, sample: Sample<'_>) -> io::Result<bool> {
        let (picture, error) = match sample.picture {
            Ok(picture) => (Some(picture), None),
            Err(error) => (None, Some(error)),
        };
        let before = self.last.get(&sample.method);
        let name = match (&picture, before) {
            (None, _) => None,
            (Some(new), Some((entry, Some(old)))) if new == old => entry.picture.clone(),
            (Some(new), _) => {
                self.pictures += 1;
                let name = format!("{:05}-{}.png", self.pictures, sample.method.name());
                new.save_png(&self.folder.join(&name))?;
                Some(name)
            }
        };
        let entry = Entry {
            at_ms: sample.at_ms,
            step: sample.step.to_owned(),
            method: sample.method,
            window: sample.window,
            title: sample.title.to_owned(),
            picture: name,
            error,
        };
        let same = before.is_some_and(|(old, _)| {
            Entry {
                at_ms: entry.at_ms,
                ..old.clone()
            } == entry
        });
        if same {
            return Ok(false);
        }
        self.write(&entry)?;
        self.last.insert(sample.method, (entry, picture));
        Ok(true)
    }

    /// Ends the recording, so the last entries have a length.
    pub fn finish(mut self, at_ms: u64) -> io::Result<()> {
        for (entry, _) in std::mem::take(&mut self.last).into_values() {
            self.write(&Entry {
                at_ms,
                step: END.into(),
                ..entry
            })?;
        }
        self.entries.sync_all()
    }

    fn write(&mut self, entry: &Entry) -> io::Result<()> {
        let mut line = serde_json::to_vec(entry)?;
        line.push(b'\n');
        // At once and in one piece: the owner may close the program at any moment.
        self.entries.write_all(&line)
    }
}

/// Reads a recording's entries. A line that was cut off is left out.
pub fn load(folder: &Path) -> io::Result<Vec<Entry>> {
    let text = std::fs::read(folder.join(ENTRIES))?;
    Ok(text
        .split(|&b| b == b'\n')
        .filter_map(|line| serde_json::from_slice(line).ok())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(shade: u8) -> Picture {
        Picture::new(2, 2, vec![shade; 12]).unwrap()
    }

    fn sample(at_ms: u64, title: &str, picture: Result<Picture, String>) -> Sample<'_> {
        Sample {
            at_ms,
            step: "watch",
            method: Method::Surface,
            window: WindowState::Normal,
            title,
            picture,
        }
    }

    #[test]
    fn only_changes_are_written() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("r");
        let mut r = Recorder::create(&folder).unwrap();
        assert!(r.add(sample(0, "a", Ok(picture(1)))).unwrap());
        assert!(!r.add(sample(200, "a", Ok(picture(1)))).unwrap());
        assert!(r.add(sample(400, "b", Ok(picture(1)))).unwrap());
        assert!(r.add(sample(600, "b", Ok(picture(2)))).unwrap());
        assert!(r.add(sample(800, "b", Err("gone".into()))).unwrap());
        // Another method has its own last picture.
        let other = Sample {
            method: Method::PrintWindow,
            ..sample(900, "b", Ok(picture(2)))
        };
        assert!(r.add(other).unwrap());
        r.finish(1000).unwrap();

        let entries = load(&folder).unwrap();
        let seen: Vec<_> = entries
            .iter()
            .map(|e| {
                let picture = e.picture.as_deref();
                (e.at_ms, e.step.as_str(), e.title.as_str(), picture)
            })
            .collect();
        assert_eq!(
            seen,
            [
                (0, "watch", "a", Some("00001-surface.png")),
                (400, "watch", "b", Some("00001-surface.png")),
                (600, "watch", "b", Some("00002-surface.png")),
                (800, "watch", "b", None),
                (900, "watch", "b", Some("00003-print-window.png")),
                (1000, "end", "b", None),
                (1000, "end", "b", Some("00003-print-window.png")),
            ]
        );
        assert_eq!(entries[3].error.as_deref(), Some("gone"));
        assert_eq!(
            Picture::load_png(&folder.join("00002-surface.png")).unwrap(),
            picture(2)
        );
    }

    #[test]
    fn a_recording_never_replaces_another() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Recorder::create(dir.path()).is_err());
    }

    #[test]
    fn a_cut_off_line_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("r");
        let mut r = Recorder::create(&folder).unwrap();
        r.add(sample(0, "观战中[第89手]", Ok(picture(1)))).unwrap();
        r.add(sample(200, "b", Ok(picture(1)))).unwrap();
        drop(r);
        let file = folder.join(ENTRIES);
        let text = std::fs::read(&file).unwrap();
        std::fs::write(&file, &text[..text.len() - 20]).unwrap();
        let entries = load(&folder).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "观战中[第89手]");
    }
}
