# Following a live game Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Yike room opened from the live panel keeps gaining its moves as they are played, with corrections, an end and a status line, while the owner's variations, try-outs and undo history stay intact.

**Architecture:** aji-core gains a pure comparison of a source's whole line with the source moves already in a game, and an `Op::Reorder` that no longer panics. `GameSession` keeps which nodes are source moves, merges a line into the game without touching the undo history, and adapts undo and redo around them (a child module of `game.rs`). A backend follow task (`source_follow.rs`) fetches the room on L7's schedule and merges each answer under the game lock. The interface shows one status line and marks source moves in the tree; it fetches nothing itself.

**Tech Stack:** Rust 2024, tokio (with `test-util` for paused time in tests), ts-rs, React, zustand, i18next, vitest.

**Spec:** `docs/superpowers/specs/2026-12-17-live-follow-design.md` (approved 2026-12-17 with its [Proposed] items). Background: `docs/superpowers/specs/2026-12-16-board-sync-design.md` sections 4, 5 and 7, and sections 5.2 to 5.4, L7 and L8 of `docs/superpowers/plans/2026-12-04-live-games.md`.

## Global Constraints

- Work on `feat/live-follow` (already at `main`). Never commit on `main`. No worktrees.
- `aji-core` depends on no other workspace crate. The comparison lives there so `aji-sync` (S3) can use it.
- A merge never goes through `SessionEdit` and never pushes an undo entry.
- Source moves do not make the game "Modified". A Yike game asks to be saved only once the owner edits it.
- The interface fetches nothing; it only sends requests and reads events (charter 6.1).
- Schedule (L7): every 5 s while the room is live and the interface is visible; every 30 s while hidden or while the room is upcoming; after a failure the wait doubles, capped at 120 s, and resets after the next success.
- Every interface string goes through i18n, `zh-CN` and `en` in the same change, with no middle dot "·" anywhere.
- The status line, the unseen count and the corrected-branch label are built only after the owner approves the mockup (Task 8).
- New dependencies or features need a licence `deny.toml` allows.
- Every Rust task ends with `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and the touched crates' tests; every interface task with `pnpm typecheck`, `pnpm lint` and `pnpm test`.
- Commits follow Conventional Commits and end with the `Co-Authored-By` line in use.

## Decisions this plan makes

The spec leaves these to the builder.

- **Where things live.** `SourceStart`, `SourceLine`, `LineDiff` and `compare` in `crates/aji-core/src/game/source.rs`. The session side in `src-tauri/src/game/source.rs`, a child module of `game.rs`, so it reaches the session's private fields. The follow task in `src-tauri/src/source_follow.rs`.
- **Undo next to source moves.** The session remembers, for every node that was ever a source move, the id of the newest history entry at the moment it became one (`since`). Undo and redo apply an entry's ops one by one, and:
  1. skip an `Attach` or `Detach` of a node whose `since` is at least the entry's id (the entry was recorded before the node became a source move: cases 1 and, for corrected branches, the same);
  2. after the ops, put back first among its siblings every current source move whose `since` is at least the entry's id (cases 2 and 4);
  3. after the ops, if the entry set the root's properties and the source has written a result since, write that `RE` again.
  An entry recorded after a node became a source move is replayed unchanged, so edits the owner makes after a stop undo as usual.
- **`Op::Reorder` (case 3)** becomes tolerant in aji-core: the listed children that are still there fill, in the listed order, the places those children hold now; children the list does not name keep their places. It never panics. This holds for every game, followed or not.
- **Edits refused while following** (L8), with a new `Refusal::SourceMove`: deleting a source move or the root's line through it; `InsertMove`, `MoveLastMove`, `SetupStone`, `MoveStone`, `SetToPlay` and `Flatten` at the root or a source move; `Promote` and `MoveUp` that would put another child ahead of a source move. All are allowed again once the follow stops.
- **Root data on open.** Players, event and date come from the live record where the SGF lacks them. The root comment names the source and gives the room's link (spec section 2). The backend has no locale, so the interface composes that line through i18n (`live.sourceNote`: zh-CN `弈客直播 {{link}}`, en `Yike live {{link}}`) and sends it with `LiveOpen` as `note`. It is appended to a root comment Yike already wrote, after a blank line, and set when there is none.
- **An upcoming room with no record** opens as an empty 19×19 game with the room's metadata and follows. If its first moves then arrive on another size, the follow stops with `restart`.

## Review Focus

1. **A take-back or correction while the owner looks at a move it removes.** On the last move, the view moves to the new last move (spec section 2's cursor rule). Anywhere else, for instance on a variation off a removed move, the cursor stays on that node, now on the marked branch, nothing is lost, and the unseen count counts the new main-line moves. Pinned in Task 3.
2. **A fetch answer arrives after the owner opened another game.** It is dropped: the game revision no longer matches, the follow stops, and the new game is untouched. Pinned in Task 6.
3. **The source sends the same move twice in a row as two fetches** (a slow source, or a fetch overtaking a fetch). The second merge is `Same` and changes no revision, so no snapshot or trend is pushed. Pinned in Tasks 2 and 3.
4. **Undo and redo across a stop.** Edits made before a source move arrived keep the source line whole; edits made after the stop undo exactly as in an ordinary game. Pinned in Task 4.
5. **The machine sleeps for an hour.** The next fetch after waking runs within one interval, and a long gap of moves merges as one `Append`. Pinned in Task 6 with paused time.

---

### Task 1: Core primitives: a tolerant reorder and move nodes

**Files:**
- Modify: `crates/aji-core/src/game/record.rs` (`apply_op`, `Op::Reorder` arm, about line 290)
- Modify: `crates/aji-core/src/game/edit.rs` (`new_move`, about line 574)
- Test: `crates/aji-core/src/game/record.rs` tests module

**Interfaces, produces:**
- `Game::alloc_move(&mut self, color: Color, mv: Move) -> NodeId`: a detached, non-try-out node holding `B[..]` or `W[..]` (`[]` for a pass), with no legality check. `new_move` uses it after its own check.
- `Op::Reorder { parent, children }` applied to a parent whose children differ from the list: as in "Decisions". The returned inverse is the parent's complete previous list.

- [ ] **Step 1: Write the failing tests.**
  - `reorder_with_a_child_it_does_not_name_keeps_that_child_in_place`: children `[s, a, b]`, apply `Reorder { children: [b, a] }`, expect `[s, b, a]`; apply the returned inverse, expect `[s, a, b]`.
  - `reorder_naming_a_child_that_left_drops_it`: children `[a, b]`, detach `b`, apply `Reorder { children: [b, a] }`, expect `[a]` and no panic.
  - `alloc_move_records_an_illegal_move_as_given`: on a board where `dd` is occupied, `alloc_move(White, Play(dd))` attached at the end of the line makes that node show in `illegal_nodes()`; `alloc_move(Black, Pass)` holds `B[]`.
- [ ] **Step 2:** `cargo test -p aji-core reorder alloc_move`: the reorder tests panic with "reorder must preserve the children"; `alloc_move` does not compile.
- [ ] **Step 3: Implement** both. The reorder keeps `self.main_line = self.line_through(self.root)` as today.
- [ ] **Step 4:** `cargo test -p aji-core`: all pass, the existing reorder, promote and move-up tests included.
- [ ] **Step 5: Commit** `fix(core): reorder children that changed since the list was saved`

### Task 2: The comparison of a source line

**Files:**
- Create: `crates/aji-core/src/game/source.rs`
- Modify: `crates/aji-core/src/game/mod.rs` (declare and re-export)

**Interfaces, produces:**

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceStart {
    pub size: BoardSize,
    /// Setup stones on the root, sorted by point.
    pub setup: Vec<(Color, Point)>,
    /// The root's `PL`, if any.
    pub to_play: Option<Color>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLine {
    pub start: SourceStart,
    /// The main line in order; a pass is a move.
    pub moves: Vec<(Color, Move)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineDiff {
    Same,
    /// The first `from` moves agree and the line has more.
    Append { from: usize },
    /// The first `at` moves agree and move `at` differs.
    Correct { at: usize },
    /// The line is the first `to` moves of what the game has.
    TakeBack { to: usize },
    /// Another size or another start: not this game.
    Restart,
}

impl SourceLine {
    /// The root's `SZ`, `AB`, `AW` and `PL`, then the first-child chain's `B` and `W`.
    /// Nodes without a move are skipped; variations are ignored.
    pub fn from_sgf(tree: &SgfTree) -> Result<SourceLine, GameError>;
}

/// Compares an incoming line with the source moves the game already has.
pub fn compare(had: &SourceStart, had_moves: &[(Color, Move)], incoming: &SourceLine) -> LineDiff;
```

