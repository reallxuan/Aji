# Live games: a dockable live panel: design

- Date: 2026-12-14
- Status: Built on `feat/live-panel`. What is in the build is at the end.
- Placement: follows [the live list design](2026-12-04-live-games-list-design.md) and
  [the history design](2026-12-11-live-game-history-design.md). It changes where the live list
  lives and how it looks. The backend requests stay as they are.
- Inputs: the owner's review of the current panel on 2026-12-14 and the mockups made for it
  (current state, A header button, B dockable panel, C full view, plus a watching strip).
- **[Decided]** marks the owner's choice, **[Proposed]** the designer's calls.

## Why

The live list sits too deep. To reach it the owner clicks the game title (which reads as the
players' names and gives no hint of live games), then 实时职业棋局, then a game in a 27rem
popover. That is three clicks to a game, and the list cannot be seen while a game is on the
board. The owner's complaint on 2026-12-14 was this depth. **[Decided]**

The owner picked direction B from the mockups: live games become a panel in the layout, like
候选, 波动, 分支 and 评论. With the panel on screen, a game is one click away, and the list stays
beside the board while the owner watches. **[Decided]**

## Goals

- A `live` panel kind in the layout system. Like the other panels, it can be tabbed, dragged,
  hidden, and shown again from 视图.
- The panel is in the default preset, so a new install or a layout reset shows it, and a saved
  layout that is still the default gains it when read. **[Decided]**
- The game menu's 实时职业棋局 shows the panel and brings it to the front. An owner whose saved
  layout predates the panel gets it with one click, and it then stays in their layout.
  **[Decided]**
- The 27rem popover goes away. There is one live list, in the panel. **[Decided]**
- While the panel is on screen, its list refreshes every 10 seconds. **[Decided]** The rest of the
  refresh behaviour, below, is the designer's.
- The rows are easier to scan: they are grouped by status, live games come first with a red pulse,
  and the game on the board is highlighted.

## Non-goals

- Following a game's new moves (M1's follow loop, plan item L7). The panel refreshes the list of
  rooms, not the open game's record. Opening a room still loads its record once.
- The watching strip from the mockups (a 弈客直播 line under the header with 在弈客打开). It fits
  any direction and can come later, mostly with M1.
- Directions A and C (a header button, a full page). Not chosen.
- Any change to the backend requests, their signing, or the history search's three steps
  (search, pick a player, list games). The history tab is restyled, not rethought.
- Putting the panel into presets other than the default.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| A | A live button in the panel header that opens a wider popover | Smallest change, two clicks to a game, but the list still disappears while watching |
| **B** | **A dockable panel in the layout system** | **One click to a game while the panel is shown, and the list stays visible; a new panel kind touches presets, validation and the narrow frame** |
| C | A full-page live view, like settings | Most room for history search, but the biggest change, and it hides the board while browsing |

The owner chose B. **[Decided]**

## Decisions

| # | Decision | Choice |
|---|---|---|
| 1 | Where the panel goes by default | The default preset's tab group becomes 候选 波动 评论 分支 直播. In the wide default (`wideDefaultLayout`), 直播 joins the record group after 分支 and 评论. Other presets are unchanged **[Decided: default preset; Proposed: exact slots]** |
| 2 | Saved layouts | When a stored layout is read, one whose preset is still `default` and which lacks `live` gets 直播 added at the end of its tab group (the record group in the wide form, after 分支 and 评论). Its preset stays `default`, so the wide two-column form keeps drawing. A `custom` layout is never changed. This cannot undo a choice: hiding any panel makes a layout `custom`, so a `default` layout without `live` can only be one saved before the panel existed **[Decided]** |
| 3 | The game menu item | 实时职业棋局 (radio icon) calls `openLivePanel()`, modelled on `openConsole()`: if the panel is shown, select its tab; if not, `showPanel` it. In the narrow frame, it selects the panel's tab. The popover, `useLivePanelStore` and the live branch of `GameMenu`'s `Popover` are removed **[Decided: show the panel; Proposed: mechanics]** |
| 4 | Refresh interval | Every 10 s while the panel is mounted and the window is visible (`document.visibilityState`). There is no request while the tab is in the background of its group, while the panel is hidden, or while the window is hidden. Becoming visible again triggers one refresh straight away **[Decided: 10 s; Proposed: visibility rules]** |
| 5 | Refresh failures | A failed automatic refresh keeps the rows on screen and shows one muted line (the existing error text) above the list. Consecutive failures double the interval, up to 2 minutes, and a success resets it. The 刷新 button always fetches at once **[Proposed]** |
| 6 | Older pages and refresh | An automatic refresh fetches page 1 only. It replaces the rows it covers (status, moves, result) and puts new rooms on top, but keeps the older rows the owner has loaded with 加载更早, and the page counter stays where it was. A room that was on page 1 and is missing from the new page 1 is dropped, unless it came from an older page the owner loaded. The manual 刷新 resets to page 1, as today **[Proposed]** |
| 7 | Grouping | Rows are grouped under 进行中, 未开始 and 已结束, each with its count, in the order the source returned them within a group. Grouping uses the existing `status`; no new field **[Proposed]** |
| 8 | Row layout | A three-column row. Left: the status (a red pulse and 直播中, the start time for an upcoming game, the date for a finished one). Middle: "黑 对 白" in medium weight, with the event in a muted line under it. Right: the move count for a live game, the date for an upcoming one, the result for a finished one. `relayedBy` moves to the row's tooltip (`title`) **[Proposed]** |
| 9 | The game on the board | The panel remembers the id of the room it last opened, together with the `GameSnapshot.gameRevision` that open produced (not `revision`, which changes on every edit), so `openLive` and `openLiveHistory` return it. While the current snapshot still has that game revision, the row is highlighted (a faint red background and a red left edge). Opening anything else ends the highlight. History games are highlighted the same way in the history tab **[Proposed]** |
| 10 | Tab dot | The panel's tab label shows a small red dot while the last list the panel fetched had a live game. Before the first fetch in a session the dot does not show. The dot comes from a small store that the panel writes and `TabRow` reads, so it also shows while the tab is in the background **[Proposed]** |
| 11 | Live and history switch | A segmented control (直播 历史棋谱) at the top of the panel, with 刷新 beside it on the live side. The selected side, the search text, the chosen player and the loaded rows survive switching between tabs in a group, because they live in the store, not in component state **[Proposed]** |
| 12 | Minimum size | 260 x 200: as wide as 候选 (260 x 160), and a little taller so a group heading and two rows fit **[Proposed]** |
| 13 | Narrow and phone frames | No special case: `NarrowFrame` already lists every visible panel as a tab. The refresh follows the same mounted-and-visible rule **[Proposed]** |

