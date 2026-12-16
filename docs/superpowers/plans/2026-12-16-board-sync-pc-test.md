# Board sync: the PC test Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Windows program the owner runs beside Fox that records what Aji would see, and a board reader that turns those recordings into a yes or no for building sync.

**Architecture:** A new crate, `crates/aji-sync`, with no dependency that compiles C. Everything but the window access is plain Rust that runs on the Mac: pictures, Fox's titles, finding the grid, reading stones, and the recording format. `aji-sync-probe` (Windows) writes recordings; `aji-sync-check` (any OS) reads them and reports.

**Tech Stack:** Rust 2024, `png`, `serde`, `serde_json`, and the `windows` crate 0.62 behind `cfg(windows)`.

**Status (2026-12-16):** Tasks 1 to 6 are built on `feat/board-sync`. The reader read a real Fox board, from a picture in a public bug report, completely and at seven display scales; that picture is not in the repository. Fox itself has not been tried yet.

`tests/windows_access.rs` ran in a Windows 11 for Arm VM on the Mac ("Running Windows code in a VM on the Mac" in `docs/development.md`) and passed three runs out of four:
- The first run failed at "behind": after the window came back from minimised, `Surface` gave a blank picture for 10 seconds. It ran while, or just after, the guest tools changed the display driver. Thirteen more runs, and a diagnostic of the same steps that counted repaints, did not show it again, so the cause is unknown. Watch for it in the PC test.
- `GraphicsCapture` failed after a minimise in some runs ("the board is outside its window"). Logging showed why: a frame taken while the window was minimised, its title bar alone, arrived after the window was back, and a window that does not change sends no newer one. It now refuses a frame that is not the window's size and starts one new session; the test requires a method that read once to keep reading, failed one run in four before the change, and passed ten in a row after it.
- `Surface` still reads a window moved off the screen, so that rung of the minimised ladder works for a window that draws itself as the test's does.

Fox runs in that VM too, through Windows' own emulation, and the probe recorded its first game there: the watch step only, 8.5 minutes of a live game from move 89 to 121, with Windows set to Chinese for non-Unicode programs. The titles read right. Two gaps in the reader showed, and both are fixed, with a third drawn look in the tests (`Look::Raised`):
- Fox's raised white stones turn a warm grey on their far side, darker than its bright wood, so no white stone was read. A white stone may now also be a pixel far less coloured than the wood (at most 45% of its colour) and not dark.
- The highlight of its raised black stones covers about a tenth of their middle and was taken for a mark, so the last move could not be told. The usual share a stone may have is now up to 12%.

After the fixes, `aji-sync-check` read 57 of 57 steady pictures with `Surface`, 47 of 47 with `PrintWindow` and 59 of 62 with `GraphicsCapture`. The recording was made by the probe built before the `GraphicsCapture` fix above. The four pictures not read came within six seconds of each other while Fox's window changed size: the board was cut off, and the reader refused them. The two methods other than `Surface` are sampled every 2 seconds, so they can be one sample behind the title. Each of the 32 changes `Surface` saw was one new stone at the marked last move and nothing else, and every reading had the move number less 4 stones (no captures in that stretch); the other two methods saw the same moves, twice two at once between their samples. There is no SGF yet, so "nothing wrong" is not proven. The other seven steps, and the PC, are still to do.

A second recording in the VM, on 2026-12-17, ran steps 2 to 8 with the fixed probe (the cover and the minimising done by small scripts in the VM, steps 6 to 8 by the owner). Every steady picture was read in "covered", "behind", "look-back" and "try-out", and in "next-game" all but those of Fox's lobby while it changed games. Minimised, no method gave a picture. Looking back gave the same readings as the live game had at each move. Step 5 then showed a bug: Fox was maximised, and `restore` left it off the screen, since a maximised window's placement does not change when it moves. `Placement` now keeps the window's place on the screen too, and `restore` moves it back; the window test covers a maximised window, failed before the change and passed six times after it, and a rerun of step 5 on Fox brought it back. The window test also lets a method that read once retry for the usual wait, since one run had a blank frame right after a restore.

The probe's closing "Press Enter" sometimes needed two or three presses, since the line went to the thread that reads every other line; it now waits on that thread. The CI fixes of S0 still need a push.

**Spec:** `docs/superpowers/specs/2026-12-16-board-sync-design.md`. This plan covers S0 and S1. S2 (following), S3 (sync in Aji) and S4 (acceptance) get their own plans once S1 has an answer.

