//! Messages between the UI and the engine side (charter section 6.1).
//!
//! These types are the single source of the protocol: `ts-rs` generates the TypeScript types in
//! `src/transport/generated/` from them. They cross a process or network boundary, so the only
//! file paths they carry are the engine machine's own, picked there for an own-files profile
//! (P2 M4), and errors carry a code rather than user-facing text.

use aji_core::game::{GameInfo, Illegal, Mark, Preview, Score};
use aji_core::{Color, Move, Point, PositionKey};
use aji_engine::{
    AnalysisUpdate, CacheStats, ConsoleLine, EngineState, Loss, Rejection, TrendStats,
};
use aji_live::LiveStatus;
pub use aji_manager::OsKind;
use aji_manager::hardware::HardwareReport;
use aji_manager::install::{
    ActiveSummary, DownloadSource, ImportedNetwork, JobSnapshot, LicenceInfo, ProfileSummary,
};
use aji_manager::manifest::Backend;
use aji_manager::recommend::{BackendRecommendation, EngineVersionChoice, NetworkList};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::game::{GameWarning, NavTarget, RulesState, SessionEdit};
use crate::job::{JobOptions, JobProgress};
use crate::settings::UiSettings;

/// A request from the UI. Serialised as `{"type": "<camelCase variant>", ...fields}`, with
/// camelCase field names.
#[derive(Debug, Clone, PartialEq, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum Request {
    AppInfo,
    EngineStatus,
    EngineRestart,
    EngineStop,
    AnalysisPause,
    AnalysisResume,
    /// Searches the current position past its visit limit, by one more limit.
    AnalysisContinue,
    /// The hardware report. `refresh` detects again, for example after a driver update.
    SetupDetect {
        #[serde(default)]
        refresh: bool,
    },
    SetupBackends,
    SetupVersions {
        backend: Backend,
    },
    SetupNetworks {
        engine: String,
    },
    /// The licences installing `engine` needs accepted.
    SetupLicences {
        engine: String,
    },
    /// Starts an install job. `accept_licences` are licence text hashes the user has just
    /// accepted; they are recorded in the settings first.
    SetupInstall {
        engine: String,
        network: String,
        accept_licences: Vec<String>,
        /// Measure the thread count with KataGo's benchmark. Settings asks for it; the wizard
        /// installs with the backend's default.
        #[serde(default)]
        benchmark: bool,
    },
    SetupCancel,
    /// The running install job, or the last one.
    SetupStatus,
    SetupSetDownloadSource {
        source: DownloadSource,
    },
    /// Asks the user for a network file and imports it.
    SetupImportNetwork,
    /// The active engine set and the size of everything it does not use.
    SetupInstalled,
    /// Deletes everything the active set does not use.
    SetupRemoveUnused,
    /// Asks the user for a file on the engine machine.
    SetupPickFile {
        purpose: PickPurpose,
    },
    /// The engine profiles (P2 M4 design 6.1).
    EngineProfiles,
    /// Stops a whole-game job, makes the profile current and runs it.
    EngineProfileSwitch {
        id: String,
    },
    /// Names a profile; an empty name goes back to the default.
    EngineProfileRename {
        id: String,
        name: String,
    },
    /// Takes a profile off the list. Its files stay until `setupRemoveUnused`.
    EngineProfileRemove {
        id: String,
    },
    /// Checks one's own KataGo files, adds them as the current profile and runs it. The paths
    /// are the engine machine's, as `setupPickFile` gave them.
    EngineProfileAddOwn {
        katago: String,
        model: String,
        config: String,
        #[serde(default)]
        #[ts(optional)]
        name: Option<String>,
    },
    /// A console opened (`true`) or closed. KataGo's protocol lines are kept only while one is
    /// open.
    EngineConsoleOpen {
        open: bool,
    },
    /// The console's kept lines after the line `after` (0 for all).
    EngineConsoleLines {
        #[ts(type = "number")]
        after: u64,
    },
    /// A query typed into the console.
    EngineConsoleSend {
        query: String,
    },
    SettingsGet,
    /// Replaces the interface preferences.
    SettingsSet {
        settings: UiSettings,
    },
    /// Replaces the game with an empty board of `size` lines and the default rules.
    GameNew {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        expected_revision: Option<u64>,
        size: u8,
    },
    /// Opens a file's first game. `bytes` is the file, base64-encoded.
    GameOpen {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        expected_revision: Option<u64>,
        name: String,
        bytes: String,
        #[serde(default)]
        at_end: bool,
    },
    GameNavigate {
        to: NavTarget,
    },
    /// The board after `moves` from the current node, colours alternating from the player to
    /// move. Changes nothing.
    GamePreview {
        moves: Vec<Move>,
    },
    GameEdit {
        edit: SessionEdit,
    },
    GameUndo,
    GameRedo,
    GameTree,
    GameSaved {
        #[ts(type = "number")]
        edit_id: u64,
        #[ts(type = "number")]
        game_revision: u64,
        utf8: bool,
    },
    GameSnapshot,
    GameExport {
        options: ExportOptions,
    },
    /// The cached result of every selected-line node, for the trend graph.
    GameTrend,
    /// Analyses the selected line or all kept branches, replacing a running job.
    JobStart {
        options: JobOptions,
    },
    JobStop,
    /// Forgets results; `game` and `all` stop a running job.
    CacheClear {
        scope: CacheScope,
    },
    CacheStats,
    /// The current position's score: KataGo's estimate, or the final count with `dead` removed.
    GameScore {
        mode: ScoreMode,
    },
    /// One page of the live rooms the sources list now. A source reads its own signing key, so
    /// there is nothing to configure (plan 2026-12-04, decision L1).
    LiveList {
        /// 1-based; a higher page is older. Missing means the newest page.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        page: Option<u32>,
    },
    /// Searches Yike's public player database by name. The endpoint matches prefixes, so the
    /// answer can hold several players.
    LiveSearchPlayers {
        name: String,
    },
    /// One offset-addressed page of a player's archived games.
    LivePlayerGames {
        pid: String,
        start: u32,
    },
    /// Replaces the game with a live room's record. `id` is a room id or a link from the source's
    /// web client.
    LiveOpen {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        expected_revision: Option<u64>,
        id: String,
        /// The line the interface adds to the root comment: the source's name and the room's
        /// link, in the interface's language.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        note: Option<String>,
    },
    /// Stops following the source and keeps the game. Also closes the line of a follow that
    /// ended.
    FollowStop,
    /// Whether the interface is visible, which sets how often a followed source is fetched.
    FollowVisible {
        visible: bool,
    },
    /// The follow's state, for a client that reloads.
    FollowState,
    /// The Fox windows that can be synced.
    SyncWindows,
    /// Opens the game in Fox window `window` and follows it. `note` goes into the root comment.
    SyncStart {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        expected_revision: Option<u64>,
        window: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        note: Option<String>,
    },
    /// Keeps the followed Fox window behind the other windows, where it can still be read;
    /// `always` does so from now on whenever Fox is minimised.
    SyncKeepBehind {
        always: bool,
    },
    /// Opens the new game the followed Fox window shows, after a `newGame` state.
    SyncReopen {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        expected_revision: Option<u64>,
    },
    /// Replaces the game with one archived game from a player's history.
    LiveHistoryOpen {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        expected_revision: Option<u64>,
        gid: String,
    },
}

