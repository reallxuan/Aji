# Filter and sort a player's archive Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** After a player is chosen on the history side of the live panel, fetch that player's whole game list in the background and let the owner filter it by text and years and order it by date.

**Architecture:** Frontend only. A pure filter module (`src/live/archiveFilter.ts`) does filtering and ordering. The live store keeps a per-player archive cache and a loading loop over the existing `getLiveHistory`. The panel shows progress, the filter controls, the count and retry.

**Tech Stack:** React, TypeScript, zustand, react-i18next, Tailwind, Vitest and Testing Library.

**Spec:** `docs/superpowers/specs/2026-12-14-history-filter-design.md`

## Global Constraints

- No Rust change and no new transport request or response: the loop calls `getLiveHistory(transport, pid, start)` from `src/transport/api.ts`.
- One request at a time, no added delay.
- Every user-visible string goes through i18n, in both `src/locales/zh-CN.json` and `src/locales/en.json`, in the same change. Never use the middle dot "·" in interface text.
- `live.loadMoreGames` and `loadMoreHistory` are removed.
- Tests run with `npx vitest run --exclude '.claude/**' --exclude 'node_modules/**'` (a stale worktree under `.claude/` breaks plain `npm test`).
- Conventional Commits, ending with the `Co-Authored-By` line the session uses.

## Review Focus

1. Leaving a player mid-load and coming back: the list must not skip or repeat a page, and the other player's late answer must never show. Pinned in Task 1.
2. A source whose `more` never turns false (or repeats rows): loading must stop. Pinned in Task 1.
3. Years that arrive late in the loading must not be cut off by the default range: defaults are open ends. Pinned in Task 1.
4. A failure part-way: loaded rows stay filterable, 重试 resumes at the failed offset. Pinned in Tasks 1 and 2.
5. The open game filtered out: it stays open and keeps its highlight when it shows again. Covered by keeping `openedHistory` untouched; no new code.

---

### Task 1: Filter function and archive loading in the store

**Files:**
- Create: `src/live/archiveFilter.ts`, `src/live/archiveFilter.test.ts`
- Modify: `src/live/liveStore.ts`, `src/live/liveStore.test.ts`

**Interfaces:**
- Produces, in `archiveFilter.ts`:
  - `type ArchiveOrder = 'newest' | 'oldest'`
  - `interface ArchiveFilter { text: string; from: number | null; to: number | null; order: ArchiveOrder }` (`null` is an open end, shown as 全部)
  - `const OPEN_FILTER: ArchiveFilter` = `{ text: '', from: null, to: null, order: 'newest' }`
  - `gameYear(game: LiveHistoryGame): number | null`: the first four characters of `date` when all are digits, else `null`
  - `archiveYears(games: LiveHistoryGame[]): number[]`: distinct years, newest first
  - `isFiltering(filter: ArchiveFilter): boolean`: true when trimmed text is non-empty or either end is set
  - `filterArchive(games: LiveHistoryGame[], filter: ArchiveFilter): LiveHistoryGame[]`
- Produces, in `liveStore.ts`:
  - state fields: `history: LiveHistoryGame[]` (shown player, source order), `historyTotal: number`, `historyComplete: boolean` (replaces `historyMore`), `historyBusy: boolean` (the loop runs for the shown player), `historyError: string | null`, `archiveFilter: ArchiveFilter`
  - `choosePlayer(transport, who): Promise<void>`: shows `who`, resets text and years and keeps order, and loads the archive (resolves when the loop stops)
  - `searchPlayers(transport, name)`: as now, but a single hit goes through `choosePlayer`
  - `leavePlayer(): void`: what 换棋手 does: stops the shown loop and clears the shown player and games
  - `retryArchive(transport): Promise<void>`: resumes the shown player's loop from its next offset
  - `setArchiveFilter(patch: Partial<ArchiveFilter>): void`
  - `resetLiveStore()` also clears the archive cache

- [ ] **Step 1: Write the failing filter tests** in `archiveFilter.test.ts`:
  - text "spring" matches an event "Spring Cup", text " PARK " matches white "Park Junghwan", text matching nothing returns `[]`, empty text returns all
  - `from: 2010, to: 2012` keeps 2010, 2011, 2012 and drops 2009 and 2013; `from: 2012, to: 2010` gives the same result
  - a game with date `''` or `'unknown'` is kept with both ends `null` and dropped when either end is set
  - `order: 'newest'` sorts by date descending, `'oldest'` ascending; two games with the same date keep their input order in both orders; undated games come last in both orders
  - `archiveYears` returns `[2012, 2010]` for dates 2010, 2012, 2010 and an undated one
  - `isFiltering(OPEN_FILTER)` is false; with `text: '  '` false; with `from: 2010` true

- [ ] **Step 2: Run them and see them fail** (module missing).

- [ ] **Step 3: Implement `archiveFilter.ts`.** Sort with a copy and a stable sort on the date string; undated go after the dated ones.

- [ ] **Step 4: Run them and see them pass.**

