# Spike: can Aji obtain Yike's live-game list directly?

Date: 2026-12-04, about 22:30-22:45 Beijing time. This note answers decision L1 in
[docs/superpowers/plans/2026-12-04-live-games.md](../../docs/superpowers/plans/2026-12-04-live-games.md) with measurements, not opinions.

Method: anonymous, read-only HTTPS GETs from this machine with `Accept-Language: zh-CN`, plus reading Yike's public
desktop bundle `https://home.yikeweiqi.com/static/js/desktop.<hash>.js`. No login, no account, no enumeration of room
ids, no writing to Yike. One of the probes was a *signed* request (see "The signing" below); the plan gates that on L1 and
L9, so it was run once, deliberately, to answer whether signing actually works. No secret value is recorded here.

## Result

| Route | Anonymous | With Yike's bundle signature | Note |
|---|---|---|---|
| `GET /v2/golive/list?p=1&since=0&official=1` | `{"Status":1403,"Message":"invalid access token"}` | `Status 1200`, 20 rooms, full fields | [verified] |
| `GET /golive/list?p=1` (old path) | `{"Status":1405,"Message":"您的访问有误，或者请将您的客户端更新至最新版"}` | not tried | [verified] |
| `GET /v2/golive/hall`, `/v2/golive/list` without signature variants | 1403 or 1405 | — | [verified] |
| `GET /golive/dtl?id=<id>` (old path) | `Status 1200`, full SGF, live room updates | — | [verified] |
| `GET /v2/golive/dtl/<id>` | needs signature | works signed (per golinktosgf) | [reported] |

So the list is reachable from Aji today, but only by signing each request. There is no unsigned list path, and no other
endpoint found so far substitutes for it. The room detail (`golive/dtl`) stays unsigned and is what M1 needs.

## The signing

Yike's own web bundle builds the headers. The scheme (observed in the bundle, and matching the third-party reports):
`CheckSum = SHA1(appSecret + nonce + curTime)`, sent with `AppKey`, `Nonce`, `CurTime`, `version` and `Platform`.
A second helper (`creatTPHeader`) adds `accesstoken = MD5(salt + MD5(curTime) + "web")`, which needs no secret at all.
The `appSecret` is a plain string constant in the bundle; it is not recorded here, and the plan's research notes
deliberately do not copy it.

The server does validate it. Measured on `/v2/golive/list` [verified]:

| Headers sent | Answer |
|---|---|
| AppKey + Nonce + CurTime + correct CheckSum | `Status 1200`, real list |
| same, CheckSum removed | `Status 1403` |
| same, CheckSum replaced with 40 zeros | `Status 1403` |
| correct CheckSum, wrong AppKey | `Status 1403` |
| only `Platform` + `version` | `Status 1403` |

This contradicts the "only presence is checked" reading of the 2026-10-26 report: the SHA1 with the secret is verified
server-side. The protection is weak in substance (the secret ships to every browser) but it is real in mechanism, and
it breaks whenever Yike redeploys the bundle (the filename hash and the `?<timestamp>` on the page change on each build;
the header carried `version: 96813` today).

## What the list actually returns

20 rooms per page, `p` for pages, `since` for an incremental cursor; fields include `Id`, `GameName`,
`BlackName`/`WhiteName`, `BlackNationality`, `GameDate`, `BroadcastTime`, `HandsCount`, `Status` (1 upcoming, 2 live,
3 finished), `GameResult`, `LiveMember`, `PersonTimes`, `TopFlag`, `Version`, `RealtimeAnalysisFlag`, `gambleFlag`,
`hall`, `room`.

On 2026-12-04 at 22:30 the `official=1` page held the same events the research saw in the hall: 第9届吴清源杯16强
(4 finished rooms), 第6届湾区杯大棋士战 (2 finished + 4 upcoming for 12-05 12:30), 第74期王座战 (finished),
韩亚银行韩国联赛 (finished), one amateur 巢氏杯 event, and two football rooms. [verified]

Quality problems that matter to the design:

- **No professional flag.** `official=1` is a server-side "official broadcast" filter, and it still mixes pro events,
  amateur events, operator bot exhibitions and football. `TopFlag`, `LiveMember`, `Version` do not separate them.
  L6 ("which field marks professional games") has no clean answer: the filter has to be a name/player heuristic.
- **Football rooms are not distinguishable by shape.** Their `golive/dtl` returns a valid-looking SGF stub
  (`SZ[19]`, `PB/PW/SO`, zero moves), so board size, SGF validity and empty hands do not separate football from a Go
  game that has not started. Only the text (`让球`, `球`, national teams) differs. [verified]
- **The list's `HandsCount` is not reliable.** Over three minutes, the same URL reported 17, 1, 20 and 20 moves for the
  same room, while `golive/dtl` reported 11 and the room kept changing. Bot exhibitions ("高水平对弈", 晓晓 vs 天天)
  restart, and the list value lags or is cached. The list must be used for discovery only; progress must come from `dtl`.
- **`Status=2` can be stale.** Room 199602 sat at `Status 2` with 0 moves for a game dated 2026-12-03. [verified]
- **Bot exhibitions top the default view.** Today's only "live" Go room was a Yike bot game, not a tournament.

## What this means for L1

- **B (ship the secret) is technically trivial and strategically bad.** The list parses straight into the M2 panel, so the
  engineering is a day. But it puts a third party's app secret in a public AGPL repository, it is exactly the conduct
  AUCL art. 13 was written for, it is unnecessary to defeat (the secret is public, so the harm is the admission, not the
  access), it breaks on every Yike deploy, and it would poison the owner's L1 C conversation if it ships first.
- **A (Yike's hall in an Aji window) needs no secret** and keeps the signing inside Yike's own client, which is the best
  legal posture available short of C. Its open question is unchanged: catching the room from a hash-routed SPA on
  WKWebView and WebView2 (S1). Reading `Webview::url()` on a short timer is the dependable fallback; `on_navigation`
  does not fire for a `#` change.
- **C remains the only route that gives a native, phone-capable, durable list.** If Yike grants an endpoint or a key,
  M2 becomes the trivial version of B, and L2 (commentary) becomes possible too.
- **M1 is unaffected** and can start now: `golive/dtl` is unsigned today, and every M1 exit criterion needs nothing else.

Recommendation: do not ship the secret; follow M1 now; make M2 = A unless Yike talks produce C; keep B on the table only
if the owner accepts L9 and the maintenance cost.

## Addendum, later on 2026-12-04

The owner chose **B2**: the same signed requests, but with a key the owner of the installation enters in Aji's
settings, so this repository ships and advertises no key, and nothing here records one. The list, its Go-only
filter and opening a room as a snapshot are built; see
[the list design](../../docs/superpowers/specs/2026-12-04-live-games-list-design.md). The recommendation above
("do not ship the secret") still stands: what changed is that signing now uses the user's own credential
instead of a constant in this repository.

## Addendum, 2026-12-05

The owner removed the configuration step. Aji now reads the home page, follows the desktop bundle it names, and
parses the `AppKey` and `appSecret` literals from that bundle; the values stay in memory for the session and are
not written to `settings.json` or recorded here. The bundle URL's cache stamp changes on every Yike build, so it
is read fresh each run. This is still the B2 signature, not a key in the repository: the recommendation above
("do not ship the secret") is unchanged. The maintenance cost noted here ("breaks whenever Yike redeploys the
bundle") now falls on the bundle parser rather than on a manual update.
