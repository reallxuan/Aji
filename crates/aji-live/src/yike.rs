//! Yike (弈客): the source Aji follows professional games from.
//!
//! Two endpoints, both plain HTTPS JSON:
//!
//! - `golive/dtl?id=<id>` returns one room: the whole SGF in `Result.live.Content`, plus what the
//!   room is called and who relays it. It answers anonymously today, and following a game needs
//!   nothing else.
//! - `v2/golive/list` returns the rooms now upcoming, live and recently finished. It checks a
//!   request signature whose key, and whose client `version`, Yike's own web client carries; Aji
//!   has none of its own. The first list request reads both from Yike's public web client
//!   ([`Credentials`]) and keeps them for the rest of the session, so the panel needs no
//!   configuration.
//!
//! - Yike's player database, also plain HTTPS JSON and unsigned, answers a name search
//!   (`player_name_search`), a player's games by offset (`game_search_player`) and one game's SGF
//!   (`game_sgf`). That is the archive behind the history tab; its SGF root is filled in from the
//!   JSON before it reaches the board.
//!
//! All of them refuse a request without `Accept-Language: zh-CN`: the server answers such a request
//! with an HTML 500. Every request here sends it.

use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use ring::digest;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::{
    Credentials, GameId, HistoryPage, HistoryRecord, HistorySummary, LiveError, LivePage,
    LiveRecord, LiveStatus, LiveSummary, PlayerHit, PlayerId, RoomId,
};

/// The rooms now upcoming, live and recently finished, official broadcasts only, one page at a
/// time. Yike's own list also carries rooms users relay from their own games ("天元记谱",
/// "隐智围棋"); `official=1` is what leaves those out. `p` pages back through older broadcasts.
pub const LIST_URL: &str = "https://api.yikeweiqi.com/v2/golive/list";

/// One room. The `v2` path needs the signature; this older one does not.
pub const DETAIL_URL: &str = "https://api.yikeweiqi.com/golive/dtl?id=";

/// A player's games by name, and their SGF, from Yike's public player database. These need no
/// signature, and cover games back to at least 2008.
pub const PLAYER_SEARCH_URL: &str = "https://home.yikeweiqi.com/player/api/player_name_search";
pub const PLAYER_GAMES_URL: &str = "https://home.yikeweiqi.com/player/api/game_search_player";
pub const PLAYER_SGF_URL: &str = "https://home.yikeweiqi.com/player/api/game_sgf";

/// The list's fixed page size. The server sends this many rows per page; the football filter may
/// leave fewer Go rooms, so `more` is decided on the raw count.
const LIST_PAGE_SIZE: usize = 20;

/// Yike's web client. Its HTML names the JavaScript bundle that carries the signing key; reading
/// the page and then that bundle is what lets Aji list rooms without asking for a key.
pub const HOME_URL: &str = "https://home.yikeweiqi.com/";

/// The client version the signed requests name when the bundle does not. Yike bumps this with its
/// own deploys, so the live value is read from the bundle; this fallback is for a bundle whose
/// header the parser cannot find.
pub const CLIENT_VERSION: &str = "96813";

/// Rooms are opened in a browser with this.
pub const ROOM_LINK: &str = "https://home.yikeweiqi.com/#/live/room/";

/// A game record is far smaller than this; anything larger is not one.
const MAX_BODY: usize = 2 * 1024 * 1024;

/// A desktop bundle is a few hundred kilobytes; one past this is not the file Aji wants.
const MAX_BUNDLE: usize = 8 * 1024 * 1024;

/// Yike's list also carries football: its rooms are betting lines ("巴黎圣日耳曼客场让图卢兹1.5
/// 球"), and their game record is a stub 19x19 SGF with no moves, so nothing in the payload but
/// the text tells them apart. Every football line carries 球; no Go event Aji has seen does.
const BALL_GAME_MARK: char = '球';

pub fn room_link(room: &RoomId) -> String {
    format!("{ROOM_LINK}{room}")
}