- [ ] **Step 5: Write the failing store tests** in `liveStore.test.ts`, replacing the "load more history" test. Use a fake transport that answers `livePlayerGames` from a per-pid table keyed by `start`, and a gated variant for the race tests:
  - choosing a player requests `start` 0, 2, 4 for pages of 2, 2 and 1 rows with `total: 5` and `more` true, true, false; afterwards `history` holds all 5 in source order, `historyComplete` is true, `historyBusy` is false
  - a page with no rows stops the loop even with `more: true`; a page whose rows are all already held stops it too
  - the next `start` adds the rows the page returned: page 0 returns `[g1, g2]`, page 2 returns `[g2, g3]` (one duplicate), so the third request is `start: 4`
  - leave mid-load: choose A (gated at `start: 2`), choose B; release A's answer; B's `history` holds only B's games; then choose A again: it requests A's next offset, not 0, and A's list has no repeated or missing page
  - back to a complete player: no request is sent, the list shows at once
  - failure: page 2 throws `liveUnavailable`; `history` keeps page 0's rows, `historyError` is `'liveUnavailable'`, `historyBusy` false; `retryArchive` clears the error and requests `start: 2`
  - `choosePlayer` resets `text`, `from` and `to` and keeps `order`
  - `leavePlayer` clears `player` and `history`; a late answer after it changes nothing shown

- [ ] **Step 6: Run them and see them fail.**

- [ ] **Step 7: Implement the store.** Keep a module-level `Map<string, Archive>` with `{ games, total, nextStart, complete, error }` and a `historyGeneration` counter of its own. The loop, for the entry of `who`:

```ts
while (!entry.complete) {
  const start = entry.nextStart;
  const page = await getLiveHistory(transport, who.pid, start); // on throw: entry.error = code; show if mine; stop
  if (start === entry.nextStart) {
    const before = entry.games.length;
    entry.games = appendUnique(entry.games, page.games);
    entry.total = page.total;
    entry.nextStart = start + page.games.length;
    if (!page.more || page.games.length === 0 || entry.games.length === before) entry.complete = true;
  }
  if (mine !== historyGeneration) return; // the answer stays in the cache only
  set({ history: entry.games, historyTotal: entry.total, historyComplete: entry.complete });
}
```

Remove `loadMoreHistory` and `historyMore`.

- [ ] **Step 8: Run the store and filter tests, then typecheck.** `npx vitest run src/live --exclude '.claude/**'` passes, `npm run typecheck` passes except for `LivePanel.tsx` references fixed in Task 2 (fix those references minimally here if typecheck must be clean to commit).

- [ ] **Step 9: Commit** `feat: load a player's whole archive and filter it in the store`.

### Task 2: Filter controls and progress in the panel

**Files:**
- Modify: `src/live/LivePanel.tsx`, `src/live/LivePanel.test.tsx`, `src/locales/zh-CN.json`, `src/locales/en.json`

**Interfaces:**
- Consumes: everything Task 1 produces.

- [ ] **Step 1: Add the strings** under `live` in both locales, removing `loadMoreGames`:

| key | zh-CN | en |
|---|---|---|
| `archiveFilter` | 比赛或棋手 | Competition or player |
| `yearFrom` | 起始年份 | From year |
| `yearTo` | 结束年份 | To year |
| `yearAll` | 全部 | All |
| `yearRange` | 至 | to |
| `order` | 排序 | Order |
| `orderNewest` | 新到旧 | Newest first |
| `orderOldest` | 旧到新 | Oldest first |
| `archiveProgress` | 正在载入 {{loaded}} / {{total}} | Loading {{loaded}} of {{total}} |
| `matches_one` / `_other` | 筛出 {{count}} 盘 | {{count}} game matches / {{count}} games match |
| `matchesPartial_one` / `_other` | 筛出 {{count}} 盘（已载入 {{loaded}} / {{total}}） | {{count}} game matches ({{loaded}} of {{total}} loaded) / {{count}} games match ({{loaded}} of {{total}} loaded) |
| `noMatch` | 没有符合条件的对局。 | No games match. |
| `retry` | 重试 | Retry |

- [ ] **Step 2: Write the failing panel tests** (update `historyAnswer` to answer `more: false`):
  - while a gated second page is out, a `progressbar` named by `live.archiveProgress` has `aria-valuenow` 1 and `aria-valuemax` 2; it is gone once the list is complete
  - typing in the box labelled "Competition or player" hides non-matching rows and shows "1 game matches"; with a page still out it shows the partial form
  - choosing a "From year" hides older games; the year options are 全部 plus the years present, newest first
  - choosing "Oldest first" reverses the rows
  - a filter matching nothing shows "No games match."
  - a failed page shows the error alert and a Retry button; pressing it requests the failed offset
  - after 换棋手 and choosing a player again, the text box is empty and the order select still reads "Oldest first"
  - no "Load more games" button exists

- [ ] **Step 3: Run them and see them fail.**

- [ ] **Step 4: Implement the panel.** Under the player header: the progress bar while `historyBusy && !historyComplete` and no error; the error alert with a Retry button when `historyError` is set with a player shown; the text box; the two year selects with 至 between and the order select on one row; the count line when `isFiltering`; the no-match text when filtering leaves nothing. Rows come from `useMemo(() => filterArchive(history, archiveFilter))`. Selects reuse the look of `infoInputClass` from `src/panel/ResultField.tsx` (import it or match it). 换棋手 calls `leavePlayer()`. The filter controls show once `history.length > 0`.

- [ ] **Step 5: Run the panel tests, the locale parity test, lint and typecheck.** `npx vitest run src/live src/i18n --exclude '.claude/**'`, `npm run lint`, `npm run typecheck` all pass.

- [ ] **Step 6: Commit** `feat: filter and sort a player's archive in the live panel`.