/// The file `setupPickFile` asks for, which decides the dialog's filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PickPurpose {
    Katago,
    Model,
    Config,
}

/// Which results `cacheClear` forgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CacheScope {
    /// The current position's.
    Position,
    /// All kept positions in the record.
    Game,
    /// Every result, for every engine.
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum ScoreMode {
    /// From the current position's ownership.
    Estimate,
    /// The stones the user marked dead removed, regions flood-filled.
    Final { dead: Vec<Point> },
}

/// A score, with the stones the ownership suggests are dead (empty without ownership).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ScoreView {
    #[serde(flatten)]
    #[ts(flatten)]
    pub score: Score,
    pub suggested_dead: Vec<Point>,
}

/// The answer to a [`Request`], tagged the same way.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum Response {
    AppInfo(AppInfo),
    EngineStatus {
        engine: EngineState,
        /// The position the engine is analysing; `null` when it has none (an illegal position).
        position: Option<PositionKey>,
        /// The latest analysis of that position, if any has arrived.
        analysis: Option<AnalysisUpdate>,
        /// KataGo refused that position.
        rejected: Option<Rejection>,
        /// What the engine runs, for the engine card; `null` with no engine.
        running: Option<RunningEngine>,
    },
    SetupDetect {
        hardware: HardwareReport,
    },
    SetupBackends {
        recommendation: BackendRecommendation,
    },
    SetupVersions {
        versions: Vec<EngineVersionChoice>,
    },
    SetupNetworks {
        networks: NetworkList,
    },
    SetupLicences {
        licences: Vec<LicenceInfo>,
        /// The hashes among `licences` that were accepted before.
        accepted: Vec<String>,
    },
    SetupStatus {
        job: Option<JobSnapshot>,
    },
    SetupImportNetwork {
        /// `None` when the user cancelled the file dialog.
        network: Option<ImportedNetwork>,
    },
    SetupInstalled {
        active: Option<ActiveSummary>,
        #[ts(type = "number")]
        unused_bytes: u64,
    },
    SetupRemoved {
        #[ts(type = "number")]
        freed_bytes: u64,
    },
    Settings {
        settings: UiSettings,
    },
    /// The game after a `game*` request. `warnings` are what opening the file reported; only
    /// `gameOpen` and `gameSnapshot` carry them.
    Game {
        /// Boxed: a snapshot is far larger than any other reply.
        snapshot: Box<GameSnapshot>,
        warnings: Vec<GameWarning>,
    },
    GameTree(GameTree),
    GamePreview {
        preview: Preview,
    },
    GameExport {
        name: String,
        text: Option<String>,
        bytes: Option<String>,
        fell_back: bool,
        #[ts(type = "number")]
        edit_id: u64,
        #[ts(type = "number")]
        game_revision: u64,
    },
    Trend {
        /// The session revision the line was read at; `trendNodes` with another are stale.
        #[ts(type = "number")]
        revision: u64,
        nodes: Vec<TrendNode>,
    },
    CacheStats(CacheStats),
    Score(ScoreView),
    EngineProfiles {
        profiles: Vec<ProfileSummary>,
        /// `devEngine` in `settings.json` decides what runs, so no profile can be switched to.
        dev_override: bool,
    },
    SetupPickFile {
        /// `None` when the user cancelled the file dialog.
        path: Option<String>,
    },
    EngineConsoleLines {
        lines: Vec<ConsoleLine>,
    },
    EngineConsoleSent {
        /// The id KataGo's replies to the query carry.
        id: String,
    },
    LiveList {
        games: Vec<LiveGame>,
        /// Whether the source has an older page for this list.
        more: bool,
    },
    LivePlayers {
        players: Vec<LivePlayer>,
    },
    LiveHistory {
        /// The whole archive, not just this page.
        total: u32,
        games: Vec<LiveHistoryGame>,
        /// Whether the archive has more games after this page.
        more: bool,
    },
    FollowState {
        state: Option<FollowState>,
    },
    SyncWindows {
        windows: Vec<SyncWindow>,
    },
    Ok,
}

/// A Fox window with a game in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SyncWindow {
    /// What `syncStart` takes.
    pub id: String,
    /// The window's title, as Fox writes it.
    pub title: String,
    pub minimised: bool,
}