## Global Constraints

- `aji-sync` depends on `aji-core` and on no other workspace crate, and on nothing that compiles C.
- Read-only: no click, key or move is ever sent to Fox. The probe moves Fox's window only in the step that says so, and always puts it back.
- No code, threshold, colour or pattern from LizzieYzy or either readboard. Facts about Fox come from the design's "How LizzieYzy does it".
- Recordings stay private: nothing is uploaded, no real recording enters git, and only the board is saved, never names or chat.
- A doubtful picture is rejected whole.
- New dependencies need a licence `deny.toml` allows.
- Repository text is English. The programs' console text is English too; they are development tools, not part of Aji.
- Every task ends with `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, the same clippy with `--target x86_64-pc-windows-gnu`, and the crate's tests.

## Review Focus

1. Another window covers part of the board, and the picture is steady: it must be rejected, not read as empty points. Pinned in Task 3.
2. Every capture is black or one flat colour (a method that does not work): reported as blank, never as a board. Pinned in Tasks 1 and 4.
3. The probe is closed with Ctrl+C or the window's close button while Fox is moved: Fox goes back where it was. Pinned in Task 5 (placement round trip) and Task 6 (the handler).
4. Windows display scaling of 125% or 150%, and a Fox that does not handle scaling itself: the picture holds the whole board. Pinned in Task 5.
5. A small Fox window, about 20 pixels between lines: the board is still read. Pinned in Tasks 2 and 3.

## S0: Windows CI (built on `fix/windows-ci`)

Done on 2026-12-16: the three known failures, and `docs/development.md` on linting Windows code from a Mac. It is finished when a push shows every CI job green, which needs the owner's OK to push.

---

### Task 1: The crate, pictures and Fox's titles

**Files:**
- Create: `crates/aji-sync/Cargo.toml`, `src/lib.rs`, `src/picture.rs`, `src/title.rs`
- Modify: `Cargo.toml` (workspace members)

**Interfaces, produces:**
- `Picture { width: u32, height: u32, rgb: Vec<u8> }` with `new(width, height, rgb) -> Option<Picture>` (`None` when the length is wrong or a side is 0), `from_bgrx(width, height, &[u8]) -> Option<Picture>`, `pixel(x, y) -> [u8; 3]`, `crop(x, y, width, height) -> Option<Picture>`, `is_blank() -> bool`, `load_png(&Path) -> io::Result<Picture>`, `save_png(&Path) -> io::Result<()>`
- `enum GameState { Watching, Playing, Over, Unknown }`
- `enum FoxTitle { Room { room: String, state: GameState, number: Option<u32>, result: Option<String> }, Record { number: Option<u32>, total: Option<u32> } }`
- `title::parse(&str) -> Option<FoxTitle>`

- [x] **Step 1: Write the failing tests.** Titles, each from the design: the watching one is room `43581号`, `Watching`, number 89; the playing one is room `23|890号`, `Playing`, number 3; the finished one is `Over`, number 308, result `白 中盘胜`; the record one is number 6 of 44; `CChessboardPanel`, `""` and `野狐围棋` are `None`; a room title without a number has `number: None`. Pictures: `from_bgrx` swaps the channels; a PNG round trip is equal; an RGBA PNG loads; `crop` past the edge is `None`; an all-black picture and one flat colour with ±3 noise are blank; a drawn board is not.
- [x] **Step 2:** `cargo test -p aji-sync`: fails to compile.
- [x] **Step 3:** Implement.
- [x] **Step 4:** `cargo test -p aji-sync`: passes. Then the checks in Global Constraints.
- [x] **Step 5:** Commit `feat(sync): add the aji-sync crate with pictures and Fox's titles`.

### Task 2: Finding the grid

**Files:**
- Create: `crates/aji-sync/src/grid.rs`, `crates/aji-sync/tests/common/mod.rs` (draws test boards)

**Interfaces:**
- Produces: `Grid { size: BoardSize, left: f32, top: f32, step_x: f32, step_y: f32 }` with `point(Point) -> (f32, f32)`; `grid::find(&Picture) -> Vec<Grid>`, likeliest first (stones can hide an outer line, and only reading tells then)
- Produces, for tests: `draw(&Scene) -> Picture` with `Scene { size, step: f32, margin: f32, stones: Vec<(Color, Point)>, numbers: Vec<(Point, u32)>, last: Option<Point>, look: Look, noise: u8 }` and `enum Look { Flat, Shaded }`. `Flat` is what Fox looks like: stones that touch, with a thin dark outline.