- [ ] **Step 1: Write the failing tests** in `source.rs`, each with literal SGF:
  - `the_same_line_is_same` (also with zero moves on both sides).
  - `more_moves_append_after_the_shared_ones`: had 3, incoming the same 3 and 2 more → `Append { from: 3 }`.
  - `a_different_first_move_is_a_correction_at_zero` → `Correct { at: 0 }`; `a_different_later_move_is_a_correction_there` (differs at move 5 of 7) → `Correct { at: 4 }`.
  - `fewer_moves_are_a_take_back` → `TakeBack { to: 2 }` for 4 had and the first 2 incoming.
  - `fewer_moves_with_a_different_last_one_is_a_correction` → `Correct`.
  - `another_size_or_setup_is_a_restart`: `SZ[13]` against 19; one more `AB` stone; another `PL`.
  - `passes_compare_as_moves`: `B[]` and `B[tt]` on 19×19 both read as `Pass`.
  - `an_illegal_move_is_kept_in_the_line`: `B[dd];W[dd]` gives two moves.
  - `variations_and_moveless_nodes_are_ignored`: `(;SZ[19];B[pd](;W[dp];C[x];B[pp])(;W[dd]))` gives `pd dp pp`.
  - `an_empty_record_reads_as_19_with_no_moves`: `(;)` gives size 19, no setup, no moves.
