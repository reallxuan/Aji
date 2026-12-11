# Live games: the list of Yike rooms: design

- Date: 2026-12-04, revised 2026-12-05 and 2026-12-11
- Status: Built and merged. The owner revised decision 1 on 2026-12-05: the key is read from Yike's web
  client automatically, so there is no configuration step. On 2026-12-11 the client `version` joined the
  same read, so a Yike deploy no longer needs a manual refresh. What is in the build is at the end.
- Placement: first slice of M2 in [the live games plan](../plans/2026-12-04-live-games.md). M1 (following a
  game move by move) is not part of it.
- Inputs: the plan, [the spike note](../../../research_notes/围棋直播棋谱来源调研/yike_live_list_spike.md).
- **[Decided]** marks the owner's choices, **[Proposed]** the designer's calls.

## Why

The plan's decision L1 asked where the list of live games comes from, and offered three routes: A, Yike's own
hall page in an Aji window; B, signing requests with the key embedded in Yike's web pages; C, access granted by
Yike. The owner asked on 2026-12-04 whether Aji could read the list directly, and first chose **B2**: the same
signed requests as B, but with a key the user entered in Aji's settings, so no key ships in this repository and
the repository stays public and AGPL. **[Decided 2026-12-04]**

On 2026-12-05 the owner asked for that configuration step to go: the key is not to be entered by anyone. The
chosen replacement is the first half of B without the repository secret: the backend reads the home page, follows
the desktop bundle it names, and takes the two constants Yike's own client signs with. It keeps them in memory for
the session. Nothing is written to `settings.json`, no interface form exists, and the repository still records no
key. **[Decided 2026-12-05]**

The spike measured the endpoint (the note above): unsigned it answers `1403 invalid access token`; with a correct
`CheckSum` it answers `1200` and the day's rooms; a wrong key, a wrong `CheckSum` or a missing one all answer
`1403`. So the signature is a real check, and the key is a plain constant in Yike's own bundle, which is why
reading it from that bundle works.

## Goals

- Aji lists the rooms now upcoming, live and finished, with the event, both players, the move count, the status
  and the start time, with no key for the user to enter.
- One click opens a room's record as the current game, replacing the open game with the usual guard.
- The key stays in the backend's memory for the session: it is never written to the settings, never travels to
  the interface, and never appears in a log.
- A source that is down, a bundle whose key Yike rejects, a room without a record: one clear message each, and
  nothing else breaks.

## Non-goals

- Following the game move by move (M1: the fetch schedule, the append and correction operations on the session,
  the live line in the header, the new-move marker). This slice opens a snapshot.
- Yike's commentary and its real-time win rates (L2).
- Any second source. The `LiveSource` trait in the plan waits for the second source; with one source it would be
  ceremony. **[Proposed]**
- The hall window of route A.

## The source, as measured on 2026-12-04

- `golive/dtl?id=<id>`: one room, anonymous, no key. `Result.live.Content` is the whole SGF; `HandsCount`,
  `Status`, `GameResult` and the players come with it. **All of its values are JSON strings**, unlike the list's
  numbers, which is why the parser accepts both.
- `v2/golive/list?p=1&since=0&official=1`: 20 rooms per page, signed. `official=1` is the server's own
  "official broadcast" filter; without it the list fills with rooms users relay from their own games.
- `Accept-Language: zh-CN` is required by both: without it the server answers an HTML 500.
- The list mixes football in. A football room's record is a valid-looking 19x19 SGF stub with no moves, so board
  size and SGF validity cannot tell it apart; only the text can. Every football line carries 球 (`让球`, 女足,
  足球), and no Go event seen does, so the list drops rooms whose `GameName` contains it. **[Proposed]** This is
  a heuristic and it is documented as one; a Go event named with 球 would be dropped.
- The list's `HandsCount` is not trustworthy: the same URL reported 17, 1, 20 and 20 moves for one room within
  three minutes while the room's detail reported 11. The list is used for discovery only.
- A room's `Status` can be stale (a room sat at "live" with 0 moves for a game from the day before).
- The list and the record can disagree on colours (room 199660); the record wins, because the board comes from it.

## Decisions

| # | Decision | Choice |
|---|---|---|
| 1 | Where the key comes from | Read from Yike's public web client: the home page names its desktop bundle, the bundle carries `AppKey`, `appSecret` and the client `version`, and the source parses all three **[Decided 2026-12-05, revised 2026-12-11]** |
| 2 | Where the key lives | In `YikeSource`'s memory for the session, so a list, a refresh and an open all reuse it; a rejected key (`1403`) or an out-of-date client (`1405`) is reread once and then reported. Nothing is written to `settings.json`, and no request carries it back to the interface **[Proposed]** |
| 3 | The crate | `crates/aji-live`, depending on `aji-core` for nothing yet and on no other workspace crate **[Proposed]** |
| 4 | The football filter | Drop rooms whose event name contains 球, in the crate, with a test over a recorded list **[Proposed]** |
| 5 | Opening a room | `liveOpen` fetches the record and installs it through the same path as `gameOpen` (one shared `install_game`), so warnings, the tree, the trend and the engine's position behave as they do for a file **[Proposed]** |
| 6 | A room without a record | `liveNoGame`: an upcoming room, or a football one, opens as nothing rather than an empty board **[Proposed]** |

