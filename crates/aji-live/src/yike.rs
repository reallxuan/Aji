//! Yike (弈客): the source Aji follows professional games from.
//!
//! Two endpoints, both plain HTTPS JSON:
//!
//! - `golive/dtl?id=<id>` returns one room: the whole SGF in `Result.live.Content`, plus what the
//!   room is called and who relays it. It answers anonymously today, and following a game needs
//!   nothing else.
//! - `v2/golive/list` returns the rooms now upcoming, live and recently finished. It checks a
//!   request signature whose key Yike's own web client carries; Aji has none of its own and signs
//!   with the key the user entered ([`Credentials`]).
//!
//! Both refuse a request without `Accept-Language: zh-CN`: the server answers such a request with
//! an HTML 500. Every request here sends it.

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

/// The client version the signed requests name. Yike bumps this with its own deploys; when it
/// does, the old value stops being enough and the list fails with [`LiveError::ClientTooOld`]
/// rather than pretending to work.
pub const CLIENT_VERSION: &str = "96813";

/// Rooms are opened in a browser with this.
pub const ROOM_LINK: &str = "https://home.yikeweiqi.com/#/live/room/";

/// A game record is far smaller than this; anything larger is not one.
const MAX_BODY: usize = 2 * 1024 * 1024;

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

/// The signature Yike's web client sends: `SHA1(appSecret + nonce + curTime)`, lower-case hex.
pub fn check_sum(app_secret: &str, nonce: u64, cur_time: u64) -> String {
    let digest = digest::digest(
        &digest::SHA1_FOR_LEGACY_USE_ONLY,
        format!("{app_secret}{nonce}{cur_time}").as_bytes(),
    );
    hex::encode(digest.as_ref())
}

/// The headers a signed request carries. The user's own key goes in `AppKey`; `usertoken` names
/// no account, which is what keeps the call read-only.
pub fn signed_headers(key: &Credentials, nonce: u64, cur_time: u64) -> Vec<(&'static str, String)> {
    vec![
        ("AppKey", key.app_key.trim().to_owned()),
        ("Nonce", nonce.to_string()),
        ("CurTime", cur_time.to_string()),
        (
            "CheckSum",
            check_sum(key.app_secret.trim(), nonce, cur_time),
        ),
        ("version", CLIENT_VERSION.to_owned()),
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

/// Yike's two endpoints over one client. Cheap to clone: the client is a handle.
#[derive(Clone)]
pub struct YikeSource {
    client: reqwest::Client,
}

impl YikeSource {
    /// Takes a client the caller built: the app reuses the one that carries its own user agent and
    /// the system proxy. The crypto provider is installed first, so a test that builds a client of
    /// its own does not panic (the app installs it too; a second install is a no-op).
    pub fn new(client: reqwest::Client) -> Self {
        crate::ensure_crypto_provider();
        Self { client }
    }

    /// The official rooms, Go only. Needs the user's key: without one the answer is
    /// [`LiveError::NoKey`] and no request is made.
    pub async fn list(&self, key: &Credentials) -> Result<Vec<LiveSummary>, LiveError> {
        if !key.is_set() {
            return Err(LiveError::NoKey);
        }
        let body = self.get(LIST_URL, Some(key)).await?;
        parse_list(&body)
    }

    /// One room. Reads nothing about the account behind the key, so it needs none.
    pub async fn fetch(&self, room: &RoomId) -> Result<LiveRecord, LiveError> {
        let url = format!("{DETAIL_URL}{room}");
        let body = self.get(&url, None).await?;
        parse_detail(room, &body)
    }

    async fn get(&self, url: &str, signed: Option<&Credentials>) -> Result<Vec<u8>, LiveError> {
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
        if bytes.len() > MAX_BODY {
            return Err(LiveError::NotJson(format!(
                "the body is over {MAX_BODY} bytes"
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
