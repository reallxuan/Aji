# Following a live game: design

- Date: 2026-12-17
- Status: Approved by the owner on 2026-12-17, with its [Proposed] items. Built on 2026-12-17 on
  `feat/live-follow` (plan `docs/superpowers/plans/2026-12-17-live-follow.md`); the mockup
  `docs/design/mockups/live-follow/follow-line.html` awaits the owner's review.
- Placement: step S2 of [board sync](2026-12-16-board-sync-design.md) (on `feat/board-sync`), and the
  following half of M1 in [the live games plan](../plans/2026-12-04-live-games.md). Fox board sync
  (S3) plugs a second source into what this builds.
- Inputs: both documents above, which already decide most of the behaviour (the live games plan's
  sections 5.2 to 5.4 and its decisions L7 and L8; board sync sections 5 and 7), and the owner's two
  choices of 2026-12-17 below.
- **[Decided]** marks the owner's choice, **[Proposed]** the designer's calls.

## Why

The owner wants to watch games in Aji while they are played: first pro broadcasts from Yike, then any
game watched in Fox, read from Fox's window. Today the live panel opens a Yike room as a snapshot:
the backend fetches its SGF once and nothing changes afterwards. Following is the shared piece both
need. Yike comes first because it can be built and tested on the Mac now, and its source gives the
whole record every time.

## Scope

**[Decided 2026-12-17] Slice A.** Only what Fox sync needs as well, plus starting a follow from the
live panel:

- the follow task in the backend, its schedule and its stop;
- merging a source's record into the open game: new moves, corrections, the end;
- the undo cases that source moves create;
- one status line while following, with "go to last move" and "stop";
- the "new moves" marker, and marking a branch the source corrected;
- clicking a live or upcoming game in the live panel follows it.

