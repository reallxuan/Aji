# Live games: older broadcasts and the player archive: design

- Date: 2026-12-11
- Status: Built on `feat/live-history`. What is in the build is at the end.
- Placement: the history slice of M2 in [the live games plan](../plans/2026-12-04-live-games.md), after
  [the live list design](2026-12-04-live-games-list-design.md).
- Inputs: the list design, the live-source research, and the probes recorded here.
- **[Decided]** marks the owner's choice, **[Proposed]** the designer's calls.

## Why

The live panel lists one page of rooms: today's broadcasts and the ones that just ended. It can open
a finished room, but there is no way to reach an older broadcast, and no way to ask for a player's
games. The owner asked for both on 2026-12-11: page back through older broadcasts, and search the
player archive for historical records. **[Decided]**

The data is already public and reachable:

- The signed live list pages back with its `p` parameter. On 2026-12-11, `p=500` still returned
  official rooms dated 2025-12-11, 20 per page, and `golive/dtl?id=177959` (2025-12-12) still
  returned that room's whole SGF and metadata. The list is offset-paged, so new rooms arriving while
  the owner reads can repeat an entry; the client drops duplicates by id.
- Yike's player database answers anonymously:
  - `player_name_search?key=<name>` returns prefix matches, `{name, pid}`.
  - `game_search_player?pid=<pid>&start=<offset>` returns `total` plus 20 games per page, newest
    first. Ke Jie's archive held 939 games, back to 2008.
  - `game_sgf?gid=<id>` returns the whole SGF and the metadata beside it.
  - The database's SGF is `(;EV[];B[pd];...)`: the root has an empty event and nothing else. The
    players, ranks, komi, result and date are in the JSON, so they are put into the root before the
    game is opened. Without that, the board would open with no names, komi or result.

The player database needs no signature and accepted Aji's own user agent on 2026-12-11. Only games
that the archive already publishes are read; the search is driven by a name the owner types, so Aji
never enumerates ids or scans the site.

## Goals

- The live tab has a page-back control: "Load older" adds the next page, 20 rooms at a time, and
  disappears when the source has no older page.
- The history tab searches a player by name, lists that player's archive (event, players with ranks,
  date, result), and pages through it. One click opens a game as the current game, with the same
  guard, analysis and warnings as opening a file.
- No key, no login and no configuration: the live list reuses the key the source already reads from
  Yike's own bundle, and the player archive needs none.
- Failures stay local: no player found, no game record, no answer each get one message, and the other
  tab keeps working.

## Non-goals

- Searching by event, date range or tournament. The player database only searches by player name.
- Importing Eweiqi or Cyberoro archives. They remain Phase 6 candidates.
- Bulk download or pre-fetching a player's whole archive. Each page is fetched when the owner asks
  for it.
- Yike's commentary and win rates.

## Decisions

| # | Decision | Choice |
|---|---|---|
| 1 | Older broadcasts | `Request::LiveList` takes an optional 1-based `page`; `Response::LiveList` carries `more`. `more` follows the raw 20-row page, because the football filter can leave fewer Go rooms **[Proposed]** |
| 2 | The archive's entry point | A player-name search, not an event search: the only archive endpoint is per player. Prefix matches are shown; an exact name sorts first; a single result opens that player's games directly **[Proposed]** |
| 3 | Archive paging | `start` is an offset (0, 20, 40, ...); `more` is `start + games.len() < total`. The client asks for the next offset after the games it holds **[Proposed]** |
| 4 | Opening an archived game | The SGF's empty root is replaced by `GM[1]FF[4]CA[UTF-8]SZ[19]KM[..]PB[..]PW[..]RE[..]DT[..]EV[..]` and the moves are kept as they came. No `RU` or `HA` is invented; komi comes from the archive **[Proposed]** |
| 5 | Football and other filters | The history path adds no filter: a player's archive is Go games already. The live list keeps its `official=1` and football filters **[Proposed]** |
| 6 | The id types | `PlayerId` and `GameId` are decimal, at most ten digits, like `RoomId`. A hex pid from a player page is rejected before a request **[Proposed]** |

## Shape

```
Request::LiveList{page?}            -> Response::LiveList{games, more}
Request::LiveSearchPlayers{name}    -> Response::LivePlayers{players}
Request::LivePlayerGames{pid, start}-> Response::LiveHistory{total, games, more}
Request::LiveOpen{id, revision?}    -> Response::Game
Request::LiveHistoryOpen{gid, revision?} -> Response::Game
```

- `crates/aji-live/src/lib.rs`: `PlayerId`, `GameId`, `PlayerHit`, `HistorySummary`, `HistoryPage`,
  `LivePage`, and `HistoryRecord` with `sgf_with_metadata`.
- `crates/aji-live/src/yike.rs`: `YikeSource::{list, search_players, history, history_record}`,
  `parse_players`, `parse_history`, `parse_history_record`, and the SGF-root merge. The list's URL is
  now built per page; the three player endpoints are unsigned.
- `src-tauri/src/protocol.rs`: the four requests and three responses above, `LivePlayer`,
  `LiveHistoryGame`, and `liveNoPlayer`.
- `src-tauri/src/service.rs`: `live_list(ctx, page)`, `live_search_players`, `live_player_games`,
  `live_history_open`, and a shared `open_sgf` that `live_open` now uses too.
- Frontend: two tabs in `src/live/`. The live tab keeps the list, refresh and "Load older"; the
  history tab has the player search, the player list, the games and "Load more games".

## Failures, and what each says

| Cause | Code | The interface |
|---|---|---|
| The name search finds nobody | none | "No player found." |
| The archive has no games for a player | none | "No public games for this player." |
| A pid or gid that is not a decimal id | `liveNoPlayer` / `liveNoGame` | One message |
| The archive has no SGF for a game | `liveNoGame` | One message, the game stays as it was |
| No answer, an HTTP error, HTML where JSON was expected | `liveUnavailable` | "The source did not answer" and a retry |

## Legal and usage note

The live list keeps its existing signed, read-only treatment. The player archive is public and
anonymous; Aji reads one page when the owner searches and one SGF when the owner opens a game, and
never walks ids. It keeps the source's own metadata (`EV`, players, result) in the saved game so the
record still says where it came from, and it does not rehost anything.

## Tests

- The crate parses recorded answers for the player search, the page of archive games and one archive
  SGF, and checks the merged root's properties, the move count and SGF escaping.
- The live list's page request and `more` flag are checked where the response is parsed.
- The panel tests cover: the list and its order, "Load older" appending without duplicates, the
  player search with several matches, the single-match shortcut, "no player found", and opening an
  archived game through the guard.

## Built

- `crates/aji-live`: the four source methods, `LivePage`, the three history parsers, the SGF merge,
  three new fixtures (`players-ke-jie.json`, `history-ke-jie.json`, `history-game.json`) and the
  tests; 19 tests in the crate's integration file.
- `src-tauri`: the protocol types and messages, the service handlers, the shared `open_sgf`, and the
  regenerated `src/transport/generated/` types.
- Frontend: the two-tab panel, the API calls, the `openLiveHistory` action, both locales, the error
  code list and the tests.

## Known limitation

The archive's search is by player name only. A page can repeat an entry when the live list shifts
under an offset page; the client drops duplicates by id but cannot recover a skipped entry. The
archive's SGF does not name a ruleset, so a Japanese-rules game opens with Aji's default rules
unless the owner changes them; komi and the players are kept from the archive.
