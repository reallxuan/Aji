# Dockable live panel Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Move the live games list out of the game-menu popover into a dockable `live` panel that is in the default layout, refreshes every 10 s while on screen, and is reached from the game menu in one click.

**Architecture:** A new `PanelKind` `live` in the layout model, placed in the default preset and added to stored default layouts when they are read. The list's state moves from component state into a zustand store (`src/live/liveStore.ts`) with transport-taking actions, so it survives tab switches; a hook runs the 10 s refresh while the panel is mounted and the window is visible. The menu item calls `openLivePanel()`, modelled on `openConsole()`.

**Tech Stack:** React 19, TypeScript, zustand, react-i18next, Tailwind, Vitest with Testing Library.

**Spec:** `docs/superpowers/specs/2026-12-14-live-panel-design.md` (decision numbers below refer to its table).

## Global Constraints

- Every user-visible string goes through i18n; add each key to both `src/locales/zh-CN.json` and `src/locales/en.json` in the same task.
- Never use the middle dot "·" in interface text. `src/i18n/parity.test.ts` checks the locales.
- Commits follow Conventional Commits, on branch `feat/live-panel`, ending with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Fold a fix into the unpushed commit it belongs to.
- No backend, transport request or generated-type change.
- Refresh interval 10 000 ms; backoff doubles per consecutive failure, capped at 120 000 ms; a success resets it.
- Minimum panel size `{ width: 260, height: 200 }`.
- Before each commit: `npm run typecheck`, `npm run lint`, and `npm test` all pass.

## Review Focus

1. A stored `default` layout from an older version that has no tab group holding 分支 or 评论 (for example, one saved before M3): 直播 must still be added somewhere sensible and the layout must stay `default`. Pinned in Task 1.
2. The panel is switched to a background tab while a list request is in flight: the result must still land in the store, and no timer may keep running after unmount. Pinned in Task 2.
3. The window is hidden for an hour and shown again: exactly one immediate request, not a burst of queued ones. Pinned in Task 2.
4. The owner opens a live room, then plays tryout moves or edits: the row stays highlighted (game revision unchanged). Opening a file ends it. Pinned in Task 3.
5. A refresh returns a room that the owner had already loaded from an older page: it must show once, in its page-1 position. Pinned in Task 2.

---

### Task 1: The `live` panel kind in the layout

**Files:**
- Modify: `src/layout/model.ts` (`PanelKind`, `PANEL_KINDS`, `Layout.wideTabs.record` type)
- Modify: `src/layout/constants.ts` (`MIN_SIZES`)
- Modify: `src/layout/registry.tsx` (new `PanelSpec`)
- Modify: `src/layout/presets.ts` (default preset tab group; `wideDefaultLayout` record kinds)
- Modify: `src/layout/validate.ts` (`wideTabs.record` reading; add `live` to stored default layouts)
- Modify: `src/layout/ops.ts` (`selectTab` records `live` in `wideTabs.record`)
- Modify: `src/live/LivePanel.tsx` (export a `LivePanel` wrapper for the registry)
- Modify: `src/locales/zh-CN.json`, `src/locales/en.json` (`layout.panels.live`: `直播` / `Live`)
- Test: `src/layout/validate.test.ts`, `src/layout/ops.test.ts`, `src/layout/presets.test.ts` (create if missing)

**Interfaces:**
- Produces: `PanelKind` includes `'live'`; `Layout['wideTabs']` is `{ analysis: 'candidates' | 'swings'; record: 'tree' | 'comments' | 'live' }`; `export function LivePanel(): ReactNode` in `src/live/LivePanel.tsx` (until Task 3 it renders the existing `LivePanelContent` with a no-op `onDone`).

- [ ] **Step 1: Write the failing tests**

In `presets.test.ts`:
- `it('puts live last in the default tab group')`: the `tabs` node in `presetLayout('default')` has kinds `['candidates', 'swings', 'comments', 'tree', 'live']`.
- `it('puts live in the wide record group')`: in `wideDefaultLayout()`, the tabs group holding `tree` has kinds `['tree', 'comments', 'live']`.
- `it('leaves the other presets without live')`: for `classic`, `minimal`, `thinking`, `four`, `panelsOf(root)` has no `live`.

