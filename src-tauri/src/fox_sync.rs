//! Syncing a Fox window (board sync design): the sources that push its line, from the window
//! itself on Windows or from a recording on any system, and turning the tracker's view into the
//! follow's updates. Aji only looks at Fox; keeping it behind other windows, on the owner's
//! word, is the one thing it does to Fox's window.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use aji_core::game::SourceStart;
use aji_core::sgf::{SgfNode, SgfTree, write_sgf};
use aji_sync::replay::{Replay, TICK_MS};
use aji_sync::track::{TrackState, Tracked, Tracker};
use tokio::sync::mpsc;

use crate::protocol::{FollowStatus, SyncWindow};
use crate::source_follow::{OnStop, Update};

/// What the follow keeps of a Fox sync.
pub struct FoxFollow {
    pub window: String,
    pub note: Option<String>,
    pub control: Arc<dyn FoxWindow>,
    /// Shared with the capture: a minimised Fox is kept behind the other windows.
    pub keep_behind: Arc<AtomicBool>,
}

/// What Aji may do to the window it follows: only keep it behind the others, when asked.
pub trait FoxWindow: Send + Sync {
    fn keep_behind(&self) -> Result<(), String>;
}

/// The window id a replayed recording is listed under.
pub const REPLAY: &str = "replay";

/// The follow's update for a tracker's view; `None` once the window is gone.
pub fn update_of(tracked: &Tracked) -> Option<Update> {
    let (status, waiting, result) = match &tracked.state {
        TrackState::Starting | TrackState::Holding | TrackState::Following => {
            (FollowStatus::Live, 0, None)
        }
        TrackState::Minimised { waiting } => (FollowStatus::Minimised, *waiting, None),
        TrackState::Unreadable => (FollowStatus::Unreadable, 0, None),
        TrackState::NewGame { .. } => (FollowStatus::NewGame, 0, None),
        TrackState::Over { result } => (FollowStatus::Finished, 0, result.clone()),
        TrackState::Gone => return None,
    };
    Some(Update {
        line: tracked.line.clone(),
        status,
        waiting,
        result,
        title: Some(tracked.title.clone()),
        number: tracked.number,
        held: tracked.state == TrackState::Holding,
    })
}

/// The root of a synced game: its board, whose turn it is, and the interface's note.
pub fn start_sgf(start: &SourceStart, note: Option<&str>) -> String {
    let mut root = SgfNode::default();
    root.push("GM", ["1".to_owned()]);
    root.push("FF", ["4".to_owned()]);
    root.push("CA", ["UTF-8".to_owned()]);
    root.push("SZ", [start.size.get().to_string()]);
    let point =
        |p: aji_core::Point| format!("{}{}", char::from(b'a' + p.x), char::from(b'a' + p.y));
    for (id, color) in [
        ("AB", aji_core::Color::Black),
        ("AW", aji_core::Color::White),
    ] {
        let points: Vec<String> = start
            .setup
            .iter()
            .filter(|(c, _)| *c == color)
            .map(|&(_, p)| point(p))
            .collect();
        if !points.is_empty() {
            root.push(id, points);
        }
    }
    if let Some(color) = start.to_play {
        root.push("PL", [color.gtp().to_owned()]);
    }
    if let Some(note) = note.map(str::trim).filter(|n| !n.is_empty()) {
        root.push("C", [note.to_owned()]);
    }
    write_sgf(&[SgfTree {
        nodes: vec![root],
        variations: Vec::new(),
    }])
}

/// A replayed recording: nothing to keep behind.
struct Replayed;

impl FoxWindow for Replayed {
    fn keep_behind(&self) -> Result<(), String> {
        Ok(())
    }
}

/// The window a recording stands for, titled as the recording begins.
pub fn replay_window(folder: &Path) -> Option<SyncWindow> {
    let title = aji_sync::recording::load(folder)
        .ok()?
        .into_iter()
        .map(|entry| entry.title)
        .find(|title| aji_sync::title::parse(title).is_some())?;
    Some(SyncWindow {
        id: REPLAY.into(),
        title,
        minimised: false,
    })
}

/// Plays a recording into `updates` at `speed` times its pace, on a thread of its own.
pub fn spawn_replay(
    folder: PathBuf,
    speed: f64,
    updates: mpsc::Sender<Update>,
) -> (OnStop, Arc<dyn FoxWindow>) {
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::clone(&stop);
    std::thread::spawn(move || {
        let Ok(replay) = Replay::open(&folder) else {
            return;
        };
        let pause = Duration::from_secs_f64(TICK_MS as f64 / 1000.0 / speed.max(0.01));
        let mut tracker = Tracker::new();
        for sample in replay.samples() {
            if stopped.load(Ordering::Acquire) {
                return;
            }
            if let Some(tracked) = tracker.push(sample) {
                let Some(update) = update_of(&tracked) else {
                    return;
                };
                if updates.blocking_send(update).is_err() {
                    return;
                }
            }
            std::thread::sleep(pause);
        }
        // The recording ends as a window closes.
    });
    let on_stop: OnStop = Box::new(move || stop.store(true, Ordering::Release));
    (on_stop, Arc::new(Replayed))
}