/// The room in a link a user pasted, from any of the URLs the web client shows:
/// `#/live/room/199660/…`, `#/live/new-room/199660/…`, `#/live/board/199660`.
pub fn parse_link(link: &str) -> Option<RoomId> {
    let (_, rest) = link.split_once("#/live/")?;
    let mut parts = rest.split('/');
    if !matches!(parts.next()?, "room" | "new-room" | "board") {
        return None;
    }
    // A query or fragment after the id belongs to the room: cut it off first.
    let id = parts.next()?.split(['?', '#', '&']).next()?;
    RoomId::new(id)
}

/// The URL of the desktop bundle a home page names. Yike writes it unquoted with a cache stamp,
/// `src=/static/js/desktop.<hash>.js?<stamp>`, and both parts change on a deploy, so it is read
/// from the page every time rather than remembered.
pub fn bundle_url(html: &str) -> Option<String> {
    let marker = "/static/js/desktop.";
    let start = html.find(marker)?;
    let rest = &html[start..];
    let end = rest
        .find(|c: char| c == '"' || c == '\'' || c == '>' || c.is_whitespace())
        .unwrap_or(rest.len());
    let path = &rest[..end];
    if !path.contains(".js") {
        return None;
    }
    Some(format!("{HOME_URL}{}", path.trim_start_matches('/')))
}

/// The AppKey, secret and client version Yike's own web client signs with. The bundle builds the
/// signed headers from object literals, `{appSecret: "...", AppKey: "..."}` and
/// `{..., CheckSum: p, version: 96813, ...}`, so all three are plain values there. Aji keeps them
/// in memory only, and the repository records none of them.
pub fn credentials_from_bundle(js: &str) -> Option<Credentials> {
    Some(Credentials {
        app_key: literal(js, &["AppKey", "appKey", "appkey"])?,
        app_secret: literal(js, &["appSecret", "AppSecret", "appsecret"])?,
        version: version_from_bundle(js).unwrap_or_default(),
    })
}

/// The `version` the signed headers carry. Yike writes it beside `CheckSum` in the object the
/// header builder returns, so the search starts at a `CheckSum` and only falls back to the whole
/// bundle. A quoted value is accepted too.
fn version_from_bundle(js: &str) -> Option<String> {
    for (at, _) in js.match_indices("CheckSum") {
        let end = (at + 400).min(js.len());
        if let Some(version) = version_in(&js[at..end]) {
            return Some(version);
        }
    }
    version_in(js)
}

/// The first `version: <digits>` or `version: "<digits>"` in `text`. Four to ten digits keeps a
/// small unrelated number from passing for a client version.
fn version_in(text: &str) -> Option<String> {
    let mut from = 0;
    while let Some(at) = text[from..].find("version") {
        let start = from + at;
        from = start + "version".len();
        let Some(rest) = text[from..].trim_start().strip_prefix(':') else {
            continue;
        };
        let rest = rest.trim_start();
        let value = if let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') {
            let body = &rest[quote.len_utf8()..];
            let Some(end) = body.find(quote) else {
                continue;
            };
            &body[..end]
        } else {
            let end = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            &rest[..end]
        };
        if (4..=10).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit()) {
            return Some(value.to_owned());
        }
    }
    None
}

/// The value of the first `name: "..."` whose string looks like a key. The bundle also writes
/// `AppKey: u.AppKey` when it copies the value into its headers, which this skips over.
fn literal(js: &str, names: &[&str]) -> Option<String> {
    for name in names {
        let mut from = 0;
        while let Some(at) = js[from..].find(name) {
            let start = from + at;
            from = start + name.len();
            let Some(rest) = js[from..].trim_start().strip_prefix(':') else {
                continue;
            };
            let rest = rest.trim_start();
            let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') else {
                continue;
            };
            let body = &rest[quote.len_utf8()..];
            let Some(end) = body.find(quote) else {
                continue;
            };
            let value = &body[..end];
            // Real values are short tokens; this keeps a sentence or a code expression out.
            if (8..=128).contains(&value.len())
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return Some(value.to_owned());
            }
        }
    }
    None
}

