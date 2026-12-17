# Board sync from Fox: design

- Date: 2026-12-16
- Status: Approved by the owner on 2026-12-16; amended on 2026-12-17 to sync the owner's own game too
- Placement: charter 7.8 "Board sync", brought forward from Phase 6 at the owner's request
  (2026-12-16). It also builds M1 of [the live games plan](../plans/2026-12-04-live-games.md)
  ("Follow a game"), which board sync needs.
- **[Decided]** marks the owner's choice, **[Proposed]** the designer's call, **[To verify]**
  something only a test can settle.

## Why

The owner watches other people's games in the Fox (野狐) client on a Windows PC and wants Aji to
analyse them as they are played. **[Decided]** The owner also asked on 2026-12-17 to sync the
owner's own game the same way. Aji can open a game, but nothing in it adds moves that arrive from
outside: a live Yike game opens once, as a snapshot.

Development happens on a Mac. The PC (RTX 5070) is where the Fox client runs and where sync is
tested. The design therefore keeps everything except the window access itself buildable and testable
on the Mac.

## Goals

1. One click on "Sync Fox" in Aji finds the Fox window, opens its game as the current game, and
   follows it move by move with analysis. **[Decided]**
2. It keeps working while other windows cover Fox. **[Decided]**
3. It keeps working after the owner minimises Fox, if any safe way exists. The owner asked for this as
   a preference, not a condition. **[Decided]** See section 6.
4. Aji never shows a position it is not sure of. When it cannot read the board it says so and keeps
   the last good position. **[Proposed]**
5. Live Yike games follow the same way, through the same code. **[Proposed]**
6. The owner's own game in Fox syncs the same way as a watched game, read-only.
   **[Decided 2026-12-17]**

## Non-goals

- Placing moves in Fox, or sending it any click or key. The charter rules this out. **[Decided]**
- Reading Fox's network traffic, memory or files.
- Tygem, Sina, dragging a frame around any board, and capture on macOS and Linux. The reader finds
  the grid itself, so these stay cheap to add later.
- Reading player names, clocks, komi, rules or chat.
- Recovering the moves played before sync started.

## Anti-goals

- A wrong move that looks right. A missed move is better than an invented one.
- Recordings of Fox in this public repository, or leaving the PC by themselves.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **A** | **Find the Fox window, capture it, read the board from the picture** | **Any game Fox can show; works while covered. The most work, and a new Fox version or board theme can break it** |
| B | The owner drags a frame around a board on the screen | Any Go app, but it breaks when the window moves or is covered, and must be redone each time |
| C | Follow live Yike games only | No Windows work and no picture reading, but only the broadcasts Yike carries |

The owner chose A. **[Decided]** C is built on the way, because both need the same follow code.

## How LizzieYzy does it