Approach: count, for each column and row, the pixels darker than both sides a few pixels away (a thin dark line); take the peaks; choose the board size, first and last line whose evenly spaced comb matches the most peaks, allowing a line to be missing where stones hide it.

- [x] **Step 1: Write the failing tests.** `draw` boards of 19, 13 and 9 with a step of 20, 28.3 and 46.7 and find each within 0.1 steps at all four corners; the same with the 58-move Samsung position; the same with noise 6; `None` for a flat colour, for random noise, and for text-like stripes of uneven spacing; Aji's own screenshots `empty-9`, `empty-13`, `empty-19`, `samsung-58@1x`, `set-walnut-slate`, `set-graphite-flat` in `src/board/__screenshots__/` are found with the right size.
- [x] **Steps 2 to 5:** Fail, implement, pass, commit `feat(sync): find the board's grid in a picture`.

### Task 3: Reading the stones

**Files:**
- Create: `crates/aji-sync/src/read.rs`

**Interfaces:**
- Consumes: `Picture`, `Grid`, `draw`
- Produces: `Reading { size: BoardSize, stones: Vec<Option<Color>>, marked: Vec<Point>, last: Option<Point> }` (`stones` row by row, like `Board::stones`); `enum Doubt { Blank, NoGrid, Outside, Point(Point) }`; `read::read(&Picture, &Grid) -> Result<Reading, Doubt>`; `read::read_board(&Picture) -> Result<(Grid, Reading), Doubt>`

Approach: each point is compared with the bare board at the centres of the four cells around it, which no stone reaches. The ring between 0.33 and 0.43 steps from the point decides its colour, since numbers and marks stay inside it. Between neighbouring empty points the grid line must be visible, or the board is hidden. A stone is marked when its inside differs from the other stones of its colour. `last` is the one marked stone; several marked stones do not tell.

- [x] **Step 1: Write the failing tests.** The Samsung position reads exactly in both looks and at steps 20, 28.3 and 46.7; an empty board reads empty; a full-corner fight with 200 random stones reads exactly, for 50 seeds; `last` is found for a dot, a red number and a blue number on both colours; 15 numbered stones give 15 `marked`; a white, a black and a grey window over the left third, and over one corner of 4 by 4 points, are each rejected; a half-transparent stone is never read as a stone; a picture drawn half with move 57 and half with move 58 is either rejected or reads as one of the two; Aji's `samsung-58@1x`, `samsung-58@2x` and `set-walnut-slate` screenshots read as the Samsung position.
- [x] **Steps 2 to 5:** Fail, implement, pass, commit `feat(sync): read stones and marks from a picture`.

### Task 4: Recordings, and the program that checks them

**Files:**
- Create: `crates/aji-sync/src/recording.rs`, `crates/aji-sync/src/check.rs`, `crates/aji-sync/src/bin/aji-sync-check.rs`

**Interfaces:**
- Consumes: `read_board`, `title::parse`, `aji_core::game::Game`
- Produces: `enum Method { Surface, GraphicsCapture, PrintWindow }`; `enum WindowState { Normal, Minimised, Gone }`; `Entry { at_ms: u64, step: String, method: Method, window: WindowState, title: String, picture: Option<String>, error: Option<String> }`, one JSON line each in `recording.jsonl`; `Recorder::create(&Path) -> io::Result<Recorder>`; `Recorder::add(&mut self, Sample) -> io::Result<bool>` with `Sample { at_ms, step: &str, method, window, title: &str, picture: Result<Picture, String> }`, which writes only when something changed since that method's last entry; `Recorder::finish(self, at_ms) -> io::Result<()>`; `check::check(&Path, Option<&Game>) -> io::Result<Report>`, where `Report` implements `Display`

A picture is *steady* when it stayed for at least 400 ms. For each step and method the report counts pictures, steady ones, blank ones, those read, and the reasons for doubt. With an SGF it also counts, for steady pictures that were read: right (the position at the title's move number), another position of the game (and by how many moves), and wrong (no position of the game, listed with the picture's name). It ends with the gate: 0 wrong and at least 95% of steady pictures read, in the step named `watch`.

- [x] **Step 1: Write the failing tests.** Adding the same sample twice writes one entry and one PNG; a changed title alone writes an entry without a new PNG; a cut-off last line is skipped and the rest is read; a synthetic recording of the first 30 Samsung moves passes the gate; one altered stone makes one wrong picture and fails it; blank pictures are counted as blank; a title one move ahead of the board is "another position, 1 move behind".
- [x] **Steps 2 to 5:** Fail, implement, pass, commit `feat(sync): record Fox's board and check recordings`.