/// The signature Yike's web client sends: `SHA1(appSecret + nonce + curTime)`, lower-case hex.
pub fn check_sum(app_secret: &str, nonce: u64, cur_time: u64) -> String {
    let digest = digest::digest(
        &digest::SHA1_FOR_LEGACY_USE_ONLY,
        format!("{app_secret}{nonce}{cur_time}").as_bytes(),
    );
    hex::encode(digest.as_ref())
}

/// The headers a signed request carries. `AppKey` and `version` are Yike's own, read from its web
/// client; `usertoken` names no account, which is what keeps the call read-only.
pub fn signed_headers(key: &Credentials, nonce: u64, cur_time: u64) -> Vec<(&'static str, String)> {
    let version = match key.version.trim() {
        "" => CLIENT_VERSION,
        version => version,
    };
    vec![
        ("AppKey", key.app_key.trim().to_owned()),
        ("Nonce", nonce.to_string()),
        ("CurTime", cur_time.to_string()),
        (
            "CheckSum",
            check_sum(key.app_secret.trim(), nonce, cur_time),
        ),
        ("version", version.to_owned()),
        ("usertoken", "-1".to_owned()),
        ("Platform", "H5".to_owned()),
    ]
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

/// Unique per call, so no two signed requests carry the same pair.
fn fresh_nonce() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos() as u64)
}

/// Yike's two endpoints over one client. Cheap to clone: the client and the cached key are
/// handles.
#[derive(Clone)]
pub struct YikeSource {
    client: reqwest::Client,
    /// The signing key read from Yike's web client, kept for the session.
    key: Arc<Mutex<Option<Credentials>>>,
}

impl YikeSource {
    /// Takes a client the caller built: the app reuses the one that carries its own user agent and
    /// the system proxy. The crypto provider is installed first, so a test that builds a client of
    /// its own does not panic (the app installs it too; a second install is a no-op).
    pub fn new(client: reqwest::Client) -> Self {
        crate::ensure_crypto_provider();
        Self {
            client,
            key: Arc::default(),
        }
    }

    /// One page of official rooms, Go only. Page 1 is the newest; a higher page is older. The key
    /// and client version come from Yike's web client: read once, kept for the session. If a Yike
    /// deploy rotates the key or asks for a newer version (the list answers `1403` or `1405`), both
    /// are read again once.
    pub async fn list(&self, page: u32) -> Result<LivePage, LiveError> {
        let url = format!("{LIST_URL}?p={}&since=0&official=1", page.max(1));
        let mut reread = true;
        loop {
            let key = self.credentials().await?;
            match self
                .get(&url, Some(&key))
                .await
                .and_then(|body| parse_list(&body))
            {
                Err(LiveError::KeyRejected | LiveError::ClientTooOld) if reread => {
                    self.forget_credentials();
                    reread = false;
                }
                other => return other,
            }
        }
    }

    /// One room. Reads nothing about an account, so it needs no key.
    pub async fn fetch(&self, room: &RoomId) -> Result<LiveRecord, LiveError> {
        let url = format!("{DETAIL_URL}{room}");
        let body = self.get(&url, None).await?;
        parse_detail(room, &body)
    }