## Shape

```
Request::LiveList{page?} -> Response::LiveList { games: Vec<LiveGame>, more }
Request::LiveOpen{id}    -> Response::Game          (a room id or a link from the web client)
```

`page` is 1-based and optional (newest when missing); `more` says the source has an older page. The
history requests that share this panel are in
[the history design](2026-12-11-live-game-history-design.md).

- `crates/aji-live/src/lib.rs`: `LiveStatus`, `RoomId` (decimal, at most ten digits), `Credentials`,
  `LiveSummary`, `LiveRecord`, `LiveError`, and `ensure_crypto_provider`.
- `crates/aji-live/src/yike.rs`: `YikeSource` (`list`, `fetch`), `bundle_url`, `credentials_from_bundle`,
  `parse_link`, `check_sum`, `signed_headers`, `parse_list`, `parse_detail`. `list` reads the signing values on
  its first call: the home page's desktop bundle, `src=/static/js/desktop.<hash>.js?<stamp>`, then its
  `AppKey`, `appSecret` and `version` literals. The signature is `SHA1(appSecret + nonce + curTime)`,
  lower-case hex, sent with `AppKey`, `Nonce`, `CurTime`, `version` (read from the bundle, 96813 at the time of
  writing) and `usertoken: -1` (no account). The values are kept in a `Mutex` shared by clones of the source;
  `version` falls back to `CLIENT_VERSION` only when the bundle does not name one.
- `src-tauri/src/settings.rs`: no live field. A `live` block left in an older `settings.json` is ignored.
- `src-tauri/src/service.rs`: `live_list`, `live_open`, and `install_game`, which `game_open` now shares.
- Frontend: a live panel opened from the game menu, with the list, a refresh and a page-back control;
  the history tab is in [the history design](2026-12-11-live-game-history-design.md). No form.

## Failures, and what each says

| Cause | Code | The interface |
|---|---|---|
| Yike's `1403` after a fresh read | `liveKeyRejected` | "Yike rejected the key from its web client", and a retry |
| `1405` after a fresh read, another status, no answer, HTML, a bundle with no key | `liveUnavailable` | "The source did not answer" and a retry |
| A room with no record, or an id that is not one | `liveNoGame` | One message, the game stays as it was |

## Known limitation

The signing values are constants in Yike's public bundle, so the read breaks when Yike redeploys with a
different bundle name, a different constant name or a different signing scheme. The bundle URL carries a cache
stamp that changes on every build, so the URL itself is read fresh each run rather than remembered. When the
read fails, the panel says the source did not answer; when Yike rejects the values the source did find, the
panel says so.

A Yike deploy usually changes the bundle's hash and may rotate the key or the client `version`. The source reads
all three together, and on `1403` or `1405` it forgets them and reads again once before reporting the failure.
So a rotation is followed without a code change, at the next list or refresh. The remaining manual case is a
bundle whose `version` the parser cannot find: `CLIENT_VERSION` is then used, and a `1405` that follows is
reported rather than repaired.

The key exists only in the process's memory. It is not written to `settings.json`, sent to the interface or
logged.

## Not in this change

- M1's following loop: the plan's L7 schedule, the append and correction operations, the live line, the marker.
  Until it exists, a room is fetched once when opened, and Refresh in the panel opens it again.
- The source's name and the room's link written into the saved record (plan 5.2), and pasting a link anywhere on
  the board: both arrive with M1, with the live line that shows where the game came from.
- Tests that touch Yike's live pages: the crate's tests run on recorded answers and synthetic bundles.

## Built

- `crates/aji-live`: the crate, the Yike source, four recorded answers in `tests/fixtures/`, and 14 tests.
- `src-tauri`: the two messages, the three error codes, and the shared `install_game`.
- `src/transport/generated/`: `LiveStatus`, `LiveGame` and the widened `Request`, `Response` and `ErrorCode`.
- Frontend: `src/live/`, the API functions, the menu entry and the tests.

## Revision, 2026-12-05

The owner replaced the entered key with the automatic read described above. Removed: the `live.yike` settings
field, `save_live_key`, `liveSetKey`/`liveClearKey`, `Response::LiveKey`, `liveKeyMissing` and the panel's form.
Added: `bundle_url`, `credentials_from_bundle`, the source's in-memory key and its one reread on `1403`.

## Revision, 2026-12-11

The owner asked that a rotated key not need even the manual re-read. The bundle's `version` is now read with the
key (`version_from_bundle`), `signed_headers` sends it, and `list` rereads the bundle on `1405` as well as
`1403`, so both halves of a Yike deploy are followed automatically. `CLIENT_VERSION` remains only as the
fallback for a bundle whose version the parser cannot find.
