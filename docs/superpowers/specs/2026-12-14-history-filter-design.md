# Live games: filter and sort a player's archive: design

- Date: 2026-12-14
- Status: Built on `feat/history-filter`. What is in the build is at the end.
- Placement: follows [the history design](2026-12-11-live-game-history-design.md) and
  [the live panel design](2026-12-14-live-panel-design.md). It changes the history side of the live
  panel. It adds no request and no message to the transport.
- Branch: `feat/history-filter`, on top of `feat/live-panel`, which is not merged yet.

## Why

The history side lists a player's archive 20 games at a time, newest first, with a "load more"
button. On 2026-12-14 the owner searched a player's games and found no way to narrow them: no
time range, no competition, and no choice of order. A player such as Ke Jie has about 940 games,
so finding one game means pressing "load more" dozens of times and reading every row.
**[Decided]**

The source cannot filter for us. Yike's archive endpoint takes only a player id and an offset:
`game_search_player?pid=<pid>&start=<offset>` returns `total` and 20 games, newest first (see the
history design). Any filter therefore runs in Aji, over games Aji has fetched.

## Goals

- After a player is chosen, Aji fetches that player's whole game list in the background, page after
  page, and shows how far it has got. Only the list is fetched. A game's SGF is still fetched only
  when the owner opens it.
- The owner can narrow the list by text (competition or player name) and by a range of years, and
  can order it newest first or oldest first.
- The filter covers the whole archive. While the list is still loading, the panel says so, so that
  "no match yet" is never mistaken for "no such game".
- A player's list is fetched once per run of the app. Going back to a player shows the list at once.

## Non-goals

- Searching across players, or by competition without a player. The source only searches by player.
- Filtering by result (win or loss), by colour, or by exact date. The owner was offered result and
  did not ask for it.
- Fetching SGFs ahead of time, or keeping the lists on disk between runs.
- Looking for hidden filter parameters on Yike's endpoint. `home.yikeweiqi.com` was unreachable
  from the owner's network on 2026-12-14 (a proxy problem), so this could not be checked. If a
  server-side filter turns up later, it can replace the fetch-everything step without changing
  the view.

## Approaches

1. **Filter only the pages already loaded.** Cheapest: no new loading. Misleading: with 20 of 940
   games loaded, a search for a competition usually finds nothing, and the owner cannot tell
   "not there" from "not loaded yet".
2. **Fetch the player's whole list, then filter locally.** About 47 sequential requests for Ke
   Jie, a few seconds to a few tens of seconds, with a progress line. The filter is complete once
   the fetch is.
3. **Ask the source to filter.** Best if Yike has such parameters, but none are known and the host
   could not be reached to look.

The owner chose **2** on 2026-12-14. This reverses the history design's non-goal "bulk download or
pre-fetching a player's whole archive": what is fetched is still only the list of the one player
the owner chose, one request at a time. **[Decided]**

## Decisions

| # | Decision | Choice |
|---|---|---|
| 1 | Scope of the filter | The whole archive, fetched in the background after a player is chosen **[Decided]** |
| 2 | Where the loading runs | In the frontend store, calling the existing `getLiveHistory(transport, pid, start)` in a loop. No new request, response or Rust code **[Proposed]** |
| 3 | Pace | One request at a time; the next starts when the previous answer has arrived. No parallel requests and no added delay **[Proposed]** |
| 4 | Next offset and stopping | The next `start` is the previous `start` plus the number of rows that page returned (before de-duplication). Loading ends when `more` is false. A page that returns no rows, or adds no game that was not already held, pauses it, so a wrong `total` or a source that repeats itself can never loop. A paused list stays incomplete: 重试 shows, the count keeps its loaded part, and choosing the player again resumes it. A page is applied only if its `start` is still the archive's next offset, so two loops for the same player (leave and come back while a request is out) never skip a page **[Proposed]** |
| 5 | Showing rows while loading | Rows appear as pages arrive, de-duplicated by id. The "load more" button is removed **[Decided]** |
| 6 | Text filter | One text box, "比赛或棋手". A game matches when its event, black name or white name contains the text, ignoring case and surrounding spaces. Empty text matches everything. No competition drop-down: Yike's event names differ per round, so a player would have hundreds of entries **[Decided]** |
| 7 | Year filter | Two drop-downs, from and to, listing the years found in the loaded games, newest first. Each defaults to "all": an open end, not the earliest or latest year loaded so far, so years that arrive later in the loading are not cut off. If from is later than to, the range is read the other way round. A game's year is the first four characters of its date when they are digits; any other date counts as undated. Undated games are hidden only while either end of the range is set **[Decided for years; the open ends and the undated rule are Proposed]** |
| 8 | Order | A drop-down, 新到旧 or 旧到新. It orders by the game's date string (`YYYY-MM-DD`, so text order is date order). Games with the same date keep the source's order. Undated games come last in both orders **[Decided for the two orders; undated last is Proposed]** |
| 9 | Count line | While a filter is active (text, or a narrower year range), a line says how many games match, e.g. "筛出 37 盘". While the list is still loading, it also says how many are loaded, so the count is clearly partial **[Decided]** |
| 10 | Cache | In memory, per player id, for the run of the app. It keeps the games, the total, the next offset and whether the list is complete. Choosing a player whose list is complete shows it at once and sends nothing. Choosing one whose list was left part-way carries on from where it stopped **[Decided]** |
| 11 | Leaving a player | Choosing another player, starting a new search or pressing 换棋手 stops the loading for the old player after its current request. An answer for a player who is no longer shown goes into that player's cache and is never mixed into the shown list **[Proposed]** |
| 12 | Failure part-way | The rows already loaded stay and can be filtered. The error message shows with a 重试 button, which carries on from the page that failed. Loading does not retry by itself **[Proposed]** |
| 13 | Filter state across players | Text and years reset when the player changes. The order is kept for the run of the app **[Proposed]** |