    /// The players whose name starts with `name`. The endpoint matches prefixes, so the caller
    /// gets them all and can pick one; an exact name sorts first.
    pub async fn search_players(&self, name: &str) -> Result<Vec<PlayerHit>, LiveError> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!("{PLAYER_SEARCH_URL}?key={}", encode_query(name));
        let body = self.get(&url, None).await?;
        parse_players(name, &body)
    }

    /// One offset-addressed page of a player's games, newest first.
    pub async fn history(&self, pid: &PlayerId, start: u32) -> Result<HistoryPage, LiveError> {
        let url = format!("{PLAYER_GAMES_URL}?pid={pid}&start={start}");
        let body = self.get(&url, None).await?;
        parse_history(&body)
    }

    /// One game's SGF from the player archive. Its root carries little; see
    /// [`HistoryRecord::sgf_with_metadata`].
    pub async fn history_record(&self, game: &GameId) -> Result<HistoryRecord, LiveError> {
        let url = format!("{PLAYER_SGF_URL}?gid={game}");
        let body = self.get(&url, None).await?;
        parse_history_record(game, &body)
    }

    /// The signing key, from the session's cache or from Yike's web client.
    async fn credentials(&self) -> Result<Credentials, LiveError> {
        if let Some(key) = self.cached_credentials() {
            return Ok(key);
        }
        let key = self.read_credentials().await?;
        *self.key.lock().unwrap_or_else(|e| e.into_inner()) = Some(key.clone());
        Ok(key)
    }

    /// Reads the home page for the bundle it names, then the bundle for its signing values.
    async fn read_credentials(&self) -> Result<Credentials, LiveError> {
        let html = self.get(HOME_URL, None).await?;
        let url = bundle_url(&String::from_utf8_lossy(&html))
            .ok_or_else(|| LiveError::NotJson("the home page names no desktop bundle".into()))?;
        let js = self.get_bundle(&url).await?;
        credentials_from_bundle(&String::from_utf8_lossy(&js))
            .ok_or_else(|| LiveError::NotJson("the desktop bundle carries no signing key".into()))
    }

    fn cached_credentials(&self) -> Option<Credentials> {
        self.key.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn forget_credentials(&self) {
        *self.key.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    async fn get_bundle(&self, url: &str) -> Result<Vec<u8>, LiveError> {
        self.get_with(url, None, MAX_BUNDLE).await
    }

    async fn get(&self, url: &str, signed: Option<&Credentials>) -> Result<Vec<u8>, LiveError> {
        self.get_with(url, signed, MAX_BODY).await
    }

    async fn get_with(
        &self,
        url: &str,
        signed: Option<&Credentials>,
        limit: usize,
    ) -> Result<Vec<u8>, LiveError> {
        let mut request = self.client.get(url).header("Accept-Language", "zh-CN");
        if let Some(key) = signed {
            let (nonce, now) = (fresh_nonce(), now_millis());
            for (name, value) in signed_headers(key, nonce, now) {
                request = request.header(name, value);
            }
        }
        let response = request
            .send()
            .await
            .map_err(|e| LiveError::Network(e.to_string()))?;
        let status = response.status();
        if !status.is_success() {
            return Err(LiveError::Http(status.as_u16()));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|e| LiveError::Network(e.to_string()))?;
        if bytes.len() > limit {
            return Err(LiveError::NotJson(format!(
                "the body is over {limit} bytes"
            )));
        }
        Ok(bytes.to_vec())
    }
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "Status")]
    status: i64,
    #[serde(rename = "Result", default)]
    result: Value,
    #[serde(rename = "Message", default)]
    message: Option<String>,
}

impl Envelope {
    fn read(body: &[u8]) -> Result<Value, LiveError> {
        let envelope: Envelope =
            serde_json::from_slice(body).map_err(|e| LiveError::NotJson(e.to_string()))?;
        match envelope.status {
            1200 => Ok(envelope.result),
            1403 => Err(LiveError::KeyRejected),
            1405 => Err(LiveError::ClientTooOld),
            status => Err(LiveError::Refused {
                status,
                message: envelope.message.unwrap_or_default(),
            }),
        }
    }
}

/// Yike sends some numbers as JSON strings and some as numbers; accept both.
mod lenient {
    use super::{Deserialize, Deserializer, Value};