In `validate.test.ts`:
- `it('adds live to a stored default layout that lacks it')`: take `presetLayout('default')`, remove `live` from its tab group, set that group's `active` to the index of `comments`; after `validateLayout(JSON.parse(JSON.stringify(it)))` the group ends in `live`, `preset` is `'default'`, and the active tab is still `comments`.
- `it('adds live to an old default layout without a record group')`: a `default` layout whose only tabs group is `['candidates', 'swings']` gains `live` at the end of that group, preset `'default'`.
- `it('adds live as a panel when a default layout has no tab group')`: a `default` layout with `header`, `winrate`, `candidates` as plain panels in the header's column gets `live` appended to that column; preset `'default'`.
- `it('leaves a custom layout without live unchanged')`: deep-equals the input.
- `it('does not add live when it is hidden')`: a `default` layout with `live` in `hidden` keeps it hidden and not in the tree.
- `it('reads live as a wide record tab')`: `wideTabs: { analysis: 'candidates', record: 'live' }` survives.

In `ops.test.ts`:
- `it('records live as the wide record tab')`: `selectTab(defaultLayout, { kind: 'live' }).wideTabs?.record === 'live'`.
- `it('hides and shows live again')`: `showPanel(hidePanel(l, live), live)` holds `live` in its old group.

- [ ] **Step 2: Run them and check they fail**

Run: `npx vitest run src/layout`
Expected: FAIL (`'live'` is not a `PanelKind`; groups lack `live`).

- [ ] **Step 3: Implement**

