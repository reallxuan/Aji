//! Reads the board of a Go client's window, for Aji's read-only board sync.
//!
//! The crate only looks: it never sends a click or a key to the client (charter, anti-goals). It
//! knows nothing about Tauri, and everything except the window access itself runs on any OS. See
//! `docs/superpowers/specs/2026-12-16-board-sync-design.md`.

pub mod check;
pub mod grid;
#[cfg(windows)]
pub mod live;
pub mod picture;
pub mod read;
pub mod recording;
pub mod replay;
pub mod title;
pub mod track;
#[cfg(windows)]
pub mod windows;

pub use grid::Grid;
pub use picture::Picture;
pub use read::{Doubt, Reading, read_board};
pub use title::{FoxTitle, GameState};