    pub fn number<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::Number(n) => n.as_u64().unwrap_or_default().min(u64::from(u32::MAX)) as u32,
            Value::String(s) => s.trim().parse().unwrap_or_default(),
            _ => 0,
        })
    }

    /// Text the source may send as a string, a number, or `null` (a room without a result yet).
    /// `null` and anything else read as empty, so one odd row does not fail a whole page.
    pub fn text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::String(s) => s,
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        })
    }

    pub fn total<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::Number(n) => n.as_u64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListRow {
    id: u64,
    #[serde(default, deserialize_with = "lenient::text")]
    game_name: String,
    #[serde(default, deserialize_with = "lenient::text")]
    black_name: String,
    #[serde(default, deserialize_with = "lenient::text")]
    white_name: String,
    #[serde(default, deserialize_with = "lenient::text")]
    game_date: String,
    #[serde(default, deserialize_with = "lenient::text")]
    broadcast_time: String,
    #[serde(default, deserialize_with = "lenient::number")]
    hands_count: u32,
    #[serde(default, deserialize_with = "lenient::number")]
    status: u32,
    #[serde(default, deserialize_with = "lenient::text")]
    game_result: String,
    #[serde(default)]
    live_member: Option<String>,
}

#[derive(Deserialize, Default)]
struct ListResult {
    #[serde(rename = "list", default)]
    rooms: Vec<ListRow>,
}