/// One live room as the list shows it. Colours come from the source's list; the record it opens
/// decides them for the board, which sometimes disagrees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LiveGame {
    /// The room's id at its source, as [`Request::LiveOpen`] takes it.
    pub id: String,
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
    /// The room in a browser, for "open at the source".
    pub link: String,
}

/// One player the name search matched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LivePlayer {
    pub name: String,
    /// The player's id in the source's database, as [`Request::LivePlayerGames`] takes it.
    pub pid: String,
}

/// One game in a player's archived history, as the source lists it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LiveHistoryGame {
    /// The game's id at its source, as [`Request::LiveHistoryOpen`] takes it.
    pub id: String,
    pub event: String,
    /// The source's own date, `YYYY-MM-DD`.
    pub date: String,
    pub black: String,
    pub white: String,
    /// The source's own rank, e.g. `九段`; empty when it names none.
    pub black_rank: String,
    pub white_rank: String,
    pub komi: Option<f64>,
    pub result: Option<String>,
}

/// One selected-line node in the trend graph (design 5.3). Several nodes can share a move number:
/// setup and comment-only nodes carry no move.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrendNode {
    pub node: u32,
    pub key: Option<PositionKey>,
    pub move_number: u32,
    /// Who played the node's move; `null` on a node without one.
    pub mover: Option<Color>,
    #[serde(rename = "move")]
    #[ts(rename = "move")]
    pub mv: Option<Move>,
    /// The engine's cached result for the node's position; `null` when it has none.
    pub stats: Option<TrendStats>,
    /// The node's move's loss (design 5.1); `null` without a move or results.
    pub loss: Option<Loss>,
    // The replayed side to move; absent where no engine position exists.
    pub to_play: Option<Color>,
    // A visible scratch node, excluded from whole-game jobs.
    pub tryout: bool,
}

/// A trend node whose result changed, by its index on the selected line.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrendNodeUpdate {
    pub line_index: u32,
    pub stats: Option<TrendStats>,
    pub loss: Option<Loss>,
}

/// The engine files' names, as the engine card shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RunningEngine {
    /// `null` for a development engine.
    pub backend: Option<Backend>,
    pub network_name: String,
    /// The current profile's name; `null` for a development engine.
    pub profile: Option<String>,
}

/// Why every node in the selected trend is being published again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TrendChange {
    /// Another line of the same game, including edits to that line.
    LineChanged,
    /// A replacement game, effective rules change, or cleared analysis.
    Reset,
}

/// A message the engine side pushes to the UI without being asked, tagged the same way.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum AppEvent {
    EngineState {
        engine: EngineState,
    },
    AnalysisUpdate {
        analysis: AnalysisUpdate,
    },
    /// KataGo refused the current position.
    AnalysisRejected {
        rejection: Rejection,
    },
    /// The install job changed.
    SetupProgress {
        job: JobSnapshot,
    },
    /// The interface preferences changed, here or in another client.
    SettingsChanged {
        settings: UiSettings,
    },
    /// The game changed, here or in another client.
    GameSnapshot {
        snapshot: Box<GameSnapshot>,
    },
    GameTree {
        tree: GameTree,
    },
    /// The full trend for the selected line.
    GameTrend {
        reason: TrendChange,
        #[ts(type = "number")]
        revision: u64,
        nodes: Vec<TrendNode>,
    },
    /// Some nodes of the trend's line got results: the line read at `revision`.
    TrendNodes {
        #[ts(type = "number")]
        revision: u64,
        nodes: Vec<TrendNodeUpdate>,
    },
    JobProgress {
        progress: JobProgress,
    },
    /// The results cache changed size or fell back to memory.
    CacheStatus {
        status: CacheStats,
    },
    /// New console lines, batched.
    EngineConsoleLines {
        lines: Vec<ConsoleLine>,
    },
    /// The follow changed: started, fetched, failed, ended or stopped (`null`).
    FollowState {
        state: Option<FollowState>,
    },
}

/// Where a followed game comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FollowSource {
    Yike,
    /// The board of a Fox window, read from the screen (board sync design).
    Fox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FollowStatus {
    Upcoming,
    Live,
    /// The last fetch failed; `error` says why. Fetching goes on with a longer wait.
    Failing,
    /// The source ended the game. The follow stopped.
    Finished,
    /// The source now shows another game (another size or start). The follow stopped.
    OtherGame,
    /// Fox is minimised; `waiting` moves have been played since. Nothing is read meanwhile.
    Minimised,
    /// Fox's board cannot be read (covered inside Fox, or cut off); the last good move stays.
    Unreadable,
    /// Fox now shows another game. The follow pauses and keeps this game; `syncReopen` opens
    /// the new one.
    NewGame,
}