- [ ] **Step 2:** `cargo test -p aji-core source`: does not compile.
- [ ] **Step 3: Implement.** Read points and passes with the helpers `Game::from_sgf` already uses, so the two never disagree.
- [ ] **Step 4:** `cargo test -p aji-core`: passes.
- [ ] **Step 5: Commit** `feat(core): compare a source's whole line with the game's`

### Task 3: Merging a source line into the session

**Files:**
- Create: `src-tauri/src/game/source.rs` (declared `mod source;` in `src-tauri/src/game.rs`)
- Modify: `src-tauri/src/game.rs` (fields, `tree`, `snapshot`, `navigate`)
- Modify: `src-tauri/src/history.rs` (`newest_id`)
- Modify: `src-tauri/src/protocol.rs` (`TreeNode` flags, `GameSnapshot` fields)

**Interfaces:**
- Consumes: `SourceStart`, `SourceLine`, `LineDiff`, `compare`, `Game::alloc_move`.
- Produces, on `GameSession`:
  - `pub fn begin_source(&mut self)`: reads the game's own `SourceLine` from its main line (root setup, then the moves) and makes the main line's move nodes the source moves, `since` = `history.newest_id()`. Called right after a live record is installed. Source moves are always move nodes; a moveless node between them stays an ordinary node on the main line.
  - `pub fn merge(&mut self, line: &SourceLine) -> Merged` with `pub struct Merged { pub diff: LineDiff, pub added: u32 }`.
  - `pub fn write_result(&mut self, result: &str)`: sets `RE` on the root by a direct `Op::SetProps`, remembered for undo (Task 4).
  - `pub fn end_source(&mut self)`: the follow stopped; refusals lift, the marks and `since` stay.
  - `pub fn source_tip(&self) -> Option<NodeId>`, `pub fn source_len(&self) -> u32`.
- Produces, on `History`: `pub fn newest_id(&self) -> u64` (the last id handed out, 0 when none).
- Produces, in the protocol: `TreeNode::SOURCE = 16` and `TreeNode::CORRECTED = 32` (on the first node of a branch the source corrected or took back); `GameSnapshot.source_tip: Option<u32>` and `GameSnapshot.unseen: u32`.

`GameSession` already has `source`, `source_root` and `source_lz`; they describe the opened file and are unrelated. Name the new field `source_moves`. The session keeps a `SourceMoves` value: `nodes: Vec<NodeId>` (the source line, root excluded), `since: HashMap<NodeId, u64>` (never shrinks), `corrected: HashSet<NodeId>`, `start: SourceStart`, `following: bool`, `unseen: u32`, `result: Option<(SgfProp, u64)>`. A game that was never followed has none.