#[derive(Deserialize, Default)]
struct DetailResult {
    #[serde(default)]
    live: Option<DetailLive>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
struct DetailLive {
    #[serde(default, deserialize_with = "lenient::text")]
    content: String,
    #[serde(default, deserialize_with = "lenient::number")]
    hands_count: u32,
    #[serde(default, deserialize_with = "lenient::number")]
    status: u32,
    #[serde(default, deserialize_with = "lenient::text")]
    game_result: String,
    #[serde(default, deserialize_with = "lenient::text")]
    game_name: String,
    #[serde(default, deserialize_with = "lenient::text")]
    black_player: String,
    #[serde(default, deserialize_with = "lenient::text")]
    white_player: String,
    #[serde(default, deserialize_with = "lenient::text")]
    game_date: String,
}

/// Names the source gives a room; empty is the same as absent.
fn text(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// The rooms a list shows: Go only, and only the ones whose status Aji knows.
pub fn parse_list(body: &[u8]) -> Result<LivePage, LiveError> {
    let result = Envelope::read(body)?;
    let list: ListResult =
        serde_json::from_value(result).map_err(|e| LiveError::NotJson(e.to_string()))?;
    // A full page may still hold football, which the filter drops; `more` follows the raw count.
    let more = list.rooms.len() >= LIST_PAGE_SIZE;
    let rooms = list
        .rooms
        .into_iter()
        .filter(|row| !row.game_name.contains(BALL_GAME_MARK))
        .filter_map(|row| {
            Some(LiveSummary {
                room: RoomId::new(row.id.to_string())?,
                status: LiveStatus::from_yike(u8::try_from(row.status).ok()?)?,
                event: row.game_name.trim().to_owned(),
                black: row.black_name.trim().to_owned(),
                white: row.white_name.trim().to_owned(),
                date: row.game_date,
                start_time: row.broadcast_time,
                moves: row.hands_count,
                result: text(&row.game_result),
                relayed_by: row.live_member.as_deref().and_then(text),
            })
        })
        .collect();
    Ok(LivePage { rooms, more })
}

pub fn parse_detail(room: &RoomId, body: &[u8]) -> Result<LiveRecord, LiveError> {
    let result = Envelope::read(body)?;
    let detail: DetailResult =
        serde_json::from_value(result).map_err(|e| LiveError::NotJson(e.to_string()))?;
    let Some(live) = detail.live else {
        return Err(LiveError::Empty);
    };
    let status = u8::try_from(live.status)
        .ok()
        .and_then(LiveStatus::from_yike)
        .unwrap_or(LiveStatus::Finished);
    // An upcoming room has no record yet; any other room without one is unreadable.
    if live.content.trim().is_empty() && status != LiveStatus::Upcoming {
        return Err(LiveError::Empty);
    }
    Ok(LiveRecord {
        room: room.clone(),
        sgf: live.content,
        moves: live.hands_count,
        status,
        result: text(&live.game_result),
        event: live.game_name.trim().to_owned(),
        black: live.black_player.trim().to_owned(),
        white: live.white_player.trim().to_owned(),
        date: live.game_date.trim().to_owned(),
    })
}

/// A player search answer: a prefix match, so several names may come back for one query.
#[derive(Deserialize)]
struct PlayerAnswer {
    #[serde(default)]
    matches: Vec<PlayerRow>,
}

#[derive(Deserialize)]
struct PlayerRow {
    #[serde(default, deserialize_with = "lenient::text")]
    name: String,
    #[serde(default, deserialize_with = "lenient::text")]
    pid: String,
}

/// The players a search matched, exact name first. An entry whose `pid` is not a decimal id (the
/// hex ids some player pages use) is dropped: the game-list endpoint does not accept it.
pub fn parse_players(query: &str, body: &[u8]) -> Result<Vec<PlayerHit>, LiveError> {
    let answer: PlayerAnswer =
        serde_json::from_slice(body).map_err(|e| LiveError::NotJson(e.to_string()))?;
    let mut players: Vec<PlayerHit> = answer
        .matches
        .into_iter()
        .filter_map(|row| {
            let name = row.name.trim();
            let pid = PlayerId::new(row.pid.trim())?;
            (!name.is_empty()).then(|| PlayerHit {
                name: name.to_owned(),
                pid,
            })
        })
        .collect();
    players.sort_by_key(|player| !player.name.eq_ignore_ascii_case(query.trim()));
    players.dedup_by(|a, b| a.pid == b.pid);
    Ok(players)
}

/// A player's game list: `total` is the whole archive, `games` one offset-addressed page.
#[derive(Deserialize)]
struct HistoryAnswer {
    #[serde(default, deserialize_with = "lenient::total")]
    total: Option<u64>,
    #[serde(default)]
    games: Vec<HistoryRow>,
}

#[derive(Deserialize)]
struct HistoryRow {
    #[serde(default, deserialize_with = "lenient::text")]
    id: String,
    #[serde(default, deserialize_with = "lenient::text")]
    event: String,
    #[serde(default, deserialize_with = "lenient::text")]
    date: String,
    #[serde(default, deserialize_with = "lenient::text")]
    black: String,
    #[serde(default, deserialize_with = "lenient::text")]
    white: String,
    #[serde(default, deserialize_with = "lenient::text")]
    black_rank: String,
    #[serde(default, deserialize_with = "lenient::text")]
    white_rank: String,
    #[serde(default, deserialize_with = "lenient::text")]
    komi: String,
    #[serde(default, deserialize_with = "lenient::text")]
    result: String,
}

pub fn parse_history(body: &[u8]) -> Result<HistoryPage, LiveError> {
    let answer: HistoryAnswer =
        serde_json::from_slice(body).map_err(|e| LiveError::NotJson(e.to_string()))?;
    let games = answer
        .games
        .into_iter()
        .filter_map(|row| {
            Some(HistorySummary {
                game: GameId::new(row.id.trim())?,
                event: row.event.trim().to_owned(),
                date: row.date,
                black: row.black.trim().to_owned(),
                white: row.white.trim().to_owned(),
                black_rank: row.black_rank.trim().to_owned(),
                white_rank: row.white_rank.trim().to_owned(),
                komi: parse_komi(&row.komi),
                result: text(&row.result),
            })
        })
        .collect();
    let total = answer.total.unwrap_or(0).min(u64::from(u32::MAX)) as u32;
    Ok(HistoryPage { total, games })
}

/// One archived game: the SGF and the metadata its root leaves out.
#[derive(Deserialize)]
struct RecordAnswer {
    /// Present (and non-zero) when the archive has no such game.
    #[serde(default)]
    code: Option<i64>,
    #[serde(default, deserialize_with = "lenient::text")]
    sgf: String,
    #[serde(default, deserialize_with = "lenient::text")]
    komi: String,
    #[serde(default, deserialize_with = "lenient::text")]
    black: String,
    #[serde(default, deserialize_with = "lenient::text")]
    white: String,
    #[serde(default, deserialize_with = "lenient::text")]
    result: String,
    #[serde(default, deserialize_with = "lenient::text")]
    date: String,
    #[serde(default, deserialize_with = "lenient::text")]
    event: String,
}

pub fn parse_history_record(game: &GameId, body: &[u8]) -> Result<HistoryRecord, LiveError> {
    let answer: RecordAnswer =
        serde_json::from_slice(body).map_err(|e| LiveError::NotJson(e.to_string()))?;
    if answer.code.is_some_and(|code| code != 0) {
        return Err(LiveError::Empty);
    }
    let sgf = answer.sgf.trim().to_owned();
    // A root with no second node is an empty record, not a game.
    if sgf.is_empty() || second_node_start(&sgf).is_none() {
        return Err(LiveError::Empty);
    }
    Ok(HistoryRecord {
        game: game.clone(),
        sgf,
        event: answer.event.trim().to_owned(),
        date: answer.date,
        black: answer.black.trim().to_owned(),
        white: answer.white.trim().to_owned(),
        komi: parse_komi(&answer.komi),
        result: text(&answer.result),
    })
}

impl HistoryRecord {
    /// The archive's SGF is `(;EV[];B[pd];...)`: the root holds only an empty event, and the
    /// players, komi, result and date live in the JSON. Put them in the root before the moves, so
    /// the board, the saved file and the game tree carry them. An SGF without a second node is
    /// returned unchanged; the parser refuses those before this is called.
    pub fn sgf_with_metadata(&self) -> String {
        let Some(rest) = second_node_start(&self.sgf) else {
            return self.sgf.clone();
        };
        let mut props = String::from("GM[1]FF[4]CA[UTF-8]SZ[19]");
        if let Some(komi) = self.komi {
            props.push_str(&format!("KM[{komi}]"));
        }
        push_text(&mut props, "PB", &self.black);
        push_text(&mut props, "PW", &self.white);
        if let Some(result) = &self.result {
            push_text(&mut props, "RE", result);
        }
        push_text(&mut props, "DT", &self.date);
        push_text(&mut props, "EV", &self.event);
        format!("(;{props}{}", &self.sgf[rest..])
    }
}

/// The index of the second `;` in an SGF, which starts the first move after the root node.
/// Property values are skipped, including a `;` or `]` they contain, so a comment cannot confuse
/// the scan.
fn second_node_start(sgf: &str) -> Option<usize> {
    let mut in_value = false;
    let mut escaped = false;
    let mut root_seen = false;
    for (index, byte) in sgf.bytes().enumerate() {
        if in_value {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b']' {
                in_value = false;
            }
            continue;
        }
        match byte {
            b'[' => in_value = true,
            b';' if root_seen => return Some(index),
            b';' => root_seen = true,
            _ => {}
        }
    }
    None
}

/// An SGF text property, escaped and skipped when empty.
fn push_text(props: &mut String, name: &str, value: &str) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    props.push_str(name);
    props.push('[');
    for c in value.chars() {
        if c == '\\' || c == ']' {
            props.push('\\');
        }
        props.push(c);
    }
    props.push(']');
}

/// A komi the archive gives as a string; `None` when it is not a sane number of points.
fn parse_komi(text: &str) -> Option<f64> {
    let komi: f64 = text.trim().parse().ok()?;
    (komi.is_finite() && (0.0..=100.0).contains(&komi)).then_some(komi)
}

/// Percent-encodes a query value. URLs are built by hand here, so the name search needs this to
/// carry Chinese names.
fn encode_query(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            byte => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