## Shape

The history side, once a player is chosen, at the panel's minimum width of 260 px:

```
柯洁                        939 盘   [换棋手]
正在载入 340 / 939  ▓▓▓▓▓░░░░░
[ 比赛或棋手             ]
[ 全部 ▾ ] 至 [ 全部 ▾ ]      [ 新到旧 ▾ ]
筛出 37 盘（已载入 340 / 939）
────────────────────────────────
第26届春兰杯决赛第2局            黑中盘胜
柯洁 九段 对 申真谞 九段        2025-03-12
...
```

- The progress line is a `role="progressbar"` with `aria-valuenow` and `aria-valuemax`. It goes
  away when the list is complete, or is replaced by the error and 重试 when a page fails.
- The game that is open keeps its highlight and stays open when the filter hides its row.
- The filter rows show once the first page has arrived and the player has at least one game.
- When nothing matches, the list area says "没有符合条件的对局。", plus the loaded count while
  loading continues.
- The rows themselves look and open as they do now, including the `aria-current` highlight of the
  game that is open.

The store (`src/live/liveStore.ts`) keeps a map from player id to an archive entry
(`games`, `total`, `nextStart`, `complete`, `error`). The shown player's entry is what the view
reads. A loading generation of its own, separate from the live list's counter but built the same way, decides whether a finished request may
continue the loop for the shown player. Filtering and ordering are a pure function of the entry's
games and the filter state, kept outside the component so it can be tested on its own.

## Text

New interface strings, in both `zh-CN` and `en`, all through the i18n layer, with no middle dot:

- the text box's placeholder and label: 比赛或棋手 / Competition or player
- the year range: the open end, 全部 / All; the word between the two drop-downs, 至 / to; and labels for each drop-down
- the order: 新到旧 / Newest first, 旧到新 / Oldest first, and a label for the drop-down
- progress: 正在载入 {{loaded}} / {{total}} / Loading {{loaded}} of {{total}}
- the count: 筛出 {{count}} 盘 / {{count}} games match, with plural forms, and the loaded
  suffix
- no match: 没有符合条件的对局。 / No games match.
- retry: 重试 / Retry

`live.loadMoreGames` is removed with the button.

## Tests

- The filter function: text matches event, black and white, ignoring case and spaces; the year range
  includes both ends and works when reversed; undated games are hidden by a narrowed range and kept
  by the full one; both orders, with ties keeping the source order and undated games last.
- The loading loop with a fake transport:
  - it requests offsets 0, 20, 40 and so on until `more` is false, and the list ends complete;
  - a page with no rows stops it even when `more` is true;
  - the offset follows the rows returned, not the de-duplicated count;
  - choosing another player mid-load stops the first player's loop, and the first player's late
    answer never shows in the second player's list;
  - going back to a complete player sends no request; going back to a part-loaded one resumes at
    its next offset;
  - a failed page keeps the loaded rows, sets the error, and 重试 resumes at that page.
- The panel: the progress bar and its values; the filter rows; the count line with and without the
  loaded suffix; the no-match text; text and years reset on a player change while the order stays.
- Locale parity and the middle-dot check, as for every string change.

## Builder's latitude

- The exact layout and styling of the filter rows, within the sketch above and the panel's existing
  controls (`Button`, the panel's select style if there is one).
- Whether the text filter waits briefly after typing. With about a thousand rows it should not need
  to.
- How the archive map and its generation are arranged inside the store, as long as the decisions
  above hold.

## Built

- `src/live/archiveFilter.ts` holds the filter and the order as pure functions.
- `src/live/liveStore.ts` keeps the per-player archives and the loading loop, with a generation of
  its own for the shown player and another for player searches, so a search started while an
  earlier one is still loading a single hit's archive keeps its own "searching" state and answer.
- `src/live/LivePanel.tsx` shows the progress bar, the filter rows, the count, the no-match text and
  重试. 重试 shows whenever the shown list stopped before it was complete, by an error or a pause.
- The whole-branch review found two problems, both fixed with tests: a second search during a long
  load showed a false "no player found", and a safety stop counted as a complete list.

## Known limitations

- After a failed page, if another loop for the same player had already applied that page, the
  shown list can lag one page behind until 重试.
- An empty page overwrites the archive's `total` with whatever it carries.
- The error and 重试 sit under the search form, and keyboard focus is not moved when 重试 is pressed.
- The progress bar's label changes on every page, and the count line is not a live region.
- Ordering compares the date strings, so it relies on the source's zero-padded `YYYY-MM-DD`.
- The whole list re-renders on every page that lands.