**Not in this slice** (still planned, as M1's other half): the link field and pasting a Yike link on
the board, the check that every new action works by touch at phone width, Yike's commentary (L2),
and a setting that turns live games or the Yike source off **[Proposed]**. The live list shipped
without such a setting; it comes with the rest of M1.

**Not in this design at all:** the Fox source (S3), following two games at once, and anything sent
to a source beyond fetching its public record.

## Goals

- A followed game gains each new move within one fetch interval of the source having it.
- The owner can step back, try out a line, add variations, comments and marks while moves arrive,
  and loses none of it.
- A source that corrects or takes back moves never destroys the owner's work: the old moves stay as
  a branch.
- When the source ends the game, the result is written and the game becomes an ordinary game.
- A network failure shows on the status line, and the game catches up once the network is back.

## Anti-goals

- Inventing moves or an order the source did not give.
- Undo removing or reordering a source move, or crashing (one of the cases below panics today).
- The interface fetching anything itself (charter 6.1). A phone client in Phase 3 follows the same
  game because the backend does.

## Approaches

**[Decided 2026-12-17] A whole record each time.** Each fetch, the source hands over its whole line so
far: the starting position, every move, the status and the result. The follow core compares it with
the source moves already in the game and works out what to do. Yike's answer is a whole SGF, so it
fits directly. For Fox, S3's tracker keeps the line it has rebuilt and hands over the same thing. A
missed fetch heals itself at the next one.

Weighed and not taken:

- **Changes only** ("one move added", "three moves taken back"). Each source would have to get
  corrections right on its own, and one lost event would leave the game wrong for good.
- **Reopening the game on each fetch.** Simple, but it wipes the owner's variations, place, undo
  history and comments, against L8.
- **The interface polling the source.** Against charter 6.1.

## Design

### 1. What a source hands over

```rust
pub struct SourceLine {
    pub size: u8,
    /// Setup on the root: handicap or other stones, and whose turn it is.
    pub setup: Setup,
    /// The main line, in order. A pass is a move.
    pub moves: Vec<(Color, Move)>,
    pub status: LiveStatus,          // Upcoming, Live, Finished
    pub result: Option<String>,      // as the source writes it, for RE
}
```

For Yike, the line is read from the record's SGF with aji-core's reader: the root's `SZ`, `AB`, `AW`,
`PL` and `HA`, then the first-child chain. Yike's live SGF has no variations; any it had would be
ignored. Names are proposals; the plan fixes them.

### 2. Source moves in the game

The session keeps which nodes are source moves, in order from the root, and the source tip (the last
one). Source moves are ordinary nodes otherwise: they save, show and analyse like any move.

A merge never goes through `SessionEdit`. `Play` would push an undo entry, mark the game modified,
move the cursor, and be refused during a try-out. A merge applies its operations to the game directly
and pushes nothing to the undo history. It bumps the revisions, so the interface and the trend graph
update as after any edit.

Comparing the incoming line with the source moves in the game (`k` = how many moves agree from the
start):

| Incoming line | What the merge does |
|---|---|
| Same moves | Nothing, apart from status and result |
| The same `k` moves and more after them | Appends the new moves after the source tip |
| Differs at move `k + 1` | A correction: the source moves from `k + 1` on stop being source moves and stay where they are as a branch marked "corrected by the source". The new moves from `k + 1` go on the main line ahead of that branch |
| Only the first `k` moves, fewer than the game has | A take-back: the moves after `k` stop being source moves and are marked the same way. The source tip moves back to move `k` |
| Another size or another setup | Not this game any more: the follow stops with a message, and the game stays as it is |

Placing one source move `m` after node `p`:

- If `p` already has a child with the same colour and move that is not a try-out node, that node
  becomes the source move (the owner had played it) and moves to the first place among `p`'s
  children.
- Otherwise a new node goes in first place among `p`'s children, ahead of the owner's variations and
  any try-out nodes.
- An illegal move is appended as recorded and shows as an illegal node, as in a file. The source is
  the record; Aji does not second-guess it.

**The cursor.** If the owner is at the source tip, not in a try-out, the cursor moves to the new tip
and the new position is analysed as the current one, as usual. Otherwise the cursor stays, and the
number of source moves that arrived since the owner was last at the tip shows on the status line.

**Saving.** Source moves do not make the game "Modified": they are not undo entries. A Yike game asks
to be saved only once the owner edits it. On open, the root gets the players, the event and the date
from the live record where the SGF lacks them (as archive games already do), and a root comment that
names the source and the room's link (live games plan 5.2). Board sync S3 adds Fox's own "changed"
rule, since a Fox game cannot be fetched again.

### 3. Undo next to source moves

Undo entries refer to nodes by id and to children by position, and source moves change children
lists without an entry. Each case below gets a test; the plan chooses how to meet it.

1. The owner played a move, the source then plays the same move. The node becomes a source move.
   Undoing the owner's move leaves it in place.
2. The owner's variation is the first child when a source move arrives. The source move goes first;
   undoing and redoing the owner's edit keeps it second.
3. A `Reorder` entry saved a children list before a source move joined it. Undoing it today panics
   (`apply_op` asserts the lists match, `crates/aji-core/src/game/record.rs`), and a release build
   aborts. Undoing it must reorder the children it saved, keep the source move first, and never
   panic.
4. The owner deletes a variation that was the first child, a source move arrives, and the owner undoes
   the deletion. `Attach` puts the variation back at its old index, ahead of the source move. The
   source move must stay first.

The same rules hold for redo. A general check goes with them: after any mix of merges, edits, undos
and redos, the source moves still run unbroken from the root along first children.

### 4. The follow task

A new backend module, not `follow.rs` (that one follows the engine). `AppContext` holds at most one
follow: its source, the game it belongs to (the session's `gameRevision` when it started), its state,
and a handle to stop it.

- **Start.** `LiveOpen` fetches the room as today. A live or upcoming room opens and starts a follow;
  a finished room opens as a snapshot, as today.
- **Each round.** Fetch outside the game lock. Then lock the game; if its `gameRevision` is no longer
  the follow's, another game was opened, so stop. Otherwise merge, then publish the snapshot, the
  tree and the trend as `update_game` does.
- **Schedule (L7).** Every 5 s while the room is live and the interface is visible; every 30 s while
  it is hidden, or while the room has not started. After a failure the wait doubles, up to 2 minutes,
  and goes back to normal after the next success. The interface reports whether it is visible.
- **Stop.** When the source says the game is finished (after merging the last moves and writing
  `RE`), when the owner presses Stop, when another game is opened or a new one started (every path
  through `install_game`), and when the app quits. The game stays open as an ordinary game.
- **Analysis.** The current position is analysed as always. If a whole-game job is running when
  moves arrive, it restarts over the longer line; the engine skips positions it already has, so this
  costs only the new ones. **[Proposed]** The live plan's setting to turn this off is left for later;
  this is its default.

### 5. Messages

Through `Request`, `Response` and `AppEvent` in `src-tauri/src/protocol.rs`, with ts-rs bindings.

- `LiveOpen { id, expectedRevision }`: unchanged in shape; follows a live or upcoming room.
- `FollowStop`: stops the follow and keeps the game. Shared with Fox later.
- `FollowVisible { visible }`: the interface's visibility, for the schedule.
- `FollowState` (request) returns the current state, for a client that reloads.
- `AppEvent::FollowState { state }` whenever it changes: `None` when nothing is followed, otherwise
  the source (`yike` now), the room and its link, the status (upcoming, live, finished, failing), the
  source's move count, the time of the last good fetch, the time of the next one, and the last error
  code.
- The game snapshot gains the source tip and the count of moves the owner has not seen yet. The game
  tree marks source moves and corrected branches.

### 6. Interface

- **Live panel.** Clicking a live or upcoming game follows it. Its row shows that it is being
  followed. Finished games open as today.
- **The status line**, under the header while a follow runs, in the wide and the narrow layouts. It is
  the line board sync section 7 sketches, shared with Fox later. For Yike:

  ```
   ● 直播中   第 87 手   2 秒前更新                    [到最新一手]  [停止跟随]
   ● 直播中   第 87 手   3 手新棋                       [到最新一手]  [停止跟随]
   ! 连接失败   最后更新 12:03，30 秒后重试                          [停止跟随]
   ✓ 已结束   白 中盘胜   共 211 手                                    [关闭]
  ```

  "到最新一手" goes to the source tip. After a stop the line goes away; after the end it stays until
  closed. All text goes through i18n in both locales, with no middle dot.
- **The marker** for unseen moves is the count on the status line. **[Proposed]** No second marker
  on the board.
- **A corrected branch** shows a short label in the game tree at its first node, "被来源更正" /
  "Corrected by the source".
- **The look** of the status line, the count and the label goes to the owner as a mockup before the
  interface is built (board sync section 7).

### 7. Tests

- **The comparison**, as a pure function: same, more, correction at the first move and later, fewer,
  another size or setup, passes, an illegal move, upcoming with no moves.
- **The merge on a session:** each row of section 2's table; adoption of an owner's move; source moves
  ahead of variations and try-out nodes; the cursor rule; source moves leave "Modified" alone; the four
  undo cases of section 3 with redo; and a long random mix of merges, edits, undos and redos that keeps
  the source line unbroken.
- **The follow task** with a fake source and paused time: the 5 s and 30 s schedule, the doubling
  backoff and its cap, recovery, the stop paths (finished, Stop, another game, a different setup).
- **Yike** with recorded answers: a live room, a finished room, a room with no moves, a correction (two
  answers in a row), an error status, and an HTML error page. The recorded `detail-live.json` and
  `detail-finished.json` exist.
- **The interface:** the status line in each state, the count, Stop, "go to last move", the panel's
  follow mark, both locales.

### 8. Done when (on the Mac)

- During a real Yike pro broadcast, a game opened from the live panel follows to its end, with each
  new move within one interval of Yike showing it.
- While moves arrive, the owner tries out a line, steps back, adds a variation, then returns to the
  last move. Nothing is lost.
- With the network cut for a minute, the line says so, and the game catches up when it is back.
- The finished game saves, and reopens with its players, event, source and link.
- The four undo cases work in the app, without a crash.

## Left to the builder

Module, type and field names; where the pure comparison lives; how the session stores source and
corrected marks; how undo meets section 3; how the follow handle is kept and aborted; the exact text
of the strings, both locales together.