/// What is followed and how it goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FollowState {
    pub source: FollowSource,
    pub room: String,
    pub link: String,
    pub status: FollowStatus,
    /// Moves the source has given so far.
    pub moves: u32,
    pub result: Option<String>,
    /// Unix milliseconds of the last good fetch.
    #[ts(type = "number | null")]
    pub last_fetch_ms: Option<u64>,
    /// Unix milliseconds of the next fetch; `null` once the follow ended.
    #[ts(type = "number | null")]
    pub next_fetch_ms: Option<u64>,
    pub error: Option<ErrorCode>,
    /// Moves the source counts past the game, while Fox is minimised.
    pub waiting: u32,
    /// The Fox window's title, as Fox writes it.
    pub title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ExportScope {
    #[default]
    Game,
    Branch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExportOptions {
    pub scope: ExportScope,
    pub clean: bool,
    pub in_place: bool,
}

/// Attached nodes in depth-first preorder. Sibling order is record order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct GameTree {
    #[ts(type = "number")]
    pub revision: u64,
    pub nodes: Vec<TreeNode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct TreeNode {
    pub id: u32,
    pub parent: Option<u32>,
    pub color: Option<Color>,
    pub mv: Option<Move>,
    /// Comment (1), try-out (2), no move (4), illegal (8), a move from the followed source
    /// (16), the first move of a branch the source corrected or took back (32).
    pub flags: u8,
}

impl TreeNode {
    pub const COMMENT: u8 = 1;
    pub const TRYOUT: u8 = 2;
    pub const NO_MOVE: u8 = 4;
    pub const ILLEGAL: u8 = 8;
    pub const SOURCE: u8 = 16;
    pub const CORRECTED: u8 = 32;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct MarkAt {
    pub point: Point,
    pub mark: Mark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Continuation {
    pub node: u32,
    pub mv: Option<Move>,
    pub tryout: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Placed {
    pub point: Point,
    pub node: u32,
    pub number: u32,
    pub branch_number: Option<u32>,
}

/// Everything the UI shows about the open game at its current node (design 5.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GameSnapshot {
    /// Increases on every change; a client ignores a snapshot older than the one it has.
    #[ts(type = "number")]
    pub revision: u64,
    pub node: u32,
    #[ts(type = "number")]
    pub line_revision: u64,
    #[ts(type = "number")]
    pub tree_revision: u64,
    pub comment: Option<String>,
    pub marks: Vec<MarkAt>,
    pub continuations: Vec<Continuation>,
    pub tryout: Option<u32>,
    pub changed: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub save_as_first: bool,
    pub placed: Vec<Placed>,
    /// The file name without `.sgf`; `null` for a new game. The UI composes the title.
    pub name: Option<String>,
    pub info: GameInfo,
    pub rules: RulesState,
    pub size: u8,
    /// Every point, row by row (`y * size + x`).
    pub stones: Vec<Option<Color>>,
    pub last_move: Option<Move>,
    pub next_color: Color,
    pub move_number: u32,
    /// The current node's index in the selected line: its slot in the trend graph.
    pub line_index: u32,
    /// The move actually played next in the record; `null` at the end, or when a node in
    /// between changes the board without a move.
    pub next_move: Option<Move>,
    /// The move number at the end of the selected line.
    pub line_length: u32,
    pub at_start: bool,
    pub at_end: bool,
    /// The current node's move breaks the rules; KataGo does not analyse it.
    pub illegal: Option<Illegal>,
    /// Stones captured by Black, then by White.
    pub captures: [u32; 2],
    /// The position KataGo analyses; `null` on an illegal node.
    pub position_key: Option<PositionKey>,
    /// The game holds a move or a setup stone, so it can be saved.
    pub has_moves: bool,
    /// The last move from the followed source (the root while it has none); `null` when the
    /// game is not followed.
    pub source_tip: Option<u32>,
    /// Source moves that arrived while the owner was away from the source tip.
    pub unseen: u32,
    // Revision at which this game replaced the previous one (node IDs are local to a game).
    #[ts(type = "number")]
    pub game_revision: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppInfo {
    pub version: String,
    pub os: OsKind,
    pub arch: String,
    /// This machine can sync a Fox window: Windows, or a recording named in the settings.
    pub board_sync: bool,
}

/// A failed request. The UI shows text looked up from `code`; `message` is for logs only.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ProtocolError {
    pub code: ErrorCode,
    pub message: String,
    /// An unsupported size (such as `19x13`), the camelCase illegal move reason, or how many
    /// later moves an edit would make illegal.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ErrorCode {
    Internal,
    EngineNotConfigured,
    EngineNotRunning,
    SetupUnknownEngine,
    /// An install job is already running.
    SetupBusy,
    SetupUnknownNetwork,
    /// The chosen file is not a gzip file, so not a KataGo network.
    SetupImportFailed,
    SetupInvalidSource,
    /// An install job has the engine for its benchmark and test query.
    EngineBusy,
    /// A position with a point off the board.
    InvalidPosition,
    /// No game starts anywhere in the file.
    SgfNotAGame,
    /// The file records a game other than Go.
    SgfNotGo,
    /// The board is not square, or not 5 to 19 lines; `detail` is the size.
    SgfUnsupportedSize,
    /// The file is over 20 MB.
    SgfTooLarge,
    /// The game holds nothing to save.
    GameEmpty,
    GameIllegalMove,
    GameEndTryoutFirst,
    GameNoSuchNode,
    GameChanged,
    /// Moving the last move would make later moves illegal; `detail` is how many.
    GameLaterMovesIllegal,
    /// The edit would change a move from the followed source.
    GameSourceMove,
    FileReadFailed,
    FileWriteFailed,
    /// The file's name does not end in `.sgf`.
    FileNotSgf,
    /// A recent file that no longer exists.
    FileMissing,
    /// The position has no ownership yet to estimate a score from.
    ScoreUnavailable,
    /// The current profile cannot be removed.
    EngineProfileCurrent,
    EngineNoSuchProfile,
    /// `devEngine` in `settings.json` decides what runs.
    EngineDevOverride,
    /// An own-files profile's check failed; `detail` is `<file>:<problem>`, such as
    /// `model:missing`.
    EngineOwnFile,
    /// The console refused a query; `detail` is why (`notJson`, `search`, `terminateAll`,
    /// `terminateOther`).
    EngineConsoleRefused,
    /// A live source rejected the key it read from the source's own web client.
    LiveKeyRejected,
    /// A live source did not answer, or answered something Aji does not read.
    LiveUnavailable,
    /// The game holds no record yet, or its id is not one (an upcoming room, a football one).
    LiveNoGame,
    /// The source's player database does not know the id the query names.
    LiveNoPlayer,
    /// Board sync is turned off in the settings.
    SyncOff,
    /// The Fox window is not there any more.
    SyncNoWindow,
    /// The Fox window's board could not be read in time.
    SyncUnreadable,
    /// The Fox window is minimised, so its board cannot be read.
    SyncMinimised,
    /// The board shows no last move, so whose turn it is waits for the next move.
    SyncWaiting,
}

#[cfg(test)]
mod tests {
    use super::*;
    use aji_core::game::AnalysisRules;
    use serde_json::json;

    #[test]
    fn api_shapes_match_the_protocol() {
        use crate::game::GameSession;
        let mut s = GameSession::new(9, AnalysisRules::Chinese).unwrap();
        s.replace(
            GameSession::open(
                "shape.sgf",
                b"(;SZ[9];B[bb]C[hi]TR[bc](;W[])(;W[bb]))",
                AnalysisRules::Chinese,
            )
            .unwrap(),
        );
        s.navigate(NavTarget::Next);
        let at = serde_json::to_value(s.snapshot()).unwrap();
        for (key, expected) in json!({
            "node":1,"lineIndex":1,"lineLength":2,"lineRevision":1,"treeRevision":1,
            "comment":"hi","marks":[{"point":{"x":1,"y":2},"mark":{"kind":"triangle"}}],
            "continuations":[{"node":2,"mv":{"type":"pass"},"tryout":false},
                             {"node":3,"mv":{"type":"play","x":1,"y":1},"tryout":false}],
            "tryout":null,"changed":false,"canUndo":false,"canRedo":false,"saveAsFirst":false,
            "placed":[{"point":{"x":1,"y":1},"node":1,"number":1,"branchNumber":null}]
        })
        .as_object()
        .unwrap()
        {
            assert_eq!(at.get(key), Some(expected), "{key}");
        }
        assert!(at.get("mainLineLength").is_none());
        let tree = serde_json::to_value(Response::GameTree(s.tree())).unwrap();
        assert_eq!(
            tree,
            json!({"type":"gameTree","revision":1,"nodes":[
                {"id":0,"parent":null,"color":null,"mv":null,"flags":4},
                {"id":1,"parent":0,"color":"black","mv":{"type":"play","x":1,"y":1},"flags":1},
                {"id":2,"parent":1,"color":"white","mv":{"type":"pass"},"flags":0},
                {"id":3,"parent":1,"color":"white","mv":{"type":"play","x":1,"y":1},"flags":8}
            ]})
        );

        assert_eq!(
            serde_json::to_value(AppEvent::GameTree { tree: s.tree() }).unwrap(),
            json!({"type":"gameTree", "tree":{"revision":1, "nodes":tree["nodes"]}})
        );
        for (request, expected) in [
            (
                json!({"type":"gameEdit","edit":{"kind":"pass"}}),
                Request::GameEdit {
                    edit: SessionEdit::Pass,
                },
            ),
            (json!({"type":"gameUndo"}), Request::GameUndo),
            (json!({"type":"gameRedo"}), Request::GameRedo),
            (json!({"type":"gameTree"}), Request::GameTree),
            (
                json!({"type":"gameSaved","editId":2,"gameRevision":0,"utf8":true}),
                Request::GameSaved {
                    edit_id: 2,
                    game_revision: 0,
                    utf8: true,
                },
            ),
            (
                json!({"type":"gameExport","options":{"scope":"branch","clean":true,"inPlace":false}}),
                Request::GameExport {
                    options: ExportOptions {
                        scope: ExportScope::Branch,
                        clean: true,
                        in_place: false,
                    },
                },
            ),
            (
                json!({"type":"gameOpen","name":"a","bytes":"","atEnd":true}),
                Request::GameOpen {
                    expected_revision: None,
                    name: "a".into(),
                    bytes: String::new(),
                    at_end: true,
                },
            ),
        ] {
            assert_eq!(
                serde_json::from_value::<Request>(request).unwrap(),
                expected
            );
        }
        assert!(
            serde_json::from_value::<Request>(json!({"type":"gameSetRules","rules":null})).is_err()
        );
    }

    #[test]
    fn request_json_shape() {
        assert_eq!(
            serde_json::from_value::<Request>(json!({"type": "appInfo"})).unwrap(),
            Request::AppInfo
        );
        assert!(serde_json::from_value::<Request>(json!({"type": "nope"})).is_err());
    }

    #[test]
    fn response_json_shape() {
        let r = Response::AppInfo(AppInfo {
            version: "0.1.0".into(),
            os: OsKind::Macos,
            arch: "aarch64".into(),
            board_sync: false,
        });
        assert_eq!(
            serde_json::to_value(r).unwrap(),
            json!({"type": "appInfo", "version": "0.1.0", "os": "macos", "arch": "aarch64",
                   "boardSync": false})
        );
    }

    #[test]
    fn engine_request_json_shapes() {
        for (name, request) in [
            ("engineStatus", Request::EngineStatus),
            ("engineRestart", Request::EngineRestart),
            ("engineStop", Request::EngineStop),
            ("analysisPause", Request::AnalysisPause),
            ("analysisResume", Request::AnalysisResume),
            ("analysisContinue", Request::AnalysisContinue),
            ("gameTrend", Request::GameTrend),
        ] {
            assert_eq!(
                serde_json::from_value::<Request>(json!({"type": name})).unwrap(),
                request
            );
        }
    }

    #[test]
    fn engine_status_json_shape() {
        assert_eq!(
            serde_json::to_value(Response::EngineStatus {
                engine: EngineState::NotConfigured,
                position: Some(aji_core::PositionKey(0x4d32_5c64_abd3_78a1)),
                analysis: None,
                rejected: None,
                running: None,
            })
            .unwrap(),
            json!({"type": "engineStatus", "engine": {"state": "notConfigured"},
                   "position": "4d325c64abd378a1", "analysis": null,
                   "rejected": null, "running": null})
        );
    }

    #[test]
    fn job_request_json_shapes() {
        use crate::job::{BoostOptions, JobOptions, JobRange, JobSide};
        let options = JobOptions {
            scope: crate::job::JobScope::Line,
            range: JobRange::Moves { from: 3, to: 40 },
            side: JobSide::Black,
            visits: 500,
            boost: BoostOptions {
                on: true,
                threshold: 10.0,
                visits: 3000,
            },
        };
        for (value, request) in [
            (
                json!({"type": "jobStart", "options": {
                    "range": {"kind": "moves", "from": 3, "to": 40}, "side": "black",
                    "visits": 500, "boost": {"on": true, "threshold": 10.0, "visits": 3000}}}),
                Request::JobStart { options },
            ),
            (json!({"type": "jobStop"}), Request::JobStop),
            (
                json!({"type": "cacheClear", "scope": "game"}),
                Request::CacheClear {
                    scope: CacheScope::Game,
                },
            ),
            (json!({"type": "cacheStats"}), Request::CacheStats),
            (
                json!({"type": "gameScore", "mode": {"kind": "estimate"}}),
                Request::GameScore {
                    mode: ScoreMode::Estimate,
                },
            ),
            (
                json!({"type": "gameScore", "mode": {"kind": "final", "dead": [{"x": 3, "y": 4}]}}),
                Request::GameScore {
                    mode: ScoreMode::Final {
                        dead: vec![aji_core::Point { x: 3, y: 4 }],
                    },
                },
            ),
        ] {
            assert_eq!(serde_json::from_value::<Request>(value).unwrap(), request);
        }
        assert_eq!(
            serde_json::from_value::<Request>(json!({"type": "jobStart", "options": {
                "range": {"kind": "whole"}, "side": "both", "visits": 500,
                "boost": {"on": false, "threshold": 10.0, "visits": 3000}}}))
            .unwrap(),
            Request::JobStart {
                options: JobOptions {
                    boost: BoostOptions {
                        on: false,
                        ..JobOptions::default().boost
                    },
                    ..JobOptions::default()
                }
            }
        );
    }

    #[test]
    fn job_and_cache_event_json_shapes() {
        use crate::job::{JobProgress, JobState};
        let stats = aji_engine::CacheStats {
            used_bytes: 10,
            cap_bytes: 20,
            persistent: true,
            reason: None,
        };
        assert_eq!(
            serde_json::to_value(Response::CacheStats(stats.clone())).unwrap(),
            json!({"type": "cacheStats", "usedBytes": 10, "capBytes": 20,
                   "persistent": true, "reason": null})
        );
        assert_eq!(
            serde_json::to_value(AppEvent::CacheStatus { status: stats }).unwrap()["type"],
            json!("cacheStatus")
        );
        let progress = JobProgress {
            state: JobState::Boosting,
            done: 9,
            total: 9,
            boost_done: 1,
            boost_total: 2,
            working: Some(PositionKey(4)),
            queued: vec![PositionKey(5)],
            eta_seconds: Some(12),
        };
        assert_eq!(
            serde_json::to_value(AppEvent::JobProgress { progress }).unwrap(),
            json!({"type": "jobProgress", "progress": {"state": "boosting", "done": 9,
                   "total": 9, "boostDone": 1, "boostTotal": 2, "working": "0000000000000004",
                   "queued": ["0000000000000005"], "etaSeconds": 12}})
        );
        assert_eq!(
            serde_json::to_value(AppEvent::TrendNodes {
                revision: 7,
                nodes: vec![TrendNodeUpdate {
                    line_index: 3,
                    stats: None,
                    loss: Some(aji_engine::Loss {
                        winrate: 12.5,
                        score: 3.0
                    }),
                }],
            })
            .unwrap(),
            json!({"type": "trendNodes", "revision": 7, "nodes": [{"lineIndex": 3,
                   "stats": null, "loss": {"winrate": 12.5, "score": 3.0}}]})
        );
    }

    #[test]
    fn score_response_json_shape() {
        let board = aji_core::game::Board::new(aji_core::BoardSize::new(5).unwrap());
        let score = aji_core::game::final_score(
            &board,
            &[],
            None,
            aji_core::ScoringRule::Area,
            aji_core::Komi::new(7.5).unwrap(),
            (0, 0),
        );
        let value = serde_json::to_value(Response::Score(ScoreView {
            score,
            suggested_dead: vec![aji_core::Point { x: 1, y: 2 }],
        }))
        .unwrap();
        assert_eq!(value["type"], json!("score"));
        assert_eq!(value["margin"], json!(-7.5));
        assert_eq!(value["suggestedDead"], json!([{"x": 1, "y": 2}]));
        assert_eq!(value["black"]["stones"], json!(0));
        assert_eq!(value["openByOwnership"], json!(false));
    }

    #[test]
    fn trend_json_shapes() {
        let node = TrendNode {
            node: 7,
            key: Some(PositionKey(12)),
            to_play: Some(Color::Black),
            tryout: false,
            move_number: 3,
            mover: Some(Color::White),
            mv: Some(Move::Pass),
            stats: Some(aji_engine::TrendStats {
                winrate: 0.25,
                score_lead: -1.5,
                visits: 80,
            }),
            loss: None,
        };
        let want = json!({"node": 7, "key": "000000000000000c", "toPlay": "black", "tryout": false, "moveNumber": 3, "mover": "white", "move": {"type": "pass"},
                          "stats": {"winrate": 0.25, "scoreLead": -1.5, "visits": 80},
                          "loss": null});
        assert_eq!(
            serde_json::to_value(Response::Trend {
                revision: 4,
                nodes: vec![node.clone()]
            })
            .unwrap(),
            json!({"type": "trend", "revision": 4, "nodes": [want.clone()]})
        );
        assert_eq!(
            serde_json::to_value(AppEvent::GameTrend {
                reason: TrendChange::Reset,
                revision: 4,
                nodes: vec![node]
            })
            .unwrap(),
            json!({"type": "gameTrend", "reason": "reset", "revision": 4, "nodes": [want]})
        );
    }

    #[test]
    fn rejection_and_running_json_shapes() {
        let rejection = Rejection {
            position: aji_core::PositionKey(1),
            message: "illegal".into(),
        };
        assert_eq!(
            serde_json::to_value(AppEvent::AnalysisRejected {
                rejection: rejection.clone()
            })
            .unwrap(),
            json!({"type": "analysisRejected",
                   "rejection": {"position": "0000000000000001", "message": "illegal"}})
        );
        assert_eq!(
            serde_json::to_value(Response::EngineStatus {
                engine: EngineState::Ready {
                    version: "1.18.2".into(),
                    limit_reached: true
                },
                position: None,
                analysis: None,
                rejected: Some(rejection),
                running: Some(RunningEngine {
                    backend: None,
                    network_name: "m.bin.gz".into(),
                    profile: None,
                }),
            })
            .unwrap(),
            json!({"type": "engineStatus",
                   "engine": {"state": "ready", "version": "1.18.2", "limitReached": true},
                   "position": null, "analysis": null,
                   "rejected": {"position": "0000000000000001", "message": "illegal"},
                   "running": {"backend": null, "networkName": "m.bin.gz", "profile": null}})
        );
    }

    #[test]
    fn engine_response_json_shapes() {
        assert_eq!(
            serde_json::to_value(Response::EngineStatus {
                engine: EngineState::NotConfigured,
                position: Some(aji_core::PositionKey(0x4d32_5c64_abd3_78a1)),
                analysis: None,
                rejected: None,
                running: None,
            })
            .unwrap(),
            json!({"type": "engineStatus", "engine": {"state": "notConfigured"},
                   "position": "4d325c64abd378a1", "analysis": null,
                   "rejected": null, "running": null})
        );
        assert_eq!(
            serde_json::to_value(Response::Ok).unwrap(),
            json!({"type": "ok"})
        );
    }

    #[test]
    fn app_event_json_shapes() {
        assert_eq!(
            serde_json::to_value(AppEvent::EngineState {
                engine: EngineState::Stopped
            })
            .unwrap(),
            json!({"type": "engineState", "engine": {"state": "stopped"}})
        );
        let update = AnalysisUpdate {
            position: aji_core::PositionKey(7),
            board_size: 19,
            root_visits: 0,
            winrate: 0.5,
            score_lead: 0.0,
            is_final: false,
            candidates: vec![],
            previous_visits: 0,
            ownership: None,
            next: None,
        };
        let value = serde_json::to_value(AppEvent::AnalysisUpdate { analysis: update }).unwrap();
        assert_eq!(value["type"], "analysisUpdate");
        assert!(value["analysis"].is_object());
    }

    #[test]
    fn new_error_codes_json_shape() {
        assert_eq!(
            serde_json::to_value(ErrorCode::EngineNotConfigured).unwrap(),
            json!("engineNotConfigured")
        );
        assert_eq!(
            serde_json::to_value(ErrorCode::EngineNotRunning).unwrap(),
            json!("engineNotRunning")
        );
    }

    #[test]
    fn setup_request_json_shapes() {
        for (value, request) in [
            (
                json!({"type": "setupDetect"}),
                Request::SetupDetect { refresh: false },
            ),
            (
                json!({"type": "setupDetect", "refresh": true}),
                Request::SetupDetect { refresh: true },
            ),
            (json!({"type": "setupInstalled"}), Request::SetupInstalled),
            (
                json!({"type": "setupRemoveUnused"}),
                Request::SetupRemoveUnused,
            ),
            (json!({"type": "settingsGet"}), Request::SettingsGet),
            (
                json!({"type": "settingsSet", "settings": {"language": "en", "theme": "light",
                       "discLines": ["visits", "scoreLead"], "visitLimit": null,
                       "defaultRules": {"kind": "japaneseKorean"}, "showCoordinates": false,
                       "perspective": "white", "showNextMove": false, "analyseOnOpen": true,
                       "boardSync": false, "foxKeepBehind": false,
                       "cacheCapMb": 2048, "saveAnalysis": true,
                       "jobOptions": {"scope": "line", "range": {"kind": "whole"}, "side": "both",
                           "visits": 500, "boost": {"on": true, "threshold": 10.0,
                           "visits": 3000}}}}),
                Request::SettingsSet {
                    settings: UiSettings {
                        board_sync: false,
                        fox_keep_behind: false,
                        language: crate::settings::LanguagePreference::En,
                        theme: crate::settings::ThemePreference::Light,
                        disc_lines: [
                            crate::settings::DiscField::Visits,
                            crate::settings::DiscField::ScoreLead,
                        ],
                        visit_limit: None,
                        default_rules: AnalysisRules::JapaneseKorean,
                        show_coordinates: false,
                        perspective: crate::settings::Perspective::White,
                        show_next_move: false,
                        analyse_on_open: true,
                        cache_cap_mb: 2048,
                        save_analysis: true,
                        job_options: crate::job::JobOptions::default(),
                    },
                },
            ),
            (json!({"type": "setupBackends"}), Request::SetupBackends),
            (
                json!({"type": "setupVersions", "backend": "cuda"}),
                Request::SetupVersions {
                    backend: Backend::Cuda,
                },
            ),
            (
                json!({"type": "setupNetworks", "engine": "katago-v1.18.2-metal-macos-arm64"}),
                Request::SetupNetworks {
                    engine: "katago-v1.18.2-metal-macos-arm64".into(),
                },
            ),
            (
                json!({"type": "setupLicences", "engine": "e"}),
                Request::SetupLicences { engine: "e".into() },
            ),
            (
                json!({"type": "setupInstall", "engine": "e", "network": "n",
                       "acceptLicences": []}),
                Request::SetupInstall {
                    engine: "e".into(),
                    network: "n".into(),
                    accept_licences: vec![],
                    benchmark: false,
                },
            ),
            (
                json!({"type": "setupInstall", "engine": "e", "network": "n",
                       "acceptLicences": [], "benchmark": true}),
                Request::SetupInstall {
                    engine: "e".into(),
                    network: "n".into(),
                    accept_licences: vec![],
                    benchmark: true,
                },
            ),
            (json!({"type": "setupCancel"}), Request::SetupCancel),
            (json!({"type": "setupStatus"}), Request::SetupStatus),
            (
                json!({"type": "setupSetDownloadSource",
                       "source": {"kind": "prefix", "url": "https://p.example/"}}),
                Request::SetupSetDownloadSource {
                    source: DownloadSource::Prefix {
                        url: "https://p.example/".into(),
                    },
                },
            ),
            (
                json!({"type": "setupImportNetwork"}),
                Request::SetupImportNetwork,
            ),
        ] {
            assert_eq!(serde_json::from_value::<Request>(value).unwrap(), request);
        }
    }

    fn snapshot() -> JobSnapshot {
        JobSnapshot {
            id: 1,
            engine: "e".into(),
            backend: Backend::Metal,
            network: "n".into(),
            tasks: vec![],
            outcome: None,
            measures: false,
            benchmark: None,
        }
    }

    #[test]
    fn setup_progress_event_json_shape() {
        let value = serde_json::to_value(AppEvent::SetupProgress { job: snapshot() }).unwrap();
        assert_eq!(
            value,
            json!({"type": "setupProgress", "job": {"id": 1, "engine": "e", "backend": "metal",
                   "network": "n", "tasks": [], "outcome": null, "measures": false, "benchmark": null}})
        );
    }

    #[test]
    fn setup_install_response_json_shapes() {
        assert_eq!(
            serde_json::to_value(Response::SetupStatus { job: None }).unwrap(),
            json!({"type": "setupStatus", "job": null})
        );
        assert_eq!(
            serde_json::to_value(Response::SetupLicences {
                licences: vec![LicenceInfo {
                    name: "EULA".into(),
                    url: "https://example.com/eula".into(),
                    text_sha256: "ab".into(),
                    components: vec![],
                }],
                accepted: vec!["ab".into()],
            })
            .unwrap(),
            json!({"type": "setupLicences", "accepted": ["ab"], "licences": [
                {"name": "EULA", "url": "https://example.com/eula", "textSha256": "ab",
                 "components": []}]})
        );
        assert_eq!(
            serde_json::to_value(Response::SetupImportNetwork { network: None }).unwrap(),
            json!({"type": "setupImportNetwork", "network": null})
        );
    }

    #[test]
    fn setup_install_error_codes_json_shape() {
        for (code, name) in [
            (ErrorCode::SetupBusy, "setupBusy"),
            (ErrorCode::SetupUnknownNetwork, "setupUnknownNetwork"),
            (ErrorCode::SetupImportFailed, "setupImportFailed"),
            (ErrorCode::SetupInvalidSource, "setupInvalidSource"),
        ] {
            assert_eq!(serde_json::to_value(code).unwrap(), json!(name));
        }
    }

    #[test]
    fn setup_response_json_shapes() {
        let versions = serde_json::to_value(Response::SetupVersions { versions: vec![] }).unwrap();
        assert_eq!(versions, json!({"type": "setupVersions", "versions": []}));
        let networks = serde_json::to_value(Response::SetupNetworks {
            networks: NetworkList {
                networks: vec![],
                preselected: None,
                human: None,
            },
        })
        .unwrap();
        assert_eq!(networks["type"], "setupNetworks");
        assert_eq!(networks["networks"]["preselected"], json!(null));
        let backends = serde_json::to_value(Response::SetupBackends {
            recommendation: BackendRecommendation {
                platform: None,
                gpu: None,
                backends: vec![],
                default: None,
                fallbacks: vec![],
                notes: vec![],
                driver: None,
            },
        })
        .unwrap();
        assert_eq!(backends["type"], "setupBackends");
        assert_eq!(backends["recommendation"]["default"], json!(null));
    }

    #[test]
    fn setup_unknown_engine_code_json_shape() {
        assert_eq!(
            serde_json::to_value(ErrorCode::SetupUnknownEngine).unwrap(),
            json!("setupUnknownEngine")
        );
    }

    #[test]
    fn error_json_shape() {
        let e = ProtocolError {
            code: ErrorCode::Internal,
            message: "boom".into(),
            detail: None,
        };
        assert_eq!(
            serde_json::to_value(e).unwrap(),
            json!({"code": "internal", "message": "boom"})
        );
    }

    #[test]
    fn m5_response_and_event_json_shapes() {
        assert_eq!(
            serde_json::to_value(Response::SetupInstalled {
                active: None,
                unused_bytes: 7,
            })
            .unwrap(),
            json!({"type": "setupInstalled", "active": null, "unusedBytes": 7})
        );
        assert_eq!(
            serde_json::to_value(Response::SetupRemoved { freed_bytes: 9 }).unwrap(),
            json!({"type": "setupRemoved", "freedBytes": 9})
        );
        let settings = UiSettings::default();
        assert_eq!(
            serde_json::to_value(Response::Settings {
                settings: settings.clone()
            })
            .unwrap(),
            json!({"type": "settings", "settings": {"language": "system", "theme": "system",
                   "discLines": ["winrate", "scoreLead"], "visitLimit": null,
                   "defaultRules": {"kind": "chinese"}, "showCoordinates": true,
                   "perspective": "black", "showNextMove": true, "analyseOnOpen": false,
                   "boardSync": false, "foxKeepBehind": false,
                   "cacheCapMb": 1024, "saveAnalysis": false,
                   "jobOptions": {"scope": "line", "range": {"kind": "whole"}, "side": "both", "visits": 500,
                       "boost": {"on": true, "threshold": 10.0, "visits": 3000}}}})
        );
        assert_eq!(
            serde_json::to_value(AppEvent::SettingsChanged { settings }).unwrap()["type"],
            "settingsChanged"
        );
        assert_eq!(
            serde_json::to_value(ErrorCode::EngineBusy).unwrap(),
            json!("engineBusy")
        );
    }
}