Merge rules (spec section 2): `Append` places moves `from..` after the source tip; `Correct { at }` and `TakeBack { to }` drop the source moves from that index, mark the first dropped node `corrected`, then place any new moves after the node before it; placing adopts an existing non-try-out child with the same colour and move (it moves to first place by a direct `Op::Reorder` and leaves `corrected`), else attaches `alloc_move` at index 0. `Restart` changes nothing. Then: if the cursor was on the old source tip and no try-out is active, `current` and `tip` move to the new tip and `unseen` is 0; otherwise `unseen += added`. `navigate` sets `unseen` to 0 when it lands on the source tip. Any change bumps `revision` and `tree_revision`, and calls `refresh_line(false)`; `Same` bumps nothing.

- [ ] **Step 1: Write the failing tests** in `src-tauri/src/game/source.rs`, opening sessions from literal SGF:
  - `appending_moves_the_cursor_that_stood_on_the_tip`: after `merge`, `current_node()` is the new tip, `unseen` 0, `changed()` false, `can_undo` unchanged.
  - `appending_leaves_a_cursor_elsewhere_and_counts`: cursor two moves back; merge 3 moves; cursor unchanged, `snapshot().unseen == 3`; navigating to the tip makes it 0.
  - `a_source_move_goes_ahead_of_variations_and_try_out_nodes`: the owner's variation and a try-out move at the tip; the new source move is `children(tip)[0]`, both others follow in their order, and the try-out is still active.
  - `an_owners_move_that_the_source_plays_is_adopted`: the owner played `qq` as the second child of the tip; source plays `qq`; that same node id is now first and is in the source line; no new node.
  - `a_correction_keeps_the_old_moves_as_a_marked_branch`: 5 source moves, the owner's variation off move 4; correction at 3 with 2 new moves; the old nodes from move 4 on are the second child of move 3, the first carries `CORRECTED`, the owner's variation is still under it, and `main_line()` is the new source line.
  - `a_take_back_marks_the_moves_taken_back`: Review Focus 1: cursor on the last of 5 source moves, take back 2: the branch from move 4 is marked, `source_tip()` is move 3 and the cursor is on it; a later `Append` of 2 different moves moves the cursor with them, `unseen == 0`.
  - `a_take_back_leaves_a_cursor_on_the_removed_moves`: cursor on the owner's variation off source move 4 of 5; take back 2: the cursor and the variation are untouched, under the marked branch; a later `Append` of 2 different moves counts `unseen == 2`.
  - `the_same_line_changes_no_revision`: Review Focus 3: merge a line twice; the second returns `Same` and `revision`, `tree_revision`, `line_revision` are unchanged.
  - `a_restart_leaves_the_game_alone`: another `SZ`; returns `Restart`, revisions unchanged.
  - `an_illegal_source_move_is_appended_as_given`: it appears in `illegal_nodes()` and the tree flags it `ILLEGAL` and `SOURCE`.
  - `the_result_goes_on_the_root_without_changing_changed`: `write_result("W+R")`; root `RE` is `W+R`, `changed()` false.
  - `begin_source_takes_the_opened_main_line`: an opened record with 10 moves and a variation: `source_len()` 10, the variation is not a source move.
- [ ] **Step 2:** `cargo test -p aji --lib game::source`: does not compile.
- [ ] **Step 3: Implement** the above. `tree()` sets the two new flags; `snapshot()` fills the two new fields. Run `cargo test -p aji` once so ts-rs rewrites `src/transport/generated/`.
- [ ] **Step 4:** `cargo test -p aji`: passes, the existing game tests included.
- [ ] **Step 5: Commit** `feat: merge a source's line into the open game`

### Task 4: Undo, redo and edits next to source moves

