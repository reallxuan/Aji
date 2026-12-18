# Live Games Plan: Following Professional Tournaments

- Date: 2026-12-04
- Status: L1 decided on 2026-12-04 as **B2**, then revised on 2026-12-05: the list is signed with the key Aji reads from Yike's own web client, so the user enters nothing and the repository still records no key. The list slice is built: see [the list design](../specs/2026-12-04-live-games-list-design.md). On 2026-12-11 the owner added a history slice, built on `feat/live-history`: older pages of the live list and Yike's public player archive. See [the history design](../specs/2026-12-11-live-game-history-design.md). The owner's talk with Yike may still bring C, which would replace the read key with one Yike grants.
- Specs: [project charter](../specs/2026-11-19-aji-project-charter-design.md) (source of truth), [interface design](../specs/2026-11-19-aji-ui-design.md)
- Inputs: the live-source research of 2026-12-04 (summarised in section 3), [Phase 2 plan](2026-11-21-phase-2-roadmap.md)
- Markers follow the charter: **[Decided]**, **[Proposed]**, **[To verify]**.

This is the feature-level plan, like the Phase 2 plan is for its phase. It fixes the goal, the sources, the architecture, the milestones and the decisions that cross them. Each milestone gets its own design, mockup and task-by-task plan when it starts.

## 1. What this delivers

**Goal.** From inside Aji, the owner sees which professional games are being played now, opens one, and follows it move by move while KataGo analyses each new move. The owner can try out variations and step back through the game without losing the live line.

**Acceptance [Proposed].** On a tournament day, the owner picks a game in progress from the list in Aji and follows it to the end with analysis, on the Mac, without needing another Go app to watch it.

**Rules that hold throughout [Decided by the charter]:**

- Read-only. Aji never places a move, chats, or sends anything to a game server beyond the requests that read a game.
- KataGo only. Live games are analysed by the same engine and profiles as any other game.
- Each source is a module that can be turned off on its own (charter risk R5), because every live source Aji can use today is unofficial.
- The interface never fetches from a source itself. The backend fetches, and the interface gets games through `rpc` and events, so a phone in Phase 3 follows the same live game (charter 6.1).

## 2. Where it sits in the roadmap

The charter puts "Yike live games and lobby" in Phase 6 (7.8). This plan brings it forward at the owner's request (2026-12-04). Phase 2 still has M4 part 3 (sessions), visits along the hovered line, the coverage check, the acceptance walk and `v0.2.0`.

The order of this work against the rest of Phase 2 is decision L3.

## 3. Research summary

The research read public pages and made a few anonymous, unsigned, read-only requests. No login was used, no request was signed, and no room ids were walked.

| Source | Live pro games | How a client reads them | Terms | Use in this plan |
|---|---|---|---|---|
| **Yike (弈客)** | Yes. On 2026-12-04 its hall carried the Korean Baduk League, the Wu Qingyuan Cup, the Bay Area Cup and the Japanese Oza match, mostly entered by Yike's live operators | **One room:** `GET https://api.yikeweiqi.com/golive/dtl?id=<id>` answers without login or signing. It returns the full SGF, `HandsCount`, `Status` (1 upcoming, 2 live, 3 finished), `GameResult` and a commentary array. An in-progress room went from 1 to 14 moves in 71 s. **The list:** `v2/golive/list` needs headers signed with an AppKey and AppSecret built into Yike's web pages; unsigned it answers `1403 invalid access token`. **History:** the signed list pages back with `p` (2025-12-11 was still reachable on 2026-12-11), and the player archive (`player_name_search` → `game_search_player` → `game_sgf`) is anonymous and reaches 2008 | No terms found | M1 follows a room; M2's list depends on L1; M3 adds history |
| Fox and Tencent (野狐, 腾讯围棋) | Yes, with Jueyi analysis | Live rooms use a binary protobuf protocol over WebSocket | The user agreement (7.2(4), 7.2(6)) bans unauthorised third-party tools and making or distributing them | Not used |
| Eweiqi and Tygem (弈城) | Relays in their own clients | `client.eweiqi.com/gibo/gibo_load_list.php?type=1` lists 100 recent relayed pro games anonymously, as GIB. Whether games in progress appear is untested | Tygem's terms forbid copying service information for other uses and modifying the client | Possible later import of finished games |
| Korea Baduk Association, Cyberoro | Relays in Cyberoro's client, paid | Finished games as static SGF on `open.cyberoro.com`, hours after the game, EUC-KR with `TE`, `RD`, `KO` properties | Not found | Possible later import of finished games |
| Nihon Ki-in, Yugen no Ma | Japanese titles, paid login | Own client | Nihon Ki-in claims game records are copyrighted | Not used |
| Pandanet IGS | Japanese titles, free | Open text protocol (`observe <n>`) | No policy on third-party clients found | Not in this plan; only with Pandanet's written permission |
| OGS | Almost no top pro games | Documented REST and WebSocket API, OAuth2 | Third-party apps allowed | Not in this plan |
| KGS | Some relays | JSON API | Terms forbid unauthorised clients | Not used |