### Task 5: Fox's window on Windows

**Files:**
- Create: `crates/aji-sync/src/windows.rs` (`cfg(windows)`), `crates/aji-sync/src/windows/capture.rs`, `crates/aji-sync/tests/windows_access.rs`

**Interfaces, produces:**
- `struct Target { process: &'static str, class: &'static str, board_title: &'static str }`, `const FOX: Target` = `foxwq`, `#32770`, `CChessboardPanel`
- `find(&Target) -> Vec<GameWindow>`, minimised windows included; `GameWindow::title() -> String` (the nearest window around the board whose title `title::parse` knows, else the outermost one's), `state() -> WindowState`, `size() -> (u32, u32)`
- `Capturer::new(GameWindow)`, `Capturer::capture(&mut self, Method) -> Result<Picture, String>`; every method returns only the board
- `placement() -> Result<Placement, String>`, `keep_behind()`, `move_off_screen()`, `restore(&Placement)`

Measure and copy inside the window's own scaling mode (`SetThreadDpiAwarenessContext` with the window's context), so a Fox that does not handle scaling is copied whole.

- [x] **Step 1: Write the tests.** They open a window of their own with a child titled as the board, painted with a drawn Samsung position, on its own thread. `find` returns it and its title parses; `Surface` reads as the Samsung position when the window is plain, and when another window covers it; `state` is `Minimised` after minimising, and `find` still returns it; after `keep_behind` the state is `Normal`, the window in front has not changed, and `Surface` reads it; `restore` gives back the placement; a destroyed window is `Gone` and `capture` is an error. `GraphicsCapture` and `PrintWindow` may be unavailable on a CI machine, so their result is printed and only checked when they return a picture that is not blank.
- [x] **Step 2:** Implement. On the Mac: `cargo clippy --target x86_64-pc-windows-gnu -p aji-sync --all-targets -- -D warnings`. The tests themselves run on CI's Windows, after a push.
- [x] **Step 3:** Commit `feat(sync): find and capture Fox's board window on Windows`.

### Task 6: The recording program

**Files:**
- Create: `crates/aji-sync/src/bin/aji-sync-probe.rs`
- Modify: `docs/development.md`

**Interfaces, consumes:** everything above.

The program lists Fox's game windows, asks which one, and makes a folder `fox-recording-<seconds since 1970>` beside itself. Each step says what to do and waits for Enter; `s` skips it. Steps, with the names used in the recording:

| Name | What it asks | Ends |
|---|---|---|
| `watch` | Watch or play a game as usual | Enter, about 15 minutes |
| `covered` | Cover Fox completely with another window, for at least two moves | Enter |
| `minimised` | Minimise Fox, for at least two moves | Enter |
| `behind` | Nothing. The program brings Fox back behind the other windows | 30 s |
| `off-screen` | Nothing. The program moves Fox off the screen, then puts it back | 30 s |
| `look-back` | Step back some moves in Fox, wait, return to the live game | Enter |
| `try-out` | Try some moves or open a variation in Fox, wait, return | Enter |
| `next-game` | Open another game in the same window | Enter |

`Surface` runs five times a second and the other two methods every two seconds. While recording, one line shows the title's move number and what the reader makes of the newest picture, so a capture that does not work is noticed on the spot. The last message asks the owner to save the game from Fox as SGF into the folder.

- [x] **Step 1:** Implement, with a console handler that restores Fox's placement on Ctrl+C and on closing.
- [x] **Step 2:** On other systems the program says it is for Windows and exits with code 2. Test: `cargo run -p aji-sync --bin aji-sync-probe`.
- [x] **Step 3:** Add "Board sync: recording Fox" to `docs/development.md`: building the probe on the Mac, running it on the PC, and `cargo run --release -p aji-sync --bin aji-sync-check -- <folder> [game.sgf]`.
- [x] **Step 4:** `cargo build --release --target x86_64-pc-windows-gnu -p aji-sync --bin aji-sync-probe`; the program imports no DLL that a plain Windows 10 lacks.
- [x] **Step 5:** Commit `feat(sync): add the Fox recording program`.

### Then: the owner's session, and the answer

With the recording on the Mac, `aji-sync-check` fills the table in the design's section 8. The result goes into the design and the charter's R6, and decides the plans for S2 and S3.