- Add `'live'` to `PanelKind` and `PANEL_KINDS` (after `'console'`), `MIN_SIZES.live = { width: 260, height: 200 }`, and a registry spec `{ kind: 'live', labelKey: 'layout.panels.live', hideable: true, minSize: MIN_SIZES.live, Component: () => <LivePanel /> }`.
- Default preset: `tabs(['candidates', 'swings', 'comments', 'tree', 'live'])`. `wideDefaultLayout`: `record` filters `['tree', 'comments', 'live']`.
- `validateLayout`: `record` reads `'comments'` and `'live'` as themselves, otherwise `'tree'`. Then, when `preset === 'default'` and `live` is neither in the tree nor in `hidden`, call a new private `withLive(root: SplitNode): SplitNode` in `validate.ts`. Its placement order: (1) the first tabs node holding `tree` or `comments`; (2) else the first tabs node anywhere; (3) else append a `live` panel node to the split holding the header (giving it the mean of that split's weights, as `showPanel` does). Keep `active` unchanged in cases 1 and 2.
- `selectTab`: `ref.kind === 'live'` sets `wideTabs.record` too.
- `LivePanel` wrapper in `LivePanel.tsx`.

- [ ] **Step 4: Run the layout tests and the whole suite**

Run: `npx vitest run src/layout && npm test`
Expected: PASS. Fix any existing test that pinned the old default group of four tabs.

- [ ] **Step 5: Commit**

```bash
git add src/layout src/live/LivePanel.tsx src/locales
git commit -m "feat: add a live panel to the layout and the default preset"
```

---

### Task 2: The live store and its refresh

**Files:**
- Create: `src/live/liveStore.ts`
- Create: `src/live/useLiveRefresh.ts`
- Test: `src/live/liveStore.test.ts`, `src/live/useLiveRefresh.test.tsx`

**Interfaces:**
- Consumes: `getLiveList`, `searchLivePlayers`, `getLiveHistory` from `src/transport/api.ts`; `createFakeTransport` from `src/transport/fake.ts`; `toTransportError` from `src/transport/transport.ts`.
- Produces, in `liveStore.ts`:

```ts
export type LiveSide = 'live' | 'history';
export type Opened = { id: string; gameRevision: number };
export interface LiveState {
  side: LiveSide;
  firstPage: LiveGame[];      // the latest page 1
  older: LiveGame[];          // rows from pages 2+, loaded by 加载更早
  page: number;               // highest page loaded, 1-based
  more: boolean;
  loaded: boolean;            // a list has arrived this session
  listBusy: boolean;
  olderBusy: boolean;
  listError: string | null;   // a TransportError code, translated by the view as errors.<code>
  failures: number;           // consecutive automatic-refresh failures
  name: string; players: LivePlayer[]; player: LivePlayer | null; searched: boolean;
  searching: boolean; history: LiveHistoryGame[]; historyTotal: number;
  historyMore: boolean; historyBusy: boolean; historyError: string | null;
  openedLive: Opened | null; openedHistory: Opened | null;
}
export const useLiveStore: UseBoundStore<StoreApi<LiveState>>;
export function liveRows(s: Pick<LiveState, 'firstPage' | 'older'>): LiveGame[]; // firstPage, then older minus ids already shown
export function hasLiveGame(s: Pick<LiveState, 'firstPage' | 'older'>): boolean;
export function refreshLive(transport: Transport, mode: 'auto' | 'manual'): Promise<void>;
export function loadOlderLive(transport: Transport): Promise<void>;
export function searchPlayers(transport: Transport, name: string): Promise<void>;
export function choosePlayer(transport: Transport, who: LivePlayer): Promise<void>;
export function loadMoreHistory(transport: Transport): Promise<void>;
export function resetLiveStore(): void; // tests only
export const LIVE_REFRESH_MS = 10_000;
export const LIVE_BACKOFF_MAX_MS = 120_000;
export function refreshDelay(failures: number): number; // min(10_000 * 2 ** failures, 120_000)
```

- Produces, in `useLiveRefresh.ts`: `export function useLiveRefresh(transport: Transport, enabled: boolean): void`. With `enabled` false it holds no timer and no listener.

- [ ] **Step 1: Write the failing store tests** (`liveStore.test.ts`, fake transport answering `liveList` by page)

- `auto refresh replaces page 1 and keeps older rows`: state `firstPage [a, b]`, `older [c]`, `page 2`; page 1 now answers `[d, a]` → `liveRows` ids `['d', 'a', 'c']`, `page` still 2.
- `a room missing from the new page 1 is dropped`: `firstPage [a, b]`, `older []`; page 1 answers `[a]` → rows `['a']`.
- `a room moved from an older page shows once`: `firstPage [a]`, `older [b, c]`; page 1 answers `[b, a]` → rows `['b', 'a', 'c']`.
- `manual refresh resets to page 1`: `older [c]`, `page 3` → after `refreshLive(t, 'manual')`, `older []`, `page 1`.
- `load older appends the next page without duplicates`: `page 1`, page 2 answers `[b, c]` while `firstPage [a, b]` → `older ['b','c']` stored, `liveRows` ids `['a','b','c']`, `page 2`.
- `an auto failure keeps the rows and counts`: rows kept, `listError === 'liveUnavailable'`, `failures === 1`; next success → `failures 0`, `listError null`.
- `refreshDelay`: `0 → 10_000`, `1 → 20_000`, `3 → 80_000`, `4 → 120_000`, `9 → 120_000`.
- `hasLiveGame` is false before any list and true when a row has `status: 'live'`.
- `a second refresh while one runs is skipped`: two calls in a row send one `liveList` request.
- History: `searchPlayers` with one hit chooses it and loads its games; `choosePlayer` resets and loads; `loadMoreHistory` asks with `start` equal to the games held and appends uniquely. (Move these cases from `LivePanel.test.tsx` where they test logic rather than rendering.)

- [ ] **Step 2: Run and check they fail**

Run: `npx vitest run src/live/liveStore.test.ts`
Expected: FAIL (module missing).

- [ ] **Step 3: Implement `liveStore.ts`**

Actions read and write through `useLiveStore.getState()/setState`, so a response that arrives after the panel unmounts still lands. `refreshLive` returns at once if `listBusy`. A manual failure sets `listError` but does not touch `failures`.

- [ ] **Step 4: Write the failing hook tests** (`useLiveRefresh.test.tsx`, `vi.useFakeTimers()`, a test component that calls the hook, `document.visibilityState` stubbed with `vi.spyOn(document, 'visibilityState', 'get')`)

- `fetches once on mount and every 10 s`: 1 request at mount, 2 after `advanceTimersByTime(10_000)`, 3 after another 10 000.
- `does not fetch while hidden, fetches once on becoming visible`: hidden → advance 60 000 → no new request; set visible and dispatch `visibilitychange` → exactly 1 new request; then the 10 s cadence resumes.
- `backs off after failures`: the list fails twice → the next requests come after 20 000 then 40 000; one success → back to 10 000.
- `stops after unmount`: unmount, advance 60 000 → no new request.
- `a response after unmount still lands`: unmount while a request is pending, resolve it → `useLiveStore.getState().firstPage` holds the rows.
- `does nothing while disabled`: `enabled` false → no request at mount or after 60 000; switching to true fetches at once.
- `does not double fetch on remount when a list is in flight`: unmount and remount during a pending request → still one in flight.

- [ ] **Step 5: Implement `useLiveRefresh(transport, enabled)`**

One `setTimeout` chain, not `setInterval`: after each refresh settles, schedule the next with `refreshDelay(failures)`. On mount and on each `visibilitychange` to visible: clear the timer, `refreshLive(transport, 'auto')`, then schedule. On hidden: clear the timer. Clean up the listener and timer on unmount.

- [ ] **Step 6: Run and check they pass**

Run: `npx vitest run src/live`
Expected: PASS.

- [ ] **Step 7: Commit**

```bash
git add src/live/liveStore.ts src/live/useLiveRefresh.ts src/live/*.test.ts*
git commit -m "feat: keep the live list in a store and refresh it every 10 seconds"
```

---

### Task 3: The panel body

**Files:**
- Modify: `src/live/LivePanel.tsx` (rewrite as the panel; remove `LivePanelContent`)
- Modify: `src/game/actions.ts` (`openLive`, `openLiveHistory` return the opened game revision)
- Modify: `src/locales/zh-CN.json`, `src/locales/en.json`
- Test: `src/live/LivePanel.test.tsx` (rewrite)

**Interfaces:**
- Consumes: Task 2's store and hook; `useGameStore` (`snapshot.gameRevision`).
- Produces: `openLive(ctx, id): Promise<number | null>` and `openLiveHistory(ctx, gid): Promise<number | null>`, the opened snapshot's `gameRevision`, or `null` when the guard cancelled, the open failed, or another game replaced it. `LivePanel()` from Task 1 now renders the real body.

New locale keys (both files): `live.group.live` 进行中 / Live, `live.group.upcoming` 未开始 / Upcoming, `live.group.finished` 已结束 / Finished, `live.liveNow` 直播中 / Live now, `live.hasLive` 有对局正在直播 / Games are live (used by Task 4). Keep `live.status.*` only if still referenced; otherwise remove them from both files.

- [ ] **Step 1: Write the failing tests** (render `<LivePanel />` with `renderWithGame`, `language: 'en'`, `resetLiveStore()` in `afterEach`)

- `groups rooms by status with counts`: rooms live, upcoming, finished, live → headings `Live 2`, `Upcoming 1`, `Finished 1` in that order; inside a group the backend's order.
- `shows each status's left and right columns`: a live row shows `Live now` and `156 moves`; an upcoming row shows `19:00` start text and its date; a finished row shows its date and `result` text.
- `puts the relayer in the row's title`: a row with `relayedBy: 'Kim'` has a `title` containing `Kim`.
- `highlights the room on the board`: click a row → `openLive` resolves to the new snapshot's `gameRevision` → that row has `aria-current="true"`. Then apply a snapshot with the same `gameRevision` and a higher `revision` → still current. Then apply one with a new `gameRevision` → no row current.
- `keeps the side and the search across remounts`: switch to history, type a name, unmount, mount again → the history side and the name are back.
- `shows a failed refresh above the kept rows`: rows loaded, next list fails → rows still shown and one line with the `errors.liveUnavailable` text, not `role="alert"`. With no rows, the error is `role="alert"` as today.
- `Load older` and `Refresh` buttons call the store actions (one request each, right page).
- History side keeps today's behaviours: search, single hit opens the list, pick a player, change player, load more games, empty and error states, highlight of the opened archived game.

- [ ] **Step 2: Run and check they fail**

Run: `npx vitest run src/live/LivePanel.test.tsx`
Expected: FAIL.

- [ ] **Step 3: Change `openLive` and `openLiveHistory`**

Capture `snapshot.gameRevision` inside the commit callback when `currentGame() === snapshot.gameRevision`; return it after `beforeLeaving`, else `null`.

- [ ] **Step 4: Rewrite `LivePanel`**

Full-height flex column; header row with a segmented control (`role="tablist"`, two `role="tab"` buttons 直播 / 历史棋谱) and, on the live side, 刷新. Call `useLiveRefresh(transport, side === 'live')` unconditionally (hooks cannot be called conditionally), so the history side sends no list requests. Rows follow decision 8 (three columns, `aria-current` for the highlight, red pulse for live, `title` with the relayer). After opening, store `openedLive` / `openedHistory` from the returned revision. The list scrolls inside the panel (`min-h-0 flex-1 overflow-y-auto`), not a fixed `max-h`.

- [ ] **Step 5: Run and check they pass**

Run: `npx vitest run src/live && npm test`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add src/live src/game/actions.ts src/locales
git commit -m "feat: show live games grouped by status in the live panel"
```

---

### Task 4: The menu entry and the tab dot

**Files:**
- Create: `src/live/openLivePanel.ts`
- Delete: `src/live/livePanelStore.ts`
- Modify: `src/panel/GameMenu.tsx` (remove the live popover; the item calls `openLivePanel()`)
- Modify: `src/panel/TabRow.tsx` (dot on the `live` tab)
- Test: `src/live/openLivePanel.test.ts`, `src/panel/GameMenu.test.tsx`, `src/panel/TabRow.test.tsx` (create)

**Interfaces:**
- Consumes: `currentLayout`, `setLayout` (`src/layout/useLayout.ts`); `selectTab`, `showPanel` (`src/layout/ops.ts`); `useConsoleSheet.getState().narrow` (`src/engine/openConsole.ts`) to know the narrow frame is showing; `useDeviceStore.getState().update({ narrowTab })`; `hasLiveGame` and `useLiveStore` from Task 2.
- Produces: `export function openLivePanel(): void`.

- [ ] **Step 1: Write the failing tests**

`openLivePanel.test.ts`:
- `selects live when it is a background tab`: default layout with `comments` active → after the call, the group's active panel is `live` and `preset` is still `'default'`.
- `shows live when it is hidden`: a layout with `live` in `hidden` → `live` is back in the tree.
- `adds live to a custom layout that never had it`: `live` is in the tree afterwards.
- `selects the live tab in the narrow frame`: with `useConsoleSheet.setState({ narrow: true })` → `narrowTab === 'live'` and the layout is unchanged.

`GameMenu.test.tsx`:
- `the live item shows the live panel and opens no popover`: choose 实时职业棋局 → `openLivePanel`'s effect is visible in `currentLayout()`, and no dialog or popover with the live title is in the document.
- Remove the tests of the old live popover and its exclusivity with the analysis panel.

`TabRow.test.tsx`:
- `marks the live tab while a game is live`: store with a live row → the `Live` tab contains an element labelled `Games are live`. Without one, it does not.

- [ ] **Step 2: Run and check they fail**

Run: `npx vitest run src/live/openLivePanel.test.ts src/panel/GameMenu.test.tsx src/panel/TabRow.test.tsx`
Expected: FAIL.

- [ ] **Step 3: Implement**

- `openLivePanel()`: narrow → set `narrowTab: 'live'` (add `live` with `showPanel` first if it is not in the layout); wide → `selectTab` if shown, otherwise `showPanel` then `selectTab`.
- `GameMenu.tsx`: drop `useLivePanelStore`, the two exclusivity effects, the `liveOpen` parts of `open`, `onOpenChange`, `onCloseAutoFocus` and the `PopoverContent` branch; the item's `onSelect` calls `openLivePanel()`. Delete `livePanelStore.ts`.
- `TabRow.tsx`: for `ref.kind === 'live'`, when `useLiveStore(hasLiveGame)` is true, render a 6 px red dot (`bg-engine-error`, rounded) before the label with `role="img"` and `aria-label={t('live.hasLive')}`.

- [ ] **Step 4: Run and check they pass**

Run: `npm run typecheck && npm run lint && npm test`
Expected: PASS, and `grep -rn "useLivePanelStore\|LivePanelContent" src` prints nothing.

- [ ] **Step 5: Check it in the app**

Build and run the Mac app locally (the project's exit check). Confirm: a fresh start shows 直播 as the last tab in the default layout; your existing saved layout gains it without becoming custom (the 视图 layout picker still says 默认); the list refreshes about every 10 s (watch the move count of a live room); the menu item brings the tab forward; the tab dot shows while a game is live.

- [ ] **Step 6: Commit**

```bash
git add -A src/live src/panel
git commit -m "feat: open the live panel from the game menu and mark live games on its tab"
```
