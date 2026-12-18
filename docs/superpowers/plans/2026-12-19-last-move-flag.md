# The Last Move Flag Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** When the last stone shows a move number, mark it with a small rimmed flag on the board at its upper left instead of the hidden dot.

**Architecture:** The flag's geometry and drawing live in a new pure module, `src/board/lastMoveFlag.ts`, and its rim colour is board data in `styles.ts`. `BoardCanvas` decides which last move is numbered (today `MainBoard` makes that decision only to hide the dot), hides the dot for it and hands the point to `drawEditOverlay`, which draws the flag on the same layer as the numbers.

**Tech Stack:** TypeScript, React 19, Canvas 2D, Vitest with jest-canvas-mock, Skia (`@napi-rs/canvas`) screenshot tests.

**Spec:** [docs/superpowers/specs/2026-12-19-last-move-flag-design.md](../specs/2026-12-19-last-move-flag-design.md). Mockups: [last-move-flag.html](../../design/mockups/last-move/last-move-flag.html), row B2.

## Global Constraints

- Branch `feat/last-move-flag` (from `main`); Conventional Commits; no new dependencies.
- No new colour: the fill is the board's `ink.mark`; the rim is paper `#FDF6E3` on honey, kaya and printed, and `#1A1A1A` on walnut, graphite and ink.
- Shape: right angle 0.5 spacing left of and above the point's centre in screen space, legs 0.3 spacing along the screen's axes, long side facing the stone.
- Rim: a stroke drawn under the fill, 3 CSS px on a main board (`Math.min(3, 0.1 * spacing)`), round joins.
- No interface text changes, so no locale changes.

## Review Focus

1. A last move on the top-left point with coordinates hidden, on 5×5 to 19×19 boards: the flag stays whole inside the canvas (Task 1 test).
2. A rotated or flipped board: the flag stays at the screen's upper left of its stone (Task 1 test).
3. A markup mark on the numbered last stone: neither flag nor dot, as the dot behaves today (Task 2 test).
4. A try-out move as the last move: its try-out number earns the flag like a main-line number (Task 2 test).
5. A hovered line or numbers that leave the last stone out (renumbering inside a branch gives some stones no number): no flag, and the dot shows when the stone has no number (Task 2 tests).

---

### Task 1: The flag's shape, ink and drawing