**Files:**
- Modify: `src-tauri/src/game.rs` (`undo`, `redo`, `edit`, `Refusal`)
- Modify: `src-tauri/src/game/source.rs` (the adaptation)
- Modify: `src-tauri/src/service.rs` (`From<Refusal> for ProtocolError`), `src-tauri/src/protocol.rs` (`ErrorCode::GameSourceMove`)
- Modify: `src/locales/zh-CN.json`, `src/locales/en.json` (the error's message, where the other `game*` error codes are)

**Interfaces:**
- Consumes: `SourceMoves.since`, `History::newest_id`, the tolerant `Op::Reorder`.
- Produces: `Refusal::SourceMove` → `ErrorCode::GameSourceMove`; `GameSession::undo` and `redo` keep their signatures.

- [ ] **Step 1: Write the failing tests** in `src-tauri/src/game/source.rs`, one per spec case, each followed by redo and undo again:
  - `undoing_an_owners_move_the_source_adopted_keeps_it` (case 1): owner plays `qq` at the tip, source plays `qq`, undo: the node is still attached and first; redo: no panic, same tree.
  - `undoing_an_owners_first_variation_keeps_the_source_move_first` (case 2): owner's variation is first, a source move arrives, undo and redo the owner's play: the source move stays `children[0]`, the variation is second after redo.
  - `undoing_a_reorder_saved_before_a_source_move_joined_does_not_panic` (case 3): two variations at the tip, owner `MoveUp`s the second, a source move arrives, undo: the two variations are back in their old order and the source move is first.
  - `undoing_a_deletion_of_the_first_child_keeps_the_source_move_first` (case 4): owner deletes the first-child variation at the tip, a source move arrives, undo: the variation is back and second.
  - `undoing_an_info_edit_keeps_the_sources_result`: owner sets `PB`, the source writes `RE`, undo the `PB` edit: `RE` stays.
  - `edits_after_a_stop_undo_as_usual` (Review Focus 4): stop; owner deletes source move 5; undo brings it back; redo deletes it again.
  - `source_moves_resist_edits_while_following`: each refused edit in "Decisions" returns `Refusal::SourceMove`; a comment, a mark, a variation and a try-out on a source move are accepted.
  - `random_merges_edits_and_undos_keep_the_source_line_whole`: 50 seeds, 200 steps each, drawing from merge-append, merge-correction, merge-take-back, play a variation, delete a variation, move up, comment, try-out start and end, undo, redo; after every step every source node is attached and `main_line()` holds them all in order, and nothing panics. Use the crate's existing seeded random helper if there is one, else a small xorshift in the test.
- [ ] **Step 2:** `cargo test -p aji --lib game::source`: case 3 panics, cases 1, 2 and 4 fail on their assertions.
- [ ] **Step 3: Implement** the adaptation from "Decisions" inside `undo` and `redo` (apply `change.inverse` or `change.forward` op by op through it, instead of `Game::undo` and `Game::redo`), and the refusals in `edit` before the session builds the `Edit`. Locale text: zh-CN `直播中的着法不能修改`, en `Moves from the live source cannot be changed`.
- [ ] **Step 4:** `cargo test -p aji` and `pnpm test src/i18n`: pass.
- [ ] **Step 5: Commit** `feat: keep source moves whole through undo, redo and edits`

### Task 5: Yike answers the follow needs

**Files:**
- Modify: `crates/aji-live/src/lib.rs` (`LiveRecord.date`), `crates/aji-live/src/yike.rs` (`parse_detail`, `DetailLive`)
- Test: `crates/aji-live/tests/yike.rs`, new fixture `crates/aji-live/tests/fixtures/detail-corrected.json`

**Interfaces, produces:**
- `LiveRecord.date: String` from the detail's `GameDate`.
- `LiveRecord::sgf_with_metadata(&self, note: Option<&str>) -> String`: the record's SGF with `PB`, `PW`, `EV` and `DT` added to the root where missing, and `note` appended to the root's `C` after a blank line (or set as `C` when there is none). An empty `sgf` becomes `(;GM[1]FF[4]SZ[19])` first. Shares its escaping with `HistoryRecord::sgf_with_metadata`.
- `parse_detail` returns `Ok` with an empty `sgf` when the content is empty and the status is upcoming; empty content with any other status stays `Err(LiveError::Empty)`.

- [ ] **Step 1: Write the failing tests:**
  - `an_upcoming_room_without_a_record_reads_with_no_moves`: `{"Content":"","HandsCount":"0","Status":"1"}` gives `Ok`, `status: Upcoming`, `sgf: ""`. The existing `a_room_without_a_record_is_an_error` keeps passing.
  - `a_live_record_adds_its_metadata_and_note_to_the_root`: from `detail-live.json` with note `Yike live https://…`; the root has the players, event, date, and `C` equal to the note; an SGF that already has `PB` keeps its own; a root with `C[operator]` becomes `operator`, a blank line, then the note.
  - `a_correction_reads_as_a_shorter_different_line`: `detail-corrected.json` is `detail-live.json` with its last two moves replaced by one other move (edit a copy by hand; no new recording); `SourceLine::from_sgf` of the two records compares as `Correct`.
- [ ] **Step 2:** `cargo test -p aji-live`: fails.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** `cargo test -p aji-live`: passes.
- [ ] **Step 5: Commit** `feat(live): read upcoming rooms and give a live record its metadata`

### Task 6: The follow task

**Files:**
- Create: `src-tauri/src/source_follow.rs`
- Modify: `src-tauri/src/lib.rs` (module, `AppContext` construction, abort on `RunEvent::Exit`), `src-tauri/src/service.rs` (`AppContext.source_follow`, test context), `src-tauri/Cargo.toml` (dev-dependency `tokio` gains `test-util`)

**Interfaces:**
- Consumes: `GameSession::{merge, write_result, end_source}` and its `pub(crate) game_revision` field, `publish`, `push_trend`, `follow::{lock, stop_job, start_on}`.
- Produces:

```rust
/// One fetch's answer, whatever the source.
pub struct Fetched {
    pub line: SourceLine,
    pub status: LiveStatus,
    pub result: Option<String>,
}

/// A boxed future, so no new dependency is needed.
pub trait LineSource: Send + Sync + 'static {
    fn fetch(&self) -> Pin<Box<dyn Future<Output = Result<Fetched, LiveError>> + Send + '_>>;
}

pub struct SourceFollow { /* state, handle, visible flag */ }

impl SourceFollow {
    pub fn state(&self) -> Option<FollowState>;
}

pub async fn start(ctx: &AppContext, source: Arc<dyn LineSource>, info: FollowInfo);
pub async fn stop(ctx: &AppContext, reason: StopReason);
pub fn set_visible(ctx: &AppContext, visible: bool);
pub fn next_wait(status: LiveStatus, visible: bool, failures: u32) -> Duration;
```

`AppContext` gains `source_follow: Arc<std::sync::Mutex<SourceFollow>>`. `FollowInfo { source: FollowSource, room: String, link: String }` says what is followed; it and `FollowState` (Task 7) are defined in `protocol.rs` in this task. `start` records the session's `game_revision` itself. `StopReason`: `Finished`, `Stopped`, `OtherGame`, `Restart`, `Quit`. `Finished` and `Restart` leave a last state (status `finished` or `otherGame`) that the line shows until the owner closes it with `FollowStop`; the others clear the state. `Fetched` also carries `record: Option<String>`, the SGF with metadata, so a follow with zero source moves and an unchanged game can reinstall itself on a `Restart` (an upcoming room whose real record has handicap stones) instead of stopping. Fox (S3) leaves it `None`.

Each round, per spec section 4: wait `next_wait`; fetch without the game lock; lock the game; if `game_revision` differs from the one at start, stop with `OtherGame`; else `merge`; on `Restart`, reinstall or stop as above; publish as in Step 3; if a whole-game job is running and moves were added, `stop_job` then `start_on` with the same options; if `status` is `Finished`, `write_result` when there is one and stop with `Finished`. Every state change emits `AppEvent::FollowState`.

- [ ] **Step 1: Write the failing tests** in `source_follow.rs`, with a fake `LineSource` that hands out queued answers and counts calls, and `#[tokio::test(start_paused = true)]`:
  - `the_wait_follows_l7`: `next_wait` is 5 s live and visible; 30 s live and hidden; 30 s upcoming; 10, 20, 40, 80, 120, 120 s after 1 to 6 failures while live and visible.
  - `a_followed_game_gains_moves_each_round`: three answers of 2, 3 and 5 moves; after advancing 15 s the session has 5 source moves and three `FollowState` and at least two `GameSnapshot` events went out.
  - `failures_back_off_and_recover`: two `Network` errors then success; the state reports `failing` with the error code, then `live`; the fetch times are 5, 15 and 35 s.
  - `a_finished_answer_writes_the_result_and_stops`: root `RE` set, state `finished`, no fetch after it.
  - `another_game_stops_the_follow_and_is_left_alone` (Review Focus 2): the fake source's answer is delayed; meanwhile the test installs a new game; the answer arrives; the new game has no source moves and the follow is stopped with `OtherGame`.
  - `a_restart_stops_with_a_message`: an answer on 13×13 after source moves exist stops the task; the last `FollowState` has status `otherGame` and stays until `FollowStop` clears it (like `finished`); the game keeps its moves.
  - `an_upcoming_game_takes_its_real_start`: zero source moves, the game unchanged, and an answer with handicap stones: the game is reinstalled from that answer's record and the follow goes on; the same with the owner's edit present stops as above.
  - `waking_from_a_long_sleep_catches_up` (Review Focus 5): advance 1 hour with the source 40 moves ahead; one fetch, one `Append` of 40.
  - `a_running_job_restarts_over_the_longer_line`: with a job running, a round that adds moves leaves a job running whose line is longer.
- [ ] **Step 2:** `cargo test -p aji --lib source_follow`: does not compile.
- [ ] **Step 3: Implement.** `stop` aborts the task's handle without awaiting it, clears or sets the last state, and emits it; it never takes the game lock itself. `install_game` calls `stop(ctx, StopReason::OtherGame)` after `check_revision` passes and before replacing the session, so a refused open leaves the follow running and every open, new game and history open ends it. The `FollowStop` handler (Task 7) takes the game lock first, then stops, so no round is between its merge and its publish. What a round publishes follows `update_game`'s conditions: the snapshot, the position when the current node or the line changed, the tree when `tree_revision` changed, the trend when `line_revision` changed.
- [ ] **Step 4:** `cargo test -p aji`: passes.
- [ ] **Step 5: Commit** `feat: follow a source's line on L7's schedule`

### Task 7: Messages, and opening a live room as a follow

**Files:**
- Modify: `src-tauri/src/protocol.rs`, `src-tauri/src/service.rs` (`live_open`, request dispatch), `src-tauri/src/source_follow.rs` (`YikeLine`)
- Modify: `src/transport/api.ts` (request helpers), generated bindings

**Interfaces, produces:**
- `LiveOpen` gains `note: Option<String>` (see "Decisions"); `src/live/openLivePanel.ts` (or wherever `openLive` builds the request) sends `t('live.sourceNote', { link })` with the row's `link`. The string goes into both locale files in this task.
- `Request::FollowStop`, `Request::FollowVisible { visible: bool }`, `Request::FollowState` → `Response::FollowState { state: Option<FollowState> }`.
- `AppEvent::FollowState { state: Option<FollowState> }`.
- `FollowState { source: FollowSource /* yike */, room: String, link: String, status: FollowStatus /* upcoming, live, finished, failing, otherGame */, moves: u32, result: Option<String>, last_fetch_ms: Option<u64>, next_fetch_ms: Option<u64>, error: Option<ErrorCode> }`, times as Unix milliseconds.
- `YikeLine { source: YikeSource, room: RoomId }` implements `LineSource` (fetch, then `SourceLine::from_sgf` of the parsed record).
- `api.ts`: `followStop(transport)`, `followVisible(transport, visible)`, `getFollowState(transport)`.

`live_open`: fetch as today; open `record.sgf_with_metadata(note)`; a `Finished` room stays a snapshot; a live or upcoming room calls `begin_source` on the new session and starts the follow after `install_game`.

- [ ] **Step 1: Write the failing tests** in `service.rs`'s test module:
  - `follow_stop_keeps_the_game_and_clears_the_state`: start a follow with a fake source, send `FollowStop`; `FollowState` answers `None`, the game is unchanged, and a `Delete` of a source move is now accepted.
  - `follow_visible_changes_the_wait`: after `FollowVisible { visible: false }` the next fetch is 30 s away.
  - `a_new_game_ends_the_follow`: `GameNew` after a follow emits `FollowState { state: None }`.
  - `a_real_live_record_merges_with_itself_as_same`: open `detail-live.json` through `parse_detail` and `sgf_with_metadata(Some(note))`, call `begin_source`, then merge `SourceLine::from_sgf` of the same record: `Same`, and `source_len()` equals the record's move count. This guards the two readings of the start against each other.
  - Yike's own path is checked against the network in Task 10; the fixture tests of Task 5 cover its parsing.
- [ ] **Step 2:** `cargo test -p aji`: fails.
- [ ] **Step 3: Implement**, then `cargo test -p aji` to regenerate the bindings, and add the `api.ts` helpers with a test in `src/transport/api.test.ts` that each sends its request type.
- [ ] **Step 4:** `cargo test -p aji`, `pnpm typecheck`, `pnpm test src/transport`: pass.
- [ ] **Step 5: Commit** `feat: follow a live room opened from the live panel`

### Task 8: Mockup for the owner (gate)

**Files:**
- Create: `docs/design/mockups/live-follow/follow-line.html`

One page, in both locales side by side, at the wide header and the narrow (phone) header, using the app's real fonts and colours (copy the approach of the `p2-m4` mockups): the status line in each state of spec section 6 (live and current, live with unseen moves, connection failing, finished, upcoming) and the stop for another game (来源换了一盘棋，已停止跟随 / The source moved to another game. Following stopped.), the live panel row that is being followed, and the tree with source moves and a corrected branch labelled 被来源更正 / Corrected by the source. No middle dot anywhere.

- [ ] **Step 1:** Draw it and open it in the browser pane to check both widths.
- [ ] **Step 2: Commit** `docs: mock up the follow line and the corrected branch`
- [ ] **Step 3: Stop.** Show it to the owner and wait. Tasks 9 and 10 build what the owner approves; record any change the owner asks for in the spec's section 6 first.

### Task 9: The interface

**Files:**
- Create: `src/live/followStore.ts`, `src/live/useFollowSync.ts`, `src/panel/FollowLine.tsx`, with tests beside each
- Modify: `src/App.tsx` (call `useFollowSync`), `src/panel/HeaderPanel.tsx` and `src/layout/NarrowFrame.tsx` (render `FollowLine` above `NoticeLine`), `src/live/LivePanel.tsx` (the followed row), `src/tree/TreePanel.tsx` and `src/tree/layoutTree.ts` (source and corrected marks), `src/locales/zh-CN.json`, `src/locales/en.json`

**Interfaces:**
- Consumes: `FollowState`, `AppEvent` `followState`, `GameSnapshot.sourceTip` and `.unseen`, `TreeNode` flags 16 and 32, the `api.ts` helpers.
- Produces: `useFollowStore` with `state: FollowState | null` and `apply(state)`; `useFollowSync()` loads the state, follows the event, and sends `followVisible` on `visibilitychange` (as `useLiveRefresh` does).

The line follows the approved mockup. "到最新一手 / Go to last move" navigates to `sourceTip`; Stop sends `followStop`; after `finished` the line stays until closed (a local dismiss), and goes away on stop. Relative times ("2 秒前更新") tick once a second from `lastFetchMs`.

- [ ] **Step 1: Write the failing tests:**
  - `FollowLine.test.tsx`: each state renders its text in both locales (rendered with `zh-CN` and with `en`); the unseen count shows only when `unseen > 0`; "go to last move" sends a navigate to `sourceTip`; Stop sends `followStop`; the finished line closes; no rendered text contains "·".
  - `useFollowSync.test.tsx`: an event replaces the state; hiding the document sends `followVisible(false)`, showing it sends `true`.
  - `LivePanel.test.tsx`: the row whose room is followed carries the followed mark; clicking a live row sends `liveOpen` as today.
  - `TreePanel.test.tsx`: a node with flag 32 shows the corrected label; flag 16 nodes get the source style.
- [ ] **Step 2:** `pnpm test src/panel/FollowLine src/live src/tree`: fails.
- [ ] **Step 3: Implement**, strings in both locale files together.
- [ ] **Step 4:** `pnpm typecheck && pnpm lint && pnpm test`: pass, `src/i18n/parity.test.ts` included.
- [ ] **Step 5: Commit** `feat: show the follow line and mark source moves in the tree`

### Task 10: Done-when on the Mac, and the documents

**Files:**
- Modify: `docs/superpowers/specs/2026-12-17-live-follow-design.md` (status: built), `docs/superpowers/specs/2026-12-16-board-sync-design.md` (S2 done), `docs/superpowers/plans/2026-12-04-live-games.md` (M1: what this slice built and what remains)

- [ ] **Step 1:** Build and run the app on the Mac (`pnpm tauri dev`). During a real Yike pro broadcast, with the owner: each check of spec section 8. Note the time each new move took to appear against Yike's web page.
- [ ] **Step 2:** Cut the network for a minute (turn off Wi-Fi): the line says so; turn it back on: the game catches up.
- [ ] **Step 3:** Let the game finish (or open a room that just finished while followed): the result is written, the game saves, and reopens with players, event, date, and the source and the room link in the root comment.
- [ ] **Step 4:** Do the four undo cases by hand in the app; no crash.
- [ ] **Step 5:** Update the three documents with what was built and anything found in Steps 1 to 4. Commit `docs: record following a live game as built`.
- [ ] **Step 6:** Ask the owner which branch this merges into.