**Legal picture (not legal advice).** Courts in Korea (Seoul High Court, 2024) and in the chess cases treat a game's moves as facts. The risk comes from elsewhere: platform terms, circumventing technical measures (China's revised Anti-Unfair Competition Law, Article 13, in force since 2025-10-15), real-time relay that undercuts a broadcaster (Osaka High Court, 2025-01-30), and the EU database right. Every enforcement found targeted public re-broadcasters, not private viewing tools. So the plan fetches only on the user's action, rehosts nothing, attributes and links back to the source, and bypasses no technical measure.

## 4. Decisions for the owner

| ID | Decision | Proposed default | Needed by |
|---|---|---|---|
| L1 | Where the list of live games comes from. **A:** Yike's own hall page in an Aji window; the owner picks a room there and Aji follows it through the unsigned room endpoint. No key ships, but it works on the desktop only. **B:** Aji signs requests to `v2/golive/list` with the key from Yike's web pages. A native list that also works on phones, but the key becomes public in this repository, and it may count as circumventing a technical measure. **B2:** the same signed requests, but the key comes from Yike's own public bundle, read at runtime and kept in memory, so nothing is entered and nothing is shipped in this repository. **C:** access granted by Yike. | **B2 [Decided 2026-12-04, revised 2026-12-05].** Signed requests, key read from Yike's web client. B's repository secret stays rejected. C still preferred if Yike grants an endpoint or a key | M2, built |
| L2 | Yike's commentary | Not shown in M1. It is Yike's work, not a fact of the game. If Yike agrees (L1 C), it can show with attribution | M1 |
| L3 | The order against the rest of Phase 2 | M1 now, since it does not depend on L1. Then Phase 2 M4 part 3 and acceptance while L1 is settled. M2 after `v0.2.0` | Now |
| L4 | The charter's Phase 6 "Fox kifu download", which Fox's agreement 7.2 also covers | Change it to opening SGF files the owner downloads from Fox's own app, and drop the download by username | Phase 6 |
| L5 | Japanese titles through Pandanet IGS | Out of this plan. Ask Pandanet first; reconsider only with written permission | Later |
| L6 | Which rooms the list shows | Go games only (Yike's list also carries football). Professional games first, if a field marks them (to verify in M2). Upcoming games show with their start time | M2 |
| L7 | How often a followed game is fetched | Every 5 s while the game is open and live; every 30 s while the window is hidden; stop when the game ends or another game opens. On errors, back off up to 2 minutes | M1 |
| L8 | What the owner can change in a live game | The moves that came from the source form the main line and cannot be deleted while the game is live. Variations, try-out, comments and markup work as in any game. Once the game ends it is an ordinary game | M1 |
| L9 | A lawyer's opinion on Article 13 (whether a free open-source project is a "business operator", and whether a signed endpoint is a technical measure) | Needed only if L1 goes to B | M2, if B |

## 5. Architecture

These are **[Proposed]**. Each milestone design restates the parts it uses.

### 5.1 Sources

- A new crate, `crates/aji-live`, holds the sources. It depends on `aji-core` (for the SGF reader) and nothing else in the workspace. `aji-core` stays free of workspace dependencies.
- Each source implements one trait. The names below are the plan's; M1's design fixes the exact signatures.

  ```rust
  pub trait LiveSource {
      fn id(&self) -> SourceId;
      /// A room id from a link the user pasted, or None if the link is not this source's.
      fn parse_link(&self, link: &str) -> Option<RoomId>;
      async fn fetch(&self, room: &RoomId) -> Result<LiveRecord, LiveError>;
      /// Games now live or upcoming. Sources without a list return Unsupported.
      async fn list(&self) -> Result<Vec<LiveSummary>, LiveError>;
  }
  ```

- `LiveRecord` carries the SGF, the move count, the status (upcoming, live, finished), the result, the players, the event, and the link back to the room. When the list and the SGF disagree on colours (seen on Yike room 199660), the SGF wins.
- **Yike, M1.** `parse_link` accepts `home.yikeweiqi.com/#/live/new-room/<id>/…`, `#/live/room/<id>/…` and `#/live/board/<id>`. `fetch` reads `golive/dtl?id=<id>` with `Accept-Language: zh-CN` (a `*` value makes the server answer HTTP 500). It ignores `Result.cmt` (L2). Its `list` is `v2/golive/list?official=1`, signed (B2), and drops the football rooms the response also carries.
- **HTTP.** The same client settings as the manifest fetch in `aji-manager` (rustls on `ring`, the system proxy) and a user agent naming Aji and its version. M1's design decides whether the builder moves somewhere both crates can use. No new dependency is expected.
- **Off switch.** A backend setting turns live games off, and each source can be turned off on its own. A source that fails (an endpoint gone, a new status code, HTML where JSON was expected) gives the user one clear message and breaks nothing else.

### 5.2 Following a game

- The backend owns a follow task for the one live game that is open. Opening a live game replaces the current game, with the usual unsaved-changes prompt.
- Each fetch is compared with what the session already has:
  - **More moves:** they are appended to the source line. This is a new session operation that the user's undo does not reverse. If the user is at the last move, the view moves to the new move; otherwise it stays where the user is and a "new move" marker shows (as a chat app does with new messages).
  - **A different move at some point** (an operator corrected a mistake): the source line is replaced from that point. The moves it no longer has stay as a branch marked as corrected by the source, so the user's variations off them are not lost.
  - **Fewer moves** (an operator took moves back): treated like a correction.
  - **Finished:** the result is written, the follow task stops, and the game becomes an ordinary game.
- **Analysis.** The current position is analysed first, as always. When the user is at the last move, each new move becomes the current position. A setting adds new moves to the whole-game job as they arrive, so the trend graph and swing list grow with the game. It is on by default for live games.
- **Saving.** A live game saves as an ordinary SGF. The source's own properties are kept as it wrote them (Yike already fills `SO` with its operator), and Aji adds the source's name and the room's link in the root comment.

### 5.3 Messages

New requests and events, through the existing `Request`, `Response` and `AppEvent` in `src-tauri/src/protocol.rs`, with ts-rs bindings as usual. Names are proposals.

- `LiveOpen { link }` opens a room from a pasted link.
- `LiveList { source }` returns the list (M2).
- `LiveStop` stops following and keeps the game.
- `AppEvent::LiveState` reports the source, the status, the time of the last successful fetch, the next fetch and the last error.

### 5.4 Interface

- **Opening a game (M1).** A menu item, 打开直播对局 / Open live game, in the game menu and the native menu, opens a field for a link. Pasting a Yike link anywhere on the board does the same. Its touch path is the menu item.
- **The live line in the header (M1).** It shows the source, the status (直播中 / Live, 已结束 / Finished, 连接失败 / Connection failed), the time of the last update, a button to jump to the last move, and a link that opens the room in the browser. All interface text goes through i18n in both locales, with no middle dot.
- **The list (M2).** Either a panel in the panel system (L1 B or C), or a window showing Yike's hall (L1 A). The panel shows the event, the players, the move count, the status and the start time, grouped by event. It refreshes on demand and every minute while open.

## 6. Milestones

| | Milestone | Proves | Depends on |
|---|---|---|---|
| M1 | Follow a game from a link | A pasted Yike link opens a pro game that follows the source move by move, with analysis, corrections and an end | Nothing; can start now |
| S1 | Spike for the list route L1 chose | The chosen route works on macOS and Windows. Its result is a short note, not shipped code | L1 |
| M2 | The list of live games | The day's pro games are listed in Aji and open in one click | M1, S1 |
| M3 | History: older broadcasts and the player archive | The list pages back through older broadcasts, and a player's archive can be searched and opened | M2 |

```
M1 ──► (L1 settled) ──► S1 ──► M2 ──► M3
```

### M1. Follow a game from a link

**Built so far (2026-12-17, live-follow design):** the follow task with L7's schedule and backoff, merging the source's record (new moves, corrections and take-backs kept as a marked branch, the end with its result), undo next to source moves, L8's edit rules, the follow line in the header, the "new moves" count, the corrected-branch label, and following a live or upcoming room clicked in the live panel. A real broadcast followed move by move on 2026-12-17. **Still to build:** the link field and link paste, the touch check at phone width, and the setting that turns live games off.

**Before building, to the owner:** the design and mockup of the link field, the live line in the header, the new-move marker and the corrected branch.

**Build:**

- `crates/aji-live` with the trait and the Yike source (`parse_link`, `fetch`), tested against recorded responses: a live room, a finished room, a room with 0 moves, a correction, an error status, an HTML 500 page.
- The follow task, the append and correction operations on `GameSession`, the fetch schedule and backoff (L7), and the edit rules of L8.
- The messages of 5.3 except `LiveList`, the menu item and link paste, the live line, and analysis of new moves (5.2).
- The setting that turns live games and the Yike source off.

**Exit (Mac):**

- During a real Yike pro broadcast, a pasted link follows the game to its end. New moves arrive within one fetch interval of Yike showing them.
- While the game is live, the owner tries out a line, steps back, and returns to the last move. Nothing is lost when moves arrive meanwhile.
- With the network cut for a minute, the live line says so, and the game catches up when the network returns.
- The finished game saves, and reopens with its source and link.
- Each new action works by touch at phone width.

### S1. List spike

- **If L1 is A:** a window loads `home.yikeweiqi.com/#/live`. Choosing a room is caught by the backend as a room id, on WKWebView and WebView2. The hall is a hash-routed single-page app, so this is **[To verify]**: Tauri's navigation callback may not see a hash change, and reading the window's URL on a timer is the fallback to try.
- ~~**If L1 is B:**~~ Done as part of B2, without a shipped key: one signed request answers `1200` and the day's rooms; the server checks the `CheckSum`, and a wrong one is `1403`, not a warning. Since 2026-12-05 the key comes from Yike's bundle, which the source reads and keeps for the session. See the spike note and the design's revision section.
- **If L1 is C:** whatever Yike provides is tried.
- In each case, also find which field marks professional games (L6).

### M2. The list of live games

**Before building, to the owner:** the design and mockup of the list (or the hall window), and its small-screen form.

**Build:** the list (5.4) for the route L1 chose, the Go-only and professional filters (L6), and opening a game from the list through M1's follow. **Built so far (B2):** the list, its Go-only filter, paging back through older broadcasts, and opening a room as a snapshot; the professional filter (L6) has no field to use and stays a heuristic; opening from the list does not yet follow the game (M1).

**Exit (Mac, then Windows):** on a tournament day, the list shows the day's pro games, and opening one follows it as in M1.

### M3. History

**Build:** the page-back control on the live list, and the player-archive tab: name search, the player's games with paging, and opening one game with its metadata in the SGF root. The shape is in [the history design](../specs/2026-12-11-live-game-history-design.md). **Built on `feat/live-history`.**

**Exit (Mac, then Windows):** the owner pages back to a broadcast from an earlier day and opens it; and searches a professional player's name, opens a game from 2008, and sees its players, komi and result on the board.

## 7. Review focus

The inputs most likely to break this for a real user, each with the milestone whose tests must cover it.

1. **An operator corrects or takes back a move** while the user is on a variation off it. The variation survives on the corrected branch, and the main line matches the source. (M1)
2. **Moves arrive while the user edits, tries out or navigates.** The user's place, try-out and undo history are untouched; only the marker appears. (M1)
3. **The source changes or fails:** a new status code, HTML instead of JSON, a timeout, the computer waking from sleep. One message, backoff, and recovery without reopening. (M1)
4. **A room that is not a Go game or has no moves yet** (Yike's list has football and upcoming rooms). It opens as "waiting for the first move" or is refused with a message, never as a broken board. (M1, M2)
5. **The list and the SGF disagree** on players or colours. The SGF wins. (M1, M2)
6. **Fetching too often.** No more than one request per interval per game, even with several clients connected in Phase 3. (M1)

## 8. Changes this plan makes to the charter

Once the owner approves this plan:

- **7.8:** "Yike live games and lobby (弈客直播、弈客大厅)" moves from Phase 6 to this plan, as "Live professional games: follow from a link, and a list of games in progress". The note keeps "unofficial interface that may stop working".
- **7.8:** the "Fox kifu download" row changes as L4 decides.
- **Section 8, Phase 6:** "Yike live games" leaves the list.
- **Section 9, R5:** unchanged; this plan follows it.

## 9. Not in this plan

- Fox and Tencent live rooms, and Tygem's, Cyberoro's and Yugen no Ma's clients: their terms forbid it or they need paid logins. The read-only board sync of Phase 6 remains the way to analyse games watched in those apps.
- Pandanet IGS (L5), OGS and KGS.
- Importing finished Korean games from `open.cyberoro.com` and Eweiqi. Useful, but not live; it belongs with Phase 6's kifu download and needs EUC-KR and the `TE`, `RD`, `KO` properties in the SGF reader.
- Showing Yike's commentary or its real-time AI win rates (L2).
- Walking room ids to discover games.
- Eweiqi and Cyberoro archives: the Yike history slice covers older broadcasts and Yike's player archive only.