**Files:**
- Create: `src/board/lastMoveFlag.ts`
- Create: `src/board/lastMoveFlag.test.ts`
- Modify: `src/board/styles.ts` (`BoardInk`, `LIGHT_INK`, `DARK_INK`, walnut's ink)
- Modify: `src/board/styles.test.ts` (the three ink equality tests)

**Interfaces:**
- Produces: `BoardInk.flagRim: string`.
- Produces: `export interface FlagShape { corner: Point; leg: number; rim: number }` (CSS px; `corner` is the right angle's vertex).
- Produces: `export function lastMoveFlag(g: BoardGeometry, point: Point): FlagShape`.
- Produces: `export function drawLastMoveFlag(ctx: CanvasRenderingContext2D, g: BoardGeometry, point: Point, ink: BoardInk): void`. It draws in CSS px, so the caller sets the device-pixel transform first, as `drawEditOverlay` already does.

- [ ] **Step 1: Write the failing tests**

In `styles.test.ts`, add `flagRim` to the expected inks: `flagRim: '#1A1A1A'` in the graphite and ink test, `flagRim: '#FDF6E3'` in the honey test, and walnut becomes `{ ...light, mark: '#f3efe4', badgeOutline: '#f3efe4', flagRim: '#1A1A1A' }`.

In `lastMoveFlag.test.ts`, with `s = g.spacing` and `at = gridPosition(g, point)`:

```ts
it('sits at the upper left of its point, 0.3 spacing long', () => {
  const g = boardGeometry(400, 19);
  const f = lastMoveFlag(g, { x: 3, y: 3 });
  const at = gridPosition(g, { x: 3, y: 3 });
  expect(f.corner.x).toBeCloseTo(at.x - 0.5 * g.spacing);
  expect(f.corner.y).toBeCloseTo(at.y - 0.5 * g.spacing);
  expect(f.leg).toBeCloseTo(0.3 * g.spacing);
});

it('stays at the screen upper left of its stone on a rotated or flipped board', () => {
  // For each orientation 0 to 7: corner === gridPosition(g, point) - 0.5 spacing on both axes.
});

it('clears its own stone and the three stones up and left of it', () => {
  // Vertices: corner, corner + (leg, 0), corner + (0, leg). Each is farther than
  // g.stoneRadius from the centres at, at - (s, 0), at - (0, s) and at - (s, s);
  // the long side's midpoint, corner + (leg / 2, leg / 2), is farther than g.stoneRadius from at.
});

it('has a 3 px rim on a main board and a thinner one on a small board', () => {
  expect(lastMoveFlag(boardGeometry(868, 19), { x: 3, y: 3 }).rim).toBe(3);
  const small = boardGeometry(200, 19);
  expect(lastMoveFlag(small, { x: 3, y: 3 }).rim).toBeCloseTo(0.1 * small.spacing);
});

it('stays whole inside the canvas at the top-left point with coordinates hidden', () => {
  // For boardSize in [5, 9, 13, 19] and cssSize in [200, 868]:
  // const g = boardGeometry(cssSize, boardSize, false); const f = lastMoveFlag(g, { x: 0, y: 0 });
  // expect(f.corner.x - f.rim / 2).toBeGreaterThanOrEqual(0); and the same for y.
});

it('strokes the rim in the rim ink, then fills in the mark ink', () => {
  // On a jest-canvas-mock context: the draw calls are ['stroke', 'fill'] in that order;
  // the events set strokeStyle to BOARD_STYLES.honey.ink.flagRim, fillStyle to
  // BOARD_STYLES.honey.ink.mark, lineWidth to the shape's rim and lineJoin to 'round'.
});
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `pnpm vitest run src/board/lastMoveFlag.test.ts src/board/styles.test.ts`
Expected: FAIL, `lastMoveFlag` cannot be imported and the ink tests miss `flagRim`.

- [ ] **Step 3: Implement**

In `styles.ts`, add `flagRim` to `BoardInk` with a doc comment (the rim round the last-move flag, opposite to `mark`): `'#FDF6E3'` in `LIGHT_INK`, `'#1A1A1A'` in `DARK_INK`, and `flagRim: '#1A1A1A'` in walnut's ink override. In `lastMoveFlag.ts`, `lastMoveFlag` offsets `gridPosition(g, point)` in screen space, so orientation needs nothing more. `drawLastMoveFlag` builds the triangle path (corner, corner + (leg, 0), corner + (0, leg)), strokes it with `lineWidth = rim`, `lineJoin = 'round'` and `strokeStyle = ink.flagRim`, then fills it with `ink.mark`, inside `save()` and `restore()`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `pnpm vitest run src/board/lastMoveFlag.test.ts src/board/styles.test.ts`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src/board/lastMoveFlag.ts src/board/lastMoveFlag.test.ts src/board/styles.ts src/board/styles.test.ts
git commit -m "feat(board): draw a rimmed flag for the last move"
```

### Task 2: Show the flag on a numbered last move

**Files:**
- Modify: `src/board/badges.ts` (`drawEditOverlay`)
- Modify: `src/board/BoardCanvas.tsx` (the numbered last move, `visibleLastMove`, the editing layer's effect)
- Modify: `src/layout/MainBoard.tsx:332-342` (the `lastMove` prop)
- Test: `src/board/BoardCanvas.test.tsx`

**Interfaces:**
- Consumes: `drawLastMoveFlag(ctx, g, point, ink)` from Task 1.
- Produces: `drawEditOverlay(ctx, view, stones, badges, tryout, numbers = [], marked?, flag: Point | null = null)`, a new last parameter.
- Changes: `BoardCanvas`'s `lastMove` is now always the game's last move (or `null` while a line shows); `BoardCanvas` itself hides the dot of a numbered last stone.

- [ ] **Step 1: Write the failing tests**

In `BoardCanvas.test.tsx`, beside the existing "the last-move dot gives way to a mark" test, with a black stone at `{ x: 1, y: 1 }` on a 9×9 board and `lastMove: { type: 'play', x: 1, y: 1 }`. The stone layer is `container.querySelectorAll('canvas')[1]`; the editing layer is `container.querySelector('canvas[data-layer="editing"]')`. Numbers are drawn with `fillText`, so the editing layer's `fill` calls count the flag alone.

```ts
it('a numbered last move gets the flag instead of the dot', () => {
  // numbers={[{ point: { x: 1, y: 1 }, n: 7 }]}
  // stone layer: 0 fill calls; editing layer: 1 fill and 1 stroke call.
});

it('a last move without a number keeps its dot and gets no flag', () => {
  // a white stone at { x: 2, y: 2 } and numbers={[{ point: { x: 2, y: 2 }, n: 6 }]} only
  // stone layer: 1 fill call; editing layer: 0 fill calls.
});

it('a try-out number flags the last move too', () => {
  // tryoutNumbers={[{ point: { x: 1, y: 1 }, n: 1 }]}
  // stone layer: 0 fill calls; editing layer: 1 fill call.
});

it('a mark on the numbered last stone hides both the flag and the dot', () => {
  // numbers as in the first test, marks={[{ point: { x: 1, y: 1 }, mark: { kind: 'cross' } }]}
  // stone layer: 0 fill calls; editing layer: 0 fill calls.
});

it('a hovered line shows no flag', () => {
  // numbers as in the first test, variation={{ numbers: [], newest: null }}
  // no canvas[data-layer="editing"] in the container.
});
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `pnpm vitest run src/board/BoardCanvas.test.tsx`
Expected: FAIL in the first and third new tests (the dot still draws, no flag fills). The other three already hold today and guard the change.

- [ ] **Step 3: Implement**

- `drawEditOverlay`: after the numbers and the try-out rings, before the badges, call `drawLastMoveFlag(ctx, g, flag, ink)` when `flag` is set and its point is not in `marked`.
- `BoardCanvas`: a memoised `numberedLast: Point | null`, the last move's point when `lastMove` is a play whose point is in `numbers` or `tryoutNumbers`. `visibleLastMove` is also `null` when `numberedLast` is set. Pass `numberedLast` as `drawEditOverlay`'s `flag` and add it to that effect's dependencies.
- `MainBoard`: pass `lastMove={line ? null : (snapshot?.lastMove ?? null)}` and update its comment (the line hides the game's last move; `BoardCanvas` hides the dot of a numbered stone).
- Board screenshots and copies need nothing: `snapshotImage.ts` stacks the board's live canvases, the editing layer included.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `pnpm vitest run src/board/BoardCanvas.test.tsx src/board/badges.test.ts`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src/board/badges.ts src/board/BoardCanvas.tsx src/board/BoardCanvas.test.tsx src/layout/MainBoard.tsx
git commit -m "feat: flag the last move when it shows a move number"
```

### Task 3: Screenshots, the app check and the documents

**Files:**
- Modify: `src/board/screenshots.test.ts`
- Create: `src/board/__screenshots__/last-move-flag-honey@2x.png`, `src/board/__screenshots__/last-move-flag-graphite@2x.png`
- Modify: `docs/superpowers/specs/2026-11-19-aji-ui-design.md:137` (section 5.2's last-move line)
- Modify: `docs/superpowers/specs/2026-12-19-last-move-flag-design.md` (Status, and a **Built** section)

**Interfaces:**
- Consumes: `drawEditOverlay`'s `flag` parameter from Task 2.

- [ ] **Step 1: Add the two screenshot tests**

Both on `parse(SAMSUNG_58)` at `CSS_SIZE`, `dpr: 2`, with `render(view, stones, null, null, overlay)` where `overlay` calls `drawEditOverlay(ctx, view, stones, [], [], numbers, undefined, flag)`:
- `last-move-flag-honey@2x`: honey, slate stones, `numbers` `[{ point: { x: 3, y: 15 }, n: 57 }, { point: { x: 7, y: 1 }, n: 58 }]`, `flag` `{ x: 7, y: 1 }` (a white stone).
- `last-move-flag-graphite@2x`: `style: 'graphite'`, `'flat'` stones, `numbers` `[{ point: { x: 7, y: 1 }, n: 58 }, { point: { x: 3, y: 15 }, n: 59 }]`, `flag` `{ x: 3, y: 15 }` (a black stone).

- [ ] **Step 2: Write the baselines and look at them**

Run: `UPDATE_SCREENSHOTS=1 pnpm vitest run src/board/screenshots.test.ts -t "last-move flag"`, then open both PNGs.
Expected: each flag matches the mockup's B2 row: a dark flag with a paper rim on honey, a light flag with a black rim on graphite, at the stone's upper left, the number whole.

- [ ] **Step 3: Run the screenshot suite without updating**

Run: `pnpm vitest run src/board/screenshots.test.ts`
Expected: PASS, with no other baseline changed (`git status` shows only the two new PNGs under `__screenshots__`).

- [ ] **Step 4: Check the app in the browser**

Run `pnpm dev`, open `http://localhost:1420/?scenario=analysing`, open `samsung-30-final-2.sgf`, set move numbers to the last 10 in settings, and step through the game. Expected: the last stone has the flag and no dot; with move numbers off it has the dot and no flag; hovering a candidate shows the line without a flag; on 石墨 the flag is light with a dark rim. Check once at phone width (375 × 812) too.

- [ ] **Step 5: Update the documents**

Interface design 5.2: the last move is marked with a small dot in the centre of the stone, or, when the stone shows a move number, with a rimmed flag at its upper left ([last move flag design](2026-12-19-last-move-flag-design.md)). The design: Status becomes "Approved by the owner on 2026-12-19 and built on `feat/last-move-flag`", and a **Built** section records the checks run and anything that differed from the design.

- [ ] **Step 6: Run every check**

Run: `pnpm lint && pnpm typecheck && pnpm test`
Expected: all pass.

- [ ] **Step 7: Commit**

```bash
git add src/board/screenshots.test.ts src/board/__screenshots__ docs/superpowers/specs
git commit -m "test: pin the last move flag in screenshots and record it as built"
```