Studied on 2026-12-16 at the owner's request: LizzieYzy (`741c301`), its sync tool
[yzyray/readboard](https://github.com/yzyray/readboard) (`f5b99bc`, 2022), and the maintained
successors [qiyi71w/readboard](https://github.com/qiyi71w/readboard) and
[lizzieyzy-next](https://github.com/wimi321/lizzieyzy-next) (November and December 2026). LizzieYzy is
GPL-3.0, and neither readboard repository has a licence, so nothing may be copied from them. This
section records facts about Fox and lessons. Aji's code is written from this document, not from
theirs, and no threshold, colour or pattern of theirs goes into it: those come from the probe's
recordings. None of it was run here: it comes from reading their source and notes. All facts about
Fox are **[To verify]** with the probe (section 8).

**Facts about the Fox client**

- The process name contains `foxwq`. The board is its own child window, of class `#32770` and titled
  `CChessboardPanel`. Both the 2022 tool and the current one find it this way.
- They copy the picture from that child window's own drawing surface (`GetDC` and `BitBlt`), five
  times a second. LizzieYzy's readme says its background mode works while the window is covered, but
  does not say so for Fox by name, and the successor's test notes record wrong readings while a board
  was briefly covered. So a covered Fox is an open question.
- `PrintWindow` on Fox's main window gave a black picture when the successor's author tried it in
  May 2026.
- The title of the window around the board carries the state of the game:

  | Window | Title, from their notes and tests |
  |---|---|
  | Watching | `> [高级房1] > 43581号对弈房 观战中[第89手] - 升降级` |
  | Playing | `> [高级房1] > 23\|890号房间 对弈中[第03手] - 友谊赛 - 数子规则` |
  | Game over | `> [高级房1] > 43838号对弈房 对局结束 (白 中盘胜) - 升降级 - 数子规则 - [第308手]` |
  | Reviewing a record | `棋谱欣赏 - 黑 … 对 白 … - 数子规则 - 分先 - 黑 超时负 - [第6手] - [总44手]` |

- The last move has a red or blue mark, and there is at least one other mark style.
- Fox can show a variation on the live board: the stones it adds carry the numbers 1, 2, 3 and so on,
  and a small "▶ 1" stands below the board. A picture in a public bug report of lizzieyzy-next (#222)
  shows one with 15 stones, the first of them in red. Stones touch each other. In that picture they are flat, with a thin outline; the Fox of the first recording drew raised stones instead, a white one warm grey on its far side and a black one with a wide highlight, so the look may be a setting.

**What they do not do**

- Minimised windows: both tools skip them when looking for Fox, and the successor's readme says the
  window must not be minimised. Neither has a way around it.

**Lessons**

| LizzieYzy or a successor | Aji |
|---|---|
| The 2022 tool finds Fox's board by the exact colours of its corners, so it depends on the theme and version | Takes the board's child window, then finds the grid lines |
| It accepts every picture, with no check that it was read well | Rejects doubtful pictures and needs two equal readings |
| LizzieYzy adds missing stones in reading order from the top left, which invents an order | Adds only moves that can be proven (section 4) |
| When the stones disagree, LizzieYzy clears the game and rebuilds it, losing the moves | Never clears. The game so far is kept |
| The successor rewrote this: only provable moves, and one "snapshot" node for anything else | The same rule, reached independently |
| The successor has a report of missing stones in live games. Its triage blames the title's move number arriving before the board is fully drawn | Title and board must both be steady before either is used |

## What exists today

- `live_open` (`src-tauri/src/service.rs`) fetches a Yike room and installs its SGF through
  `open_sgf` and `install_game`. Nothing fetches it again.
- `GameSession` (`src-tauri/src/game.rs`) has edit operations for the user only. Those that change the
  record push an undo entry (`src-tauri/src/history.rs`) that refers to nodes by id. Whether a game
  counts as unsaved is worked out from that history alone.
- `Position` (`crates/aji-core`) already carries setup stones and a first player, so a game that
  starts from a mid-game position can be analysed.
- `src-tauri/src/follow.rs` follows *analysis results*. The new code needs another name.
- Windows CI has failed on the last three pushes to `main` (23, 24 and 26 November), and the `bundle`
  job needs it, so those pushes built no installers.

## Design

### 1. Parts

```
 Fox window ─► picture + title ─► read board ─► track moves ─┐
               (Windows)          (any OS)      (any OS)     ├─► follow task ─► GameSession ─► analysis, UI
 Yike room ──► fetch, every 5 s ─────────────────────────────┘    (any OS)
```

A new crate, `crates/aji-sync`, holds window access, reading and tracking. It depends on `aji-core`
and on no other workspace crate. It has no dependency that compiles C code, so
`cargo check --target x86_64-pc-windows-msvc -p aji-sync` works on the Mac; `aji-manager` cannot be
checked that way because of `ring`. **[Proposed]**

### 2. Window access

A trait lists Fox's game windows and returns, for one of them, the latest picture of the board, the
title, and the state: normal, minimised or gone. Implementations:

- **Windows**, behind `cfg(windows)`, through the `windows` crate that `aji-manager` already uses. It
  finds the board's child window and reads the title from the window around that same board, never
  from another Fox window. Three ways to get the picture are tried on the PC, in this order. The
  first that reads correctly while Fox is fully covered is kept:
  1. Copy the board window's own drawing surface. It takes only the board, with no names or chat, and
     has no version limit.
  2. Windows Graphics Capture of the whole window, cropped to the board. It needs Windows 10 1903,
     newer than Aji's minimum of 1809, and may draw a coloured border around Fox.
  3. `PrintWindow` with full-content rendering.
- **Replay**, on every OS: plays back a recorded folder of pictures and titles with their timing. A
  development setting selects it, so the whole feature can be run and tested on the Mac.

Samples are taken about five times a second, so that two equal readings still leave a move on screen
well within the time goal. Pictures stay in memory and are never written to disk, except by the probe.

### 3. Reading the board

Plain image processing, no neural network: no model to ship, license or run beside KataGo.
**[Proposed]**

- Find the grid: evenly spaced lines in both directions. The line count gives the board size. 19×19
  must work; 13×13 and 9×9 are accepted if the same code reads them.
- Classify each point as empty, black or white against the board's own background.
- Find the last-move mark, if there is one, and every other stone with something drawn on it.
- Give every point a confidence. A picture with any doubtful point is rejected whole.
- Remember where the grid is, but check in every picture that its lines are still there between the
  stones. A board hidden by another window then fails as unreadable, even when the picture is steady.
  Search again when the window's size changes or the check fails.

A sample is accepted only when two in a row agree on the stones and on the title. This drops
animations, half-drawn boards, and a title that changes before its stone appears. It does not catch a
picture that is wrong and steady; the confidence and grid checks above are for that.

### 4. Tracking moves

Each accepted sample gives the room, the state of the game, the move number and the stones. The
tracker compares it with the game so far, using Aji's own rules for captures. The move number decides
*whether* something new happened; the stones decide *what*.

| Accepted sample | What Aji does |
|---|---|
| Number one higher, and one move explains the stones | Adds the move |
| Number two higher, and one move of each colour explains them | Adds both; whose turn it was gives the order |
| Number two higher, and one new stone of the colour that was not to move | Adds a pass, then the move |
| Number higher, and one or two moves from an earlier position explain them | A correction (moves were taken back): the new moves become the main line, and the old ones stay as a branch |
| Number higher, and nothing above explains the stones | Adds one node that sets the new position, with its move number. The order is unknown, so Aji does not invent one |
| Several stones carry numbers, and fewer did before | Adds nothing. Fox is showing a variation, not the game |
| Number the same or lower | Adds nothing. The owner is looking back or trying moves in Fox, or a move was taken back |
| Another room, or the number restarts on a nearly empty board | Pauses and offers to open the new game. The current game is kept |
| The title says the game is over | Adds any last move, writes the result if the title gives it, and ends the follow |
| The title cannot be read | Adds only a single move that fits. Anything else waits |

The state in the title makes no difference: 观战中 (watching) and 对弈中 (playing, the owner's own
game) are followed by these rules. A game whose title changes between the two keeps syncing.

Fox can probably also number every stone of the real game. Then the numbers do not mark a variation,
and the rule above must not stop sync for good **[To verify]**.

**What the title shows while the owner looks back or tries moves** is **[To verify]**. If it keeps
showing the live number, or shows a lower one, the table is safe. If trying moves can push the number
above the real game, Aji cannot tell that from a correction, and the correction row asks the owner
instead of acting.

Seen in the VM on 2026-12-17, still to confirm on the PC: looking back, the title gives the move on the
board and adds the game's length, `> [高级房1] > 45851号对弈房 观战中[第209手] - 升降级 - [总210手]`,
and the board shows that earlier position. Trying moves as the owner did it left both the title and
the board on the live game. So the table is safe so far, and `title::parse` gives the length as
`total`.

**Starting mid-game.** The first accepted sample becomes the starting position, as setup stones with
its move number. The last-move mark gives whose turn it is. At move 0 with only black stones, it is a
handicap game and White plays first. Otherwise Aji corrects the turn when the next move appears.

**Rules and komi** come from the owner's default rules, and can be changed in the game as usual.

### 5. Following

A follow task in the backend (a new module, not `follow.rs`) owns at most one source: a Yike room or a
Fox window. It implements sections 5.2 and 5.3 of the live games plan, with that plan's decisions L7
(how often to fetch) and L8 (what the owner can change meanwhile):

- Source moves form the main line and cannot be deleted while the source is followed.
- If the owner is at the last move, the view moves with each new move. Otherwise it stays, and a "new
  move" marker shows.
- Variations, try-out, comments and marks work as in any game.
- Starting sync replaces the open game, with the usual unsaved-changes question.
- Opening another game, pressing Stop, or closing the Fox window ends the follow. The game stays open
  as an ordinary game.

**Saving.** A Fox game counts as unsaved as soon as it has a synced move, and again when moves arrive
after a save, because it cannot be fetched again. A Yike game does not, unless the owner edits it.
**[Proposed]** This needs a second source of "changed" beside the undo history.

**Undo.** Source moves do not go into the undo history. Its entries refer to nodes by id and to
children by position, so the plan must cover these cases with tests:

- The owner already played the move the source plays next. The node becomes a source move, and undoing
  the owner's edit must not remove it.
- The owner's variation is the first child when a source move arrives. The source move goes first.
- A `Reorder` entry saved a list of children before a source move joined them. Undoing it today
  panics, because `apply_op` (`crates/aji-core/src/game/record.rs`) asserts that the lists match, and a
  release build aborts on a panic.
- The owner deletes a variation that was the first child, a source move arrives, and the owner undoes
  the deletion. `Attach` puts the variation back at its old position, ahead of the source move. The
  source move must stay on the main line.

### 6. Minimised windows

Windows normally does not draw a minimised window, so there may be nothing to capture, and no version
of LizzieYzy handles it. Whether Fox is an exception is **[To verify]**. Aji uses the first of these
that works:

1. **Capture directly**, if Fox turns out to keep drawing while minimised.
2. **Keep Fox behind other windows.** When Fox is minimised during sync, the sync line offers "Keep
   syncing in the background". Aji then restores Fox without giving it focus and puts it behind every
   other window, where it can be captured. A "do this every time" choice is remembered. Fox is then
   out of the way but not minimised: it can be seen where no other window covers it.
3. **Pause.** Sync says Fox is minimised and catches up when Fox is back. The title should still be
   readable **[To verify]**, so the line can say how many moves are waiting. A long pause becomes one
   jump in the game, by section 4.

Seen in the VM on 2026-12-17, still to confirm on the PC: minimised, Fox gave no picture by any of the
three methods, and its title still counted the moves. Kept behind other windows, it was read by all
three. So step 1 fails and steps 2 and 3 work.

Step 2 is the only thing Aji ever does to Fox's window, and only after the owner asks for it.
**[Proposed]** Moving Fox off the screen would hide it completely, but a crash of Aji would leave it
lost there. The probe tests it for information; it is not the plan. Its first try on a real Fox did
leave it there: a maximised window's placement does not change when it moves, and putting the
placement back did not move it. Putting a window back now also restores its place on the screen.

### 7. Messages and interface

Names are proposals; they follow section 5.3 of the live games plan.

- `SyncWindows` lists Fox windows. `SyncStart { window, expectedRevision }` starts.
  `SyncKeepBehind` does step 2 of section 6. The follow's stop request and state event are shared by
  Yike and Fox.
- `AppInfo` gains a `boardSync` flag, so the interface shows sync only where the machine running Aji
  supports it. A remote client (Phase 3) sees the synced game like any other game.
- A setting turns board sync on and off (charter R5). See section 9 for its default.

"Sync Fox" (同步野狐) is in the game menu, beside the live games item. With one Fox game window it
starts at once; with several it lists their titles; with none it says what to open. While following,
one line shows under the header, the same line for Yike and Fox:

```
 ● Syncing Fox    move 87    2 s ago              [Go to last move]  [Stop]
 ‖ Fox is minimised, 3 moves waiting  [Keep syncing in the background]  [Stop]
 ! Cannot read the board     last good move 87                       [Stop]
```

The look of this line and the "new move" marker goes to the owner as a mockup before it is built.

### 8. The experiment on the PC

Charter risk R6 asks for a small experiment before board sync is built. A small Windows program,
`aji-sync-probe`, records one Fox game window. It tells the owner what to do, step by step, and takes
about 30 minutes:

1. Watch a live game, or play the owner's own game, for about 15 minutes.
2. Cover the window completely for a few moves, then minimise it. The probe itself then tries "behind other windows" and "off the
   screen", and puts the window back.
3. Look back some moves, try out a few moves or open a variation, and return to the live game.
4. Change to another game in the same window, if Fox allows it.

It saves each changed picture from every method, the titles and the window states, to a folder on the
PC. The owner copies that folder to the Mac. The first method records only the board; the other two
can include names and chat, so the folder stays private.

**Checking without labelling by hand.** The owner also saves the game from Fox as an SGF file.
Replaying it gives the true position behind every picture. If Fox cannot save the game
**[To verify]**, pictures are checked by eye.

**Building it.** The probe is built on the Mac with the free `mingw-w64` linker from Homebrew and the
`x86_64-pc-windows-gnu` Rust target. This was tried on 2026-12-16 and works, and the same setup lints
the whole workspace as Windows code.

| Result | What happens |
|---|---|
| No wrong position accepted, and at least 95% of steady pictures accepted, on Fox's default board and the owner's own | Build sync |
| Reads well on some boards only | Build it for those, and say which |
| Wrong positions get through | Stop, and come back to the owner with what failed |
| No method reads a fully covered window correctly | Stop, and come back to the owner |
| The title carries no move number or state | Come back to the owner: section 4 depends on it |
| Minimised fails but "behind other windows" works | Use step 2 of section 6 |
| Both fail | Use step 3 of section 6 |

### 9. Fair play and Fox's terms

- The owner asked on 2026-12-17 to sync the owner's own game as well as watched games. Aji accepts a
  window whose title says 对弈中 (playing), follows it like a watched game, and stays read-only: it
  never places a move in Fox or sends it a click or key. The owner knows live analysis against a real
  person may breach fair-play rules. **[Decided 2026-12-17]**
- The live games plan notes that Fox's user agreement (7.2(4), 7.2(6)) bans unauthorised third-party
  tools, and making or distributing them. Sync reads only the screen and the window title and leaves
  Fox's client and network alone, but the clause is broad and may still cover it. That concerns the
  owner both as a Fox user and as the publisher of Aji.
- Board sync ships in Aji's public releases, turned off until the user turns it on in Settings, with
  a note about Fox's terms beside the switch. **[Proposed. The owner approved the design as a whole on
  2026-12-16 and can still change this before a release carries it]**

## Failure cases

| Case | Behaviour |
|---|---|
| A dialog or another game element covers the board inside Fox | The picture is rejected; the line says the board cannot be read |
| The window is resized or moved to a screen with another scale | The grid is searched again; the game is kept |
| Fox closes | The follow ends and the game stays |
| A Fox update renames its windows | No window is found; the message says this Fox version may not be supported |
| Fox runs as administrator and cannot be captured | One message that says so |
| The PC sleeps and wakes | Capture restarts, then catches up by section 4 |
| KataGo is busy | Capture does not wait for analysis; the newest position is analysed first |

## Order of work

| | Step | Done when | Needs |
|---|---|---|---|
| S0 | Windows CI works again, on its own branch from local `main` | All CI jobs pass, and a manual run builds the Windows installer | The owner's OK to push |
| S1 | The probe, then the reader tested on its recordings | The table in section 8 has an answer | About 30 minutes of the owner's time on the PC |
| S2 | Following, with Yike as the source | M1's exit checks in the live games plan pass on the Mac | The live panel branches merged. **Built 2026-12-17** on `feat/live-follow`; checked against a real broadcast, the owner's checks of the live-follow design section 8 still to run |
| S3 | Sync in Aji, run on the Mac from recordings | A recorded game plays through with every move right | S1's answer and S2. **Built 2026-12-17** on `feat/fox-sync` before the PC recording, at the owner's choice (plan `docs/superpowers/plans/2026-12-17-fox-sync.md`); see "S3 as built" |
| S4 | Acceptance on the PC | The list below | S0 and S3 |

S1's probe goes out first, because it decides whether the rest is worth building. S2 can be built
while the owner records.

S0 starts from local `main`, not `origin/main`, so that Windows also checks the newer code. Pushing it
publishes the commits that are only local today. Three failures are known:

- `alive` in `crates/aji-manager/tests/common/fake.rs` exists only for Unix, so `install_job.rs` does
  not compile on Windows.
- `a_burst_of_30_positions_in_300ms_sends_at_most_4_queries` in `crates/aji-engine/tests/engine.rs`
  expects 30 sleeps of 9 ms to end within 400 ms, while Windows usually rounds a short sleep up to
  about 15.6 ms.
- `recorded_files_that_went_missing_are_installed_again` in `install_job.rs` failed once (23 November)
  with "Access is denied" and passed the next day.

More may appear once the tests compile.

**S3 as built (2026-12-17).** The tracker follows section 4's table, with two additions the
plan records: a jump it cannot order becomes one *position* step (setup stones), and the line
starts only once whose turn it is is known. On the two VM recordings it tracked the watch step,
moves 89 to 121, as 32 single moves with no position step; a minimise of 7 moves, and a return from
looking back, each became one position step; another game in the same window became "another game
in Fox". `syncStart` on the first recording opened the game and synced it. Still to verify: live
capture of a real Fox game (the VM had no game open), the PC, and "no wrong position" against Fox's
SGF (S4).

**Acceptance on the PC:**

- A whole game is watched with every move right, each shown within 2 seconds of Fox showing it.
- It keeps up while Aji or another window covers Fox.
- Minimising Fox does what section 6 promises for the method found.
- Looking back and trying moves in Fox adds nothing to Aji's game.
- The owner explores a variation while moves arrive, and loses nothing.
- Aji syncs a game the owner is playing as it does a watched game, read-only.
- Stopping leaves an ordinary game that asks to be saved, saves, and reopens.

## Tests

- **Reader:** pictures drawn by the tests themselves, in several sizes, scales and board colours, with
  marks, covered areas and noise. The real recordings stay on the owner's machines, and a local-only
  test runs over them when an environment variable names the folder.
- **Titles:** the forms in "How LizzieYzy does it", checked against the probe's own log, and titles
  that cannot be read. A title that says 对弈中 is accepted like one that says 观战中, and a title
  that changes to 对弈中 does not stop the follow.
- **Tracker:** each row of section 4's table, captures, ko, a title that changes before its stone, and
  a random game replayed with dropped samples. A steady covered board whose title number rises must
  add nothing.
- **Session:** the four undo cases and the unsaved rule of section 5, for both sources.
- **Windows access:** CI compiles it and lists windows. Capturing Fox is checked on the PC.
- **Interface:** both locales, and the follow line in each state.

## Changes to the charter once approved

- 7.8: the board sync row moves out of Phase 6 and points here. Tygem, Sina, the dragged frame, macOS
  and Linux stay in Phase 6.
- Section 6 (the architecture diagram) and section 11: `aji-sync` loses "(Phase 6)".
- Section 9, R6: points to section 8's result.

## Left to the builder

Module layout in `aji-sync`, thresholds and the exact image steps, the format of the recordings,
message names, the wording of messages in both locales, and the split into commits.