## Shape

- `src/layout/model.ts`: `PanelKind` and `PANEL_KINDS` gain `live`. `MIN_SIZES` gains its entry.
  `registry.tsx` gains its `PanelSpec` with `labelKey: 'layout.panels.live'` and
  `hideable: true`.
- `src/layout/validate.ts`: after reading a `default` layout, add `live` to its tab group if it is
  missing (decision 2). `validateLayout` stays total: it never throws.
- `src/layout/presets.ts`: the default preset and `wideDefaultLayout` place `live` as in
  decision 1. `wideTabs.record` (in `model.ts`, `selectTab` and `validateLayout`) also accepts
  `live`, or selecting 直播 in the wide default would do nothing. Preset and validation tests are
  updated.
- `src/live/`:
  - `liveStore.ts` (replaces `livePanelStore.ts`) holds the list, the page, `more`, the history
    search state, the chosen side, the opened id with its revision, and the "has a live game"
    flag.
  - `LivePanel.tsx` becomes the panel body: the segmented switch, the grouped list, the history
    side, and a `useLiveRefresh` hook that runs the 10 s timer under the rules in decisions 4 to 6.
  - `openLivePanel.ts` is the menu's entry point (decision 3).
- `src/panel/GameMenu.tsx`: the live popover branch goes; the menu item calls `openLivePanel()`.
- `src/panel/TabRow.tsx`: shows the dot for `live` (decision 10).
- Locales, both `zh-CN` and `en`: `layout.panels.live` (直播 / Live), `live.group.live`,
  `live.group.upcoming`, `live.group.finished`, and `live.liveNow` (直播中 / Live now). No middle
  dot anywhere; the parity test covers the new keys.
- The backend, the transport requests and the generated types do not change.

## Tests

- Layout: the default preset and the wide default hold `live` in the right group. A stored
  `default` layout without `live` gains it in its tab group and stays `default`, in both the single
  and the wide form, and its selected tab is kept. A stored `custom` layout without `live` is
  unchanged. `showPanel` and `hidePanel` round-trip `live`.
- Menu: 实时职业棋局 shows a hidden panel, selects it when it is in a background tab, and selects
  its tab in the narrow frame. No popover opens.
- Refresh, with fake timers: one fetch on mount, one every 10 s, none while
  `visibilityState` is `hidden`, one at once on becoming visible, backoff on failure up to 2
  minutes and reset on success, no fetch after unmount.
- Merge: an automatic refresh updates page-1 rows and keeps rows from older pages; 刷新 resets.
- Rows: grouping and counts, the per-status left and right columns, the highlight for the opened
  room and its removal when another game opens, and the tab dot.
- The existing LivePanel tests move over: search, picking a player, archive paging, errors.

## Builder's latitude

The exact spacing, colours within the theme tokens, the pulse animation, the empty and loading
states' wording beyond the existing strings, and the test file layout are the builder's.

## Built

- Layout: the `live` panel kind (260 x 200), its place in the default and wide default presets,
  `wideTabs.record` accepting `live`, and the read-time upgrade of stored `default` layouts.
- `src/live/liveStore.ts` and `src/live/useLiveRefresh.ts`: the list, history and opened-game state,
  the 10 s refresh with its backoff, and the page-1 merge. A manual 刷新 is never skipped: it starts a
  new generation, and any response from an older one (an automatic refresh or a load-older) is
  dropped when it lands. 刷新 is disabled only while a manual refresh is in flight, so an automatic
  refresh never blocks it.
- `src/live/LivePanel.tsx`: the panel body, with grouped rows, the highlight and the segmented
  switch. `openLive` and `openLiveHistory` return the opened game revision.
- `src/live/openLivePanel.ts`, the game menu item, and the dot on the live tab. The popover and
  `livePanelStore.ts` are gone.

## Known limitations

- While older pages are loaded, a room that new rooms push from page 1 to page 2 is dropped until
  the next 刷新, and rows from older pages never refresh their status, so an old row loaded while
  live keeps its pulse (and the tab dot) until 刷新. Live rooms sit on page 1, so this is rare.
- Overlapping history requests (a fast 换棋手) can still land out of order, as before this change.
- Choosing 实时职业棋局 brings the tab forward but leaves keyboard focus where it was.
- The refresh pause relies on the web view reporting `visibilitychange` when the window is hidden;
  the tests cover it in jsdom only.
