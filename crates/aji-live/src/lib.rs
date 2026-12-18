//! Live professional games, read-only.
//!
//! Aji follows professional games that a third party relays, and it only ever reads: no move is
//! placed, nothing is sent beyond the request that asks for a game (plan 2026-12-04 section 1).
//! Every source here is unofficial, so each one lives in its own module and can be turned off on
//! its own (charter risk R5).
//!
//! The interface never fetches from a source itself: the backend does, and the interface gets
//! games through `rpc` and events, so a phone in Phase 3 follows the same game (charter 6.1). This
//! crate is that backend side, and it knows nothing about Tauri.
//!
//! # Yike
//!
//! [Yike](https://home.yikeweiqi.com/) relays domestic and international tournaments with an
//! operator in each room. Following a room needs no credentials. Listing the rooms does: the
//! endpoint is signed, and the key and client `version` the signing needs are the ones Yike's own
//! web client carries. Aji reads both from the client's public bundle the first time it lists
//! rooms, keeps them for the session ([`Credentials`]) and asks the user for nothing; see
//! decision L1 in the plan and
//! `docs/superpowers/specs/2026-12-04-live-games-list-design.md` for the shape of this code.
//!
//! A rejected key or an out-of-date client is reported rather than retried forever: the source
//! rereads the bundle once, then gives up.
//!
//! # History
//!
//! Older broadcasts come from the same live list, one page at a time. Yike's public player archive
//! is read by name (`PlayerHit`), by player (`HistoryPage`) and one game (`HistoryRecord`); it needs
//! no signature. The archive's SGF root is empty apart from `EV`, so the metadata from the JSON is
//! put into the root before the game opens.

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub mod yike;

/// Installs the crypto provider `rustls` needs before any reqwest client is built. The app already
/// installs it for the manifest client; a second install is a no-op. Tests that build a client of
/// their own call this first.
pub fn ensure_crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Where a game stands. Yike's `Status` field numbers these the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum LiveStatus {
    Upcoming,
    Live,
    Finished,
}

impl LiveStatus {
    /// Yike's `Status`: 1 upcoming, 2 live, 3 finished. Another number is a room type Aji does
    /// not know, which is left out of the list rather than guessed at.
    pub fn from_yike(raw: u8) -> Option<Self> {
        match raw {
            1 => Some(Self::Upcoming),
            2 => Some(Self::Live),
            3 => Some(Self::Finished),
            _ => None,
        }
    }
}

/// A room's id at its source. Yike's are decimal numbers, and they are opaque here: Aji never
/// walks them to find games.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoomId(String);

impl RoomId {
    /// `None` unless `id` is a decimal number of at most 10 digits, so a link Aji cannot read
    /// never becomes a request.
    pub fn new(id: impl AsRef<str>) -> Option<Self> {
        let id = id.as_ref();
        if id.is_empty() || id.len() > 10 || !id.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(Self(id.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RoomId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A player's id in Yike's player database. Decimal, at most ten digits: the hex ids that some
/// player pages use are rejected by the game-list endpoint, so they are not accepted here.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlayerId(String);

impl PlayerId {
    pub fn new(id: impl AsRef<str>) -> Option<Self> {
        let id = id.as_ref();
        if id.is_empty() || id.len() > 10 || !id.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(Self(id.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PlayerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A game's id in Yike's player archive. Decimal, at most ten digits, opaque like a room id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GameId(String);

impl GameId {
    pub fn new(id: impl AsRef<str>) -> Option<Self> {
        let id = id.as_ref();
        if id.is_empty() || id.len() > 10 || !id.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(Self(id.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GameId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A player the name search matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerHit {
    pub name: String,
    pub pid: PlayerId,
}

/// One game in a player's history, as the archive lists it: the metadata but no moves.
#[derive(Debug, Clone, PartialEq)]
pub struct HistorySummary {
    pub game: GameId,
    pub event: String,
    pub date: String,
    pub black: String,
    pub white: String,
    /// The source's Chinese rank, e.g. `九段`; empty when it names none.
    pub black_rank: String,
    pub white_rank: String,
    pub komi: Option<f64>,
    pub result: Option<String>,
}

/// One page of a player's history.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryPage {
    pub total: u32,
    pub games: Vec<HistorySummary>,
}

/// A game from the player archive: its whole SGF plus the metadata the SGF's root leaves out.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryRecord {
    pub game: GameId,
    pub sgf: String,
    pub event: String,
    pub date: String,
    pub black: String,
    pub white: String,
    pub komi: Option<f64>,
    pub result: Option<String>,
}

/// The identity a signed endpoint needs, as Yike's web client carries it: the two signing
/// strings and the client `version` header that belongs with them. Aji reads all three from that
/// client's public bundle and keeps them in memory for the session; they are never written to the
/// settings, and the interface never sees them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Credentials {
    pub app_key: String,
    pub app_secret: String,
    /// The bundle's `version` header. Empty means the source's own fallback.
    #[serde(default)]
    pub version: String,
}

impl Credentials {
    pub fn is_set(&self) -> bool {
        !self.app_key.trim().is_empty() && !self.app_secret.trim().is_empty()
    }
}

/// One page of a live list, and whether the source has an older page. `more` counts the rows the
/// source sent, not the Go rooms that survived the football filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivePage {
    pub rooms: Vec<LiveSummary>,
    pub more: bool,
}

/// One room as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveSummary {
    pub room: RoomId,
    pub event: String,
    pub black: String,
    pub white: String,
    /// The source's own date, `YYYY-MM-DD`.
    pub date: String,
    /// The source's own start time, usually `HH:MM`.
    pub start_time: String,
    pub moves: u32,
    pub status: LiveStatus,
    pub result: Option<String>,
    /// The source's operator for the room, when it names one.
    pub relayed_by: Option<String>,
}

/// A room's game: the SGF the source publishes, and what the source says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveRecord {
    pub room: RoomId,
    /// The record; empty for an upcoming room that has none yet.
    pub sgf: String,
    pub moves: u32,
    pub status: LiveStatus,
    pub result: Option<String>,
    pub event: String,
    pub black: String,
    pub white: String,
    /// The day the game is played, as the source writes it.
    pub date: String,
}

/// Why a source did not answer. The interface shows text looked up from the protocol's
/// [`ErrorCode`]; this is for the log and for tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveError {
    /// The source rejected the key.
    KeyRejected,
    /// The source wants a newer client than this one.
    ClientTooOld,
    /// The source answered its own error code.
    Refused { status: i64, message: String },
    /// The source answered with another HTTP status.
    Http(u16),
    /// The request failed, timed out, or the connection broke.
    Network(String),
    /// The answer was not the JSON the source documents, for example an HTML error page.
    NotJson(String),
    /// The room exists but holds no game record yet.
    Empty,
}

impl fmt::Display for LiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KeyRejected => f.write_str("the source rejected the key"),
            Self::ClientTooOld => f.write_str("the source asks for a newer client"),
            Self::Refused { status, message } => {
                write!(f, "the source refused: {status} {message}")
            }
            Self::Http(status) => write!(f, "the source answered HTTP {status}"),
            Self::Network(message) => write!(f, "the request failed: {message}"),
            Self::NotJson(message) => write!(f, "the answer is not the documented JSON: {message}"),
            Self::Empty => f.write_str("the room holds no game record"),
        }
    }
}

impl std::error::Error for LiveError {}
