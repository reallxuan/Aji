# Live games: the list of Yike rooms: design

- Date: 2026-12-04
- Status: Built on `feat/live-games` for the owner's decision B2. What is in the build is at the end.
- Placement: first slice of M2 in [the live games plan](../plans/2026-12-04-live-games.md). M1 (following a
  game move by move) is not part of it.
- Inputs: the plan, [the spike note](../../../research_notes/围棋直播棋谱来源调研/yike_live_list_spike.md).
- **[Decided]** marks the owner's choices, **[Proposed]** the designer's calls.

## Why

The plan's decision L1 asked where the list of live games comes from, and offered three routes: A, Yike's own
hall page in an Aji window; B, signing requests with the key embedded in Yike's web pages; C, access granted by
Yike. The owner asked on 2026-12-04 whether Aji could read the list directly, and then chose **B2**: the same
signed requests as B, but with the key the user enters in Aji's settings, so no key ships in this repository and
the repository stays public and AGPL. **[Decided]**

The spike measured the endpoint (the note above): unsigned it answers `1403 invalid access token`; with a correct
`CheckSum` it answers `1200` and the day's rooms; a wrong key, a wrong `CheckSum` or a missing one all answer
`1403`. So the signature is a real check, and the key is a plain constant in Yike's own bundle, which is why B2
can work without Aji shipping anything.

## Goals

- The owner enters Yike's key once, and Aji lists the rooms now upcoming, live and finished, with the event, both
  players, the move count, the status and the start time.
- One click opens a room's record as the current game, replacing the open game with the usual guard.
- The key never travels back to the interface, never appears in a log, and can be cleared.
- No key, a rejected key, a source that is down, a room without a record: one clear message each, and nothing
  else breaks.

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
| 1 | Where the key comes from | The user enters it; `Credentials` lives in `settings.json` under `live.yike` **[Decided]** |
| 2 | How the key travels | Only from the interface to the backend (`liveSetKey`); the backend reports `configured` and never the value. `liveClearKey` removes the field from `settings.json` rather than writing empty strings **[Proposed]** |
| 3 | The crate | `crates/aji-live`, depending on `aji-core` for nothing yet and on no other workspace crate **[Proposed]** |
| 4 | The football filter | Drop rooms whose event name contains 球, in the crate, with a test over a recorded list **[Proposed]** |
| 5 | Opening a room | `liveOpen` fetches the record and installs it through the same path as `gameOpen` (one shared `install_game`), so warnings, the tree, the trend and the engine's position behave as they do for a file **[Proposed]** |
| 6 | A room without a record | `liveNoGame`: an upcoming room, or a football one, opens as nothing rather than an empty board **[Proposed]** |

## Shape

```
Request::LiveList      -> Response::LiveList { configured, games: Vec<LiveGame> }
Request::LiveSetKey    -> Response::LiveKey { configured }
Request::LiveClearKey  -> Response::LiveKey { configured }
Request::LiveOpen{id}  -> Response::Game            (a room id or a link from the web client)
```

- `crates/aji-live/src/lib.rs`: `LiveStatus`, `RoomId` (decimal, at most ten digits), `Credentials`,
  `LiveSummary`, `LiveRecord`, `LiveError`, and `ensure_crypto_provider`.
- `crates/aji-live/src/yike.rs`: `YikeSource` (`list`, `fetch`), `parse_link`, `check_sum`, `signed_headers`,
  `parse_list`, `parse_detail`. The signature is `SHA1(appSecret + nonce + curTime)`, lower-case hex, sent with
  `AppKey`, `Nonce`, `CurTime`, `version` (96813 today) and `usertoken: -1` (no account).
- `src-tauri/src/settings.rs`: `LiveSettings { yike: Option<Credentials> }`, `save_live_key`.
- `src-tauri/src/service.rs`: `live_list`, `live_set_key`, `live_clear_key`, `live_open`, and `install_game`,
  which `game_open` now shares.
- Frontend: a live panel opened from the game menu, with the list, a refresh, and the key form.

## Failures, and what each says

| Cause | Code | The interface |
|---|---|---|
| No key entered | `liveKeyMissing` | Asks for one, not an error |
| Yike's `1403` | `liveKeyRejected` | "Yike rejected the key" and the form again |
| `1405`, another status, no answer, HTML | `liveUnavailable` | "The source did not answer" and a retry |
| A room with no record, or an id that is not one | `liveNoGame` | One message, the game stays as it was |

## Known limitation

The key is stored in plain text in `settings.json`, like every other local setting, and it is readable by anyone
who can read that file. A keychain entry would be better and is a candidate follow-up; it is not done here because
it adds a platform store to the app's first secret. The key is Yike's, not the user's account password, and the
design keeps it out of the repository, the logs and every reply.

## Not in this change

- M1's following loop: the plan's L7 schedule, the append and correction operations, the live line, the marker.
  Until it exists, a room is fetched once when opened, and Refresh in the panel opens it again.
- A settings-page row for the key: the panel holds the form, which keeps the key next to the feature that needs
  it. A settings row is a possible follow-up.
- The source's name and the room's link written into the saved record (plan 5.2), and pasting a link anywhere on
  the board: both arrive with M1, with the live line that shows where the game came from.
- Tests that touch Yike: the crate's tests run on recorded answers, the service's tests on a key-less context.

## Built

- `crates/aji-live`: the crate, the Yike source, four recorded answers in `tests/fixtures/`, and 13 tests.
- `src-tauri`: the settings field, the four messages, the four error codes, and the shared `install_game`.
- `src/transport/generated/`: `LiveStatus`, `LiveGame` and the widened `Request`, `Response` and `ErrorCode`.
- Frontend: `src/live/`, the API functions, the menu entry and the tests.