#[cfg(windows)]
mod window {
    use super::*;
    use aji_sync::windows::{FOX, GameWindow, find};

    struct Shown(GameWindow);

    impl FoxWindow for Shown {
        fn keep_behind(&self) -> Result<(), String> {
            self.0.keep_behind()
        }
    }

    pub fn windows() -> Vec<SyncWindow> {
        find(&FOX)
            .into_iter()
            .map(|w| SyncWindow {
                id: w.id(),
                title: w.title(),
                minimised: w.state() == aji_sync::recording::WindowState::Minimised,
            })
            .collect()
    }

    /// Follows the Fox window `id` into `updates`. While `keep_behind` holds, a minimised Fox is
    /// put back behind the other windows once each time it is minimised.
    pub fn spawn(
        id: &str,
        keep_behind: Arc<AtomicBool>,
        updates: mpsc::Sender<Update>,
    ) -> Option<(OnStop, Arc<dyn FoxWindow>)> {
        let window = find(&FOX).into_iter().find(|w| w.id() == id)?;
        let mut kept = false;
        let live = aji_sync::live::spawn(window, move |tracked| {
            let minimised = matches!(tracked.state, TrackState::Minimised { .. });
            if minimised && keep_behind.load(Ordering::Acquire) && !kept {
                kept = window.keep_behind().is_ok();
            } else if !minimised {
                kept = false;
            }
            match update_of(&tracked) {
                Some(update) => updates.blocking_send(update).is_ok(),
                None => false,
            }
        });
        let on_stop: OnStop = Box::new(move || live.stop());
        Some((on_stop, Arc::new(Shown(window))))
    }
}

/// The Fox windows this machine can sync, and the replayed one when the settings name it.
pub fn windows(replay: Option<&Path>) -> Vec<SyncWindow> {
    #[cfg(windows)]
    let mut found = window::windows();
    #[cfg(not(windows))]
    let mut found = Vec::new();
    if let Some(window) = replay.and_then(replay_window) {
        found.insert(0, window);
    }
    found
}

/// Starts the source for window `id`: the recording for [`REPLAY`], else a Fox window.
pub fn spawn(
    id: &str,
    replay: Option<(PathBuf, f64)>,
    keep_behind: Arc<AtomicBool>,
    updates: mpsc::Sender<Update>,
) -> Option<(OnStop, Arc<dyn FoxWindow>)> {
    if id == REPLAY {
        let (folder, speed) = replay?;
        return Some(spawn_replay(folder, speed, updates));
    }
    #[cfg(windows)]
    {
        window::spawn(id, keep_behind, updates)
    }
    #[cfg(not(windows))]
    {
        let _ = (keep_behind, updates);
        None
    }
}

#[cfg(test)]
mod tests {
    use aji_core::game::{AnalysisRules, SourceLine};
    use aji_core::{BoardSize, Color, Point};

    use super::*;
    use crate::game::GameSession;

    #[test]
    fn a_synced_root_reads_back_as_the_same_start() {
        let start = SourceStart {
            size: BoardSize::NINETEEN,
            setup: vec![
                (Color::Black, Point { x: 15, y: 3 }),
                (Color::White, Point { x: 3, y: 15 }),
                (Color::Black, Point { x: 15, y: 15 }),
            ],
            to_play: Some(Color::White),
        };
        let sgf = start_sgf(&start, Some("Synced from Fox"));
        let session = GameSession::open("fox.sgf", sgf.as_bytes(), AnalysisRules::Chinese).unwrap();
        let tree = aji_core::sgf::parse_sgf(&sgf).unwrap().games.remove(0);
        let read = SourceLine::from_sgf(&tree).unwrap();
        let mut sorted = start.setup.clone();
        sorted.sort_by_key(|&(_, p)| (p.y, p.x));
        assert_eq!(read.start.setup, sorted);
        assert_eq!(read.start.to_play, Some(Color::White));
        assert!(read.steps.is_empty());
        assert_eq!(session.snapshot().comment, Some("Synced from Fox".into()));
    }

    #[test]
    fn the_trackers_states_become_follow_states() {
        let tracked = |state| Tracked {
            line: None,
            state,
            room: None,
            number: None,
            title: "t".into(),
        };
        let status = |state| update_of(&tracked(state)).map(|u| (u.status, u.waiting, u.result));
        assert_eq!(
            status(TrackState::Following),
            Some((FollowStatus::Live, 0, None))
        );
        assert_eq!(
            status(TrackState::Minimised { waiting: 4 }),
            Some((FollowStatus::Minimised, 4, None))
        );
        assert_eq!(
            status(TrackState::Unreadable),
            Some((FollowStatus::Unreadable, 0, None))
        );
        assert_eq!(
            status(TrackState::NewGame {
                room: "2号".into()
            }),
            Some((FollowStatus::NewGame, 0, None))
        );
        assert_eq!(
            status(TrackState::Over {
                result: Some("W+R".into())
            }),
            Some((FollowStatus::Finished, 0, Some("W+R".into())))
        );
        assert_eq!(status(TrackState::Gone), None);
    }
}
