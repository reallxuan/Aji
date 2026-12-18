//! Follows a Fox window on Windows: a thread looks at it five times a second, reads the board
//! and hands the tracker's view on whenever it changed. It only looks; it never sends Fox a
//! click or a key.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::read::read_board;
use crate::recording::{Method, WindowState};
use crate::replay::TICK_MS;
use crate::track::{Sample, Tracked, Tracker};
use crate::windows::{Capturer, GameWindow};

/// A running follow of one window. Dropping it stops the thread.
pub struct LiveHandle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl LiveHandle {
    /// Stops the thread and waits for it.
    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for LiveHandle {
    fn drop(&mut self) {
        self.halt();
    }
}

/// Follows `window` until `send` returns false, the window is gone, or the handle stops.
pub fn spawn(
    window: GameWindow,
    mut send: impl FnMut(Tracked) -> bool + Send + 'static,
) -> LiveHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::clone(&stop);
    let thread = std::thread::spawn(move || {
        let mut capturer = Capturer::new(window);
        let mut tracker = Tracker::new();
        let began = Instant::now();
        while !stopped.load(Ordering::Acquire) {
            let state = window.state();
            let reading = match state {
                WindowState::Normal => capturer.capture(Method::Surface).and_then(|picture| {
                    read_board(&picture)
                        .map(|(_, reading)| reading)
                        .map_err(|doubt| format!("{doubt:?}"))
                }),
                _ => Err("the window is not shown".into()),
            };
            let sample = Sample {
                at_ms: began.elapsed().as_millis() as u64,
                window: state,
                title: window.title(),
                reading,
            };
            if let Some(tracked) = tracker.push(sample)
                && !send(tracked)
            {
                return;
            }
            if state == WindowState::Gone {
                return;
            }
            std::thread::sleep(Duration::from_millis(TICK_MS));
        }
    });
    LiveHandle {
        stop,
        thread: Some(thread),
    }
}
