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
//! Both refuse a request without `Accept-Language: zh-CN`: the server answers such a request with
//! an HTML 500. Every request here sends it.

use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use ring::digest;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::{Credentials, LiveError, LiveRecord, LiveStatus, LiveSummary, RoomId};

/// The rooms now upcoming, live and recently finished, official broadcasts only. Yike's own list
/// also carries rooms users relay from their own games ("天元记谱", "隐智围棋"); `official=1` is
/// what leaves those out.
pub const LIST_URL: &str = "https://api.yikeweiqi.com/v2/golive/list?p=1&since=0&official=1";

/// One room. The `v2` path needs the signature; this older one does not.
pub const DETAIL_URL: &str = "https://api.yikeweiqi.com/golive/dtl?id=";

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

    /// The official rooms, Go only. The key and client version come from Yike's web client: read
    /// once, kept for the session. If a Yike deploy rotates the key or asks for a newer version
    /// (the list answers `1403` or `1405`), both are read again once.
    pub async fn list(&self) -> Result<Vec<LiveSummary>, LiveError> {
        let mut reread = true;
        loop {
            let key = self.credentials().await?;
            match self
                .get(LIST_URL, Some(&key))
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
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListRow {
    id: u64,
    #[serde(default)]
    game_name: String,
    #[serde(default)]
    black_name: String,
    #[serde(default)]
    white_name: String,
    #[serde(default)]
    game_date: String,
    #[serde(default)]
    broadcast_time: String,
    #[serde(default, deserialize_with = "lenient::number")]
    hands_count: u32,
    #[serde(default, deserialize_with = "lenient::number")]
    status: u32,
    #[serde(default)]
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
    #[serde(default)]
    content: String,
    #[serde(default, deserialize_with = "lenient::number")]
    hands_count: u32,
    #[serde(default, deserialize_with = "lenient::number")]
    status: u32,
    #[serde(default)]
    game_result: String,
    #[serde(default)]
    game_name: String,
    #[serde(default)]
    black_player: String,
    #[serde(default)]
    white_player: String,
}

/// Names the source gives a room; empty is the same as absent.
fn text(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// The rooms a list shows: Go only, and only the ones whose status Aji knows.
pub fn parse_list(body: &[u8]) -> Result<Vec<LiveSummary>, LiveError> {
    let result = Envelope::read(body)?;
    let list: ListResult =
        serde_json::from_value(result).map_err(|e| LiveError::NotJson(e.to_string()))?;
    Ok(list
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
        .collect())
}

pub fn parse_detail(room: &RoomId, body: &[u8]) -> Result<LiveRecord, LiveError> {
    let result = Envelope::read(body)?;
    let detail: DetailResult =
        serde_json::from_value(result).map_err(|e| LiveError::NotJson(e.to_string()))?;
    let live = detail.live.filter(|live| !live.content.trim().is_empty());
    let Some(live) = live else {
        return Err(LiveError::Empty);
    };
    let status = u8::try_from(live.status)
        .ok()
        .and_then(LiveStatus::from_yike)
        .unwrap_or(LiveStatus::Finished);
    Ok(LiveRecord {
        room: room.clone(),
        sgf: live.content,
        moves: live.hands_count,
        status,
        result: text(&live.game_result),
        event: live.game_name.trim().to_owned(),
        black: live.black_player.trim().to_owned(),
        white: live.white_player.trim().to_owned(),
    })
}
