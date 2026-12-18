//! Parsing and signing, against answers Yike gave on 2026-12-04 and kept in `tests/fixtures/`.
//! Nothing here touches the network.

use aji_live::yike::{
    bundle_url, check_sum, credentials_from_bundle, parse_detail, parse_history,
    parse_history_record, parse_link, parse_list, parse_players, signed_headers,
};
use aji_live::{Credentials, GameId, HistoryRecord, LiveError, LiveStatus, PlayerId, RoomId};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("the fixture is committed")
}

fn room(id: &str) -> RoomId {
    RoomId::new(id).expect("a fixture's id is a number")
}

#[test]
fn the_list_keeps_go_and_drops_football() {
    let page = parse_list(&fixture("list-official.json")).expect("a recorded list parses");
    assert!(page.more, "a full page may have an older one");
    let rooms = page.rooms;
    assert_eq!(rooms.len(), 18, "two of the twenty rooms are football");
    assert!(
        rooms.iter().all(|room| !room.event.contains('球')),
        "no football line survives"
    );
    let first = &rooms[0];
    assert_eq!(first.room.as_str(), "199703");
    assert_eq!(first.status, LiveStatus::Live);
    assert_eq!(first.event, "高水平对弈");
    assert_eq!(first.black, "晓晓");
    assert_eq!(first.white, "天天");
    assert_eq!(first.date, "2026-12-04");
    assert_eq!(first.start_time, "23:00");
    assert_eq!(first.relayed_by.as_deref(), Some("弈客直播员"));
}

#[test]
fn an_upcoming_and_a_finished_room_read_alike() {
    let rooms = parse_list(&fixture("list-official.json"))
        .expect("a recorded list parses")
        .rooms;
    let upcoming = rooms
        .iter()
        .find(|room| room.start_time == "12:30" && room.status == LiveStatus::Upcoming)
        .expect("the list has an upcoming round");
    assert!(upcoming.event.contains("湾区杯"));
    assert_eq!(upcoming.moves, 0);
    assert_eq!(upcoming.result, None);
    let finished = rooms
        .iter()
        .find(|room| room.room.as_str() == "199660")
        .expect("the list has the Wu Qingyuan Cup room");
    assert_eq!(finished.status, LiveStatus::Finished);
    assert_eq!(finished.moves, 242);
    assert_eq!(finished.result.as_deref(), Some("白中盘胜"));
}

#[test]
fn a_finished_room_gives_its_whole_sgf() {
    let record = parse_detail(&room("199660"), &fixture("detail-finished.json"))
        .expect("a recorded room parses");
    assert_eq!(record.room.as_str(), "199660");
    assert_eq!(record.moves, 242);
    assert_eq!(record.status, LiveStatus::Finished);
    assert_eq!(record.result.as_deref(), Some("白中盘胜"));
    assert_eq!(record.event, "第9届吴清源杯世界女子公开赛16强赛");
    assert_eq!(record.black, "陆敏全");
    assert_eq!(record.white, "仲邑堇");
    assert!(record.sgf.starts_with("(;GM[1]FF[4]"));
    assert_eq!(record.sgf.matches(';').count(), 243, "a root and 242 moves");
    assert_eq!(
        aji_live::yike::room_link(&record.room),
        "https://home.yikeweiqi.com/#/live/room/199660"
    );
}

#[test]
fn a_live_room_can_be_read_before_it_ends() {
    let record = parse_detail(&room("199703"), &fixture("detail-live.json"))
        .expect("a recorded room parses");
    assert_eq!(record.status, LiveStatus::Live);
    assert_eq!(record.result, None);
    assert!(record.moves > 0);
}

#[test]
fn a_room_without_a_record_is_an_error() {
    let body = br#"{"Status":1200,"Result":{"live":{"Content":"","HandsCount":"0"}}}"#;
    assert_eq!(parse_detail(&room("1"), body), Err(LiveError::Empty));
    let body = br#"{"Status":1200,"Result":{"live":null}}"#;
    assert_eq!(parse_detail(&room("1"), body), Err(LiveError::Empty));
}

#[test]
fn an_upcoming_room_without_a_record_reads_with_no_moves() {
    let body = br#"{"Status":1200,"Result":{"live":{"Content":"","HandsCount":"0","Status":"1","GameDate":"2026-12-18"}}}"#;
    let record = parse_detail(&room("1"), body).expect("an upcoming room reads");
    assert_eq!(record.status, LiveStatus::Upcoming);
    assert_eq!(record.sgf, "");
    assert_eq!(record.moves, 0);
    assert_eq!(record.date, "2026-12-18");
    let live = br#"{"Status":1200,"Result":{"live":{"Content":"","HandsCount":"0","Status":"2"}}}"#;
    assert_eq!(parse_detail(&room("1"), live), Err(LiveError::Empty));
}

#[test]
fn a_live_record_carries_its_date() {
    let record = parse_detail(&room("199703"), &fixture("detail-live.json")).unwrap();
    assert_eq!(record.date, "2026-12-04");
}

#[test]
fn a_rejected_key_is_reported_as_such() {
    let body = br#"{"Status":1403,"Result":[],"Message":"invalid access token"}"#;
    assert_eq!(parse_list(body), Err(LiveError::KeyRejected));
}

#[test]
fn an_old_client_and_an_html_page_are_reported() {
    let body = br#"{"Status":1405,"Result":[],"Message":"please update"}"#;
    assert!(matches!(parse_list(body), Err(LiveError::ClientTooOld)));
    let body = br#"{"Status":1500,"Result":[],"Message":"boom"}"#;
    assert!(matches!(
        parse_list(body),
        Err(LiveError::Refused { status: 1500, .. })
    ));
    // Yike answers some requests with an HTML 500 page instead of JSON.
    let html = b"<!DOCTYPE html><html><body><h1>500 Internal Server Error</h1></body></html>";
    assert!(matches!(parse_list(html), Err(LiveError::NotJson(_))));
    assert!(matches!(
        parse_detail(&room("1"), html),
        Err(LiveError::NotJson(_))
    ));
}

#[test]
fn a_room_the_source_does_not_list_still_reads() {
    // The football rooms are dropped from the list, but their record still parses: the filter is
    // the list's, not the parser's.
    let record = parse_detail(&room("199679"), &fixture("detail-football.json"))
        .expect("a recorded room parses");
    assert_eq!(record.status, LiveStatus::Upcoming);
    assert_eq!(record.moves, 0);
    assert!(record.sgf.starts_with("(;GM[1]"));
}

#[test]
fn links_from_yikes_web_client_find_the_room() {
    for link in [
        "https://home.yikeweiqi.com/#/live/room/199660",
        "https://home.yikeweiqi.com/#/live/room/199660/2",
        "https://home.yikeweiqi.com/#/live/new-room/199660/1",
        "https://home.yikeweiqi.com/#/live/board/199660",
        "home.yikeweiqi.com/#/live/room/199660?from=wx",
        "#/live/room/199660",
    ] {
        assert_eq!(
            parse_link(link).as_ref().map(RoomId::as_str),
            Some("199660"),
            "{link}"
        );
    }
    for link in [
        "https://home.yikeweiqi.com/#/live",
        "https://home.yikeweiqi.com/#/gonews/detail/30401",
        "https://home.yikeweiqi.com/#/live/room/abc",
        "https://home.yikeweiqi.com/#/live/room/",
        "",
        "199660",
    ] {
        assert_eq!(parse_link(link), None, "{link}");
    }
}

#[test]
fn a_room_id_is_a_decimal_number() {
    assert!(RoomId::new("199660").is_some());
    assert!(RoomId::new("0").is_some());
    assert!(RoomId::new("").is_none());
    assert!(RoomId::new("1996 60").is_none());
    assert!(RoomId::new("19966012345").is_none(), "over ten digits");
    assert!(RoomId::new("-1").is_none());
}

#[test]
fn the_signature_is_sha1_of_secret_nonce_and_time() {
    // A vector computed independently of this code.
    assert_eq!(
        check_sum("secret", 123, 1_700_000_000_000),
        "d77d3790b17d33646886141e8a38ab65fde3c21f"
    );
}

#[test]
fn the_home_page_names_the_desktop_bundle() {
    // Yike writes the attribute unquoted and stamps the URL on every build.
    let html = "<script type=text/javascript \
        src=/static/js/desktop.0123456789abcdef.js?1796366033538></script>";
    assert_eq!(
        bundle_url(html).as_deref(),
        Some("https://home.yikeweiqi.com/static/js/desktop.0123456789abcdef.js?1796366033538")
    );
    // A quoted attribute works too, and a page without the bundle names nothing.
    let quoted = r#"<script src="/static/js/desktop.abc.js"></script>"#;
    assert_eq!(
        bundle_url(quoted).as_deref(),
        Some("https://home.yikeweiqi.com/static/js/desktop.abc.js")
    );
    assert_eq!(bundle_url("<html><body>no scripts</body></html>"), None);
}

#[test]
fn the_bundle_carries_the_signing_values() {
    // The shape of the bundle's signing helpers, with made-up values.
    let js = r#"((u={appSecret:"test-secret",AppKey:"test-key"}).appSecret+s);return{AppKey:u.AppKey,CheckSum:p,version:96813,usertoken:e}"#;
    assert_eq!(
        credentials_from_bundle(js),
        Some(Credentials {
            app_key: "test-key".to_owned(),
            app_secret: "test-secret".to_owned(),
            version: "96813".to_owned(),
        })
    );
    // A quoted version is read too, and a bundle without one leaves it empty for the fallback.
    let quoted = r#"{AppKey:"test-key",appSecret:"test-secret",CheckSum:p,version:"123456"}"#;
    assert_eq!(
        credentials_from_bundle(quoted).map(|key| key.version),
        Some("123456".to_owned())
    );
    let unversioned = r#"((u={appSecret:"test-secret",AppKey:"test-key"}))"#;
    assert_eq!(
        credentials_from_bundle(unversioned).map(|key| key.version),
        Some(String::new())
    );
    // Copying the values into the headers is not a literal, and a sentence is not a key.
    assert_eq!(credentials_from_bundle("return{AppKey:u.AppKey}"), None);
    assert_eq!(
        credentials_from_bundle(r#"{AppKey:"not a key",appSecret:"test-secret"}"#),
        None
    );
    assert_eq!(credentials_from_bundle(""), None);
}

#[test]
fn the_signed_headers_carry_the_sources_key_and_no_account() {
    let key = Credentials {
        app_key: " an-app-key ".to_owned(),
        app_secret: "a-secret".to_owned(),
        version: String::new(),
    };
    let headers: Vec<(&str, String)> = signed_headers(&key, 123, 1_700_000_000_000);
    let get = |name: &str| {
        headers
            .iter()
            .find(|(header, _)| *header == name)
            .map(|(_, value)| value.clone())
    };
    assert_eq!(get("AppKey").as_deref(), Some("an-app-key"), "trimmed");
    assert_eq!(get("Nonce").as_deref(), Some("123"));
    assert_eq!(get("CurTime").as_deref(), Some("1700000000000"));
    assert_eq!(
        get("CheckSum").as_deref(),
        Some(check_sum("a-secret", 123, 1_700_000_000_000).as_str())
    );
    assert_eq!(get("usertoken").as_deref(), Some("-1"), "no account");
    assert_eq!(get("Platform").as_deref(), Some("H5"));
    assert_eq!(get("version").as_deref(), Some("96813"), "the fallback");
    let versioned = Credentials {
        version: " 123456 ".to_owned(),
        ..key
    };
    let version_of = |key: &Credentials| {
        signed_headers(key, 1, 2)
            .into_iter()
            .find(|(name, _)| *name == "version")
            .map(|(_, value)| value)
    };
    assert_eq!(version_of(&versioned).as_deref(), Some("123456"), "trimmed");
    assert!(Credentials::default().is_set().eq(&false));
}

#[test]
fn a_player_search_puts_the_exact_name_first_and_drops_hex_ids() {
    // The endpoint matches prefixes, so a query for a full name can also match longer names.
    let body = r#"{"matches":[
        {"name":"柯洁二","pid":"1200"},
        {"name":"柯洁","pid":"1195"},
        {"name":"hex","pid":"4c412fb5"}
    ]}"#
    .as_bytes();
    let players = parse_players("柯洁", body).expect("a search answer parses");
    assert_eq!(players.len(), 2, "the hex pid is dropped");
    assert_eq!(players[0].name, "柯洁");
    assert_eq!(players[0].pid.as_str(), "1195");
    assert_eq!(players[1].pid.as_str(), "1200");
    assert!(PlayerId::new("1195").is_some());
    assert!(PlayerId::new("4c412fb5").is_none());
    assert_eq!(
        parse_players("柯洁", &fixture("players-ke-jie.json"))
            .expect("the recorded search parses")
            .len(),
        1
    );
}

#[test]
fn a_players_history_lists_the_archive() {
    let page = parse_history(&fixture("history-ke-jie.json")).expect("a recorded history parses");
    assert_eq!(page.total, 939);
    assert_eq!(page.games.len(), 20);
    let first = &page.games[0];
    assert_eq!(first.game.as_str(), "130101");
    assert_eq!(first.event, "第2届新韩银行世界棋仙战中国预选赛");
    assert_eq!(first.date, "2026-11-02");
    assert_eq!(first.black, "柯洁");
    assert_eq!(first.white, "江维杰");
    assert_eq!(first.black_rank, "九段");
    assert_eq!(first.komi, Some(6.5));
    assert_eq!(first.result.as_deref(), Some("白中盘胜"));
}

#[test]
fn an_archived_game_adds_its_metadata_to_the_root() {
    let game = GameId::new("57074").expect("a fixture's id is a number");
    let record =
        parse_history_record(&game, &fixture("history-game.json")).expect("a recorded game parses");
    assert_eq!(record.black, "柯洁");
    assert_eq!(record.white, "胡然闵");
    assert_eq!(record.date, "2008-12-16");
    assert_eq!(record.komi, Some(7.5));
    assert_eq!(record.result.as_deref(), Some("黑胜1又3/4子"));

    let sgf = record.sgf_with_metadata();
    assert!(
        sgf.starts_with(
            "(;GM[1]FF[4]CA[UTF-8]SZ[19]KM[7.5]PB[柯洁]PW[胡然闵]RE[黑胜1又3/4子]\
             DT[2008-12-16]EV[第3届理光杯新秀赛网络预选第一轮];B[qd];W[dd]"
        ),
        "{sgf}"
    );
    assert!(sgf.ends_with(')'));
    assert_eq!(
        sgf.matches(';').count(),
        record.sgf.matches(';').count(),
        "the moves are kept"
    );
    assert_eq!(sgf.matches("EV[").count(), 1, "the empty root is replaced");
}

#[test]
fn a_game_without_a_record_is_empty() {
    let game = GameId::new("1").expect("a number");
    assert_eq!(
        parse_history_record(&game, br#"{"code":1,"msg":"no such game"}"#),
        Err(LiveError::Empty)
    );
    assert_eq!(
        parse_history_record(&game, br#"{"sgf":"(;EV[])"}"#),
        Err(LiveError::Empty)
    );
    assert_eq!(
        parse_history_record(&game, br#"{"sgf":""}"#),
        Err(LiveError::Empty)
    );
}

#[test]
fn sgf_property_text_is_escaped() {
    let record = HistoryRecord {
        game: GameId::new("1").expect("a number"),
        sgf: "(;EV[];B[pd])".to_owned(),
        event: r"A [bracket] \ test".to_owned(),
        date: "2026-12-11".to_owned(),
        black: "B".to_owned(),
        white: "W".to_owned(),
        komi: Some(6.5),
        result: None,
    };
    assert_eq!(
        record.sgf_with_metadata(),
        r"(;GM[1]FF[4]CA[UTF-8]SZ[19]KM[6.5]PB[B]PW[W]DT[2026-12-11]EV[A [bracket\] \\ test];B[pd])"
    );
}

#[test]
fn a_null_text_field_reads_as_empty() {
    // On 2026-12-14 a live room in the official list carried `"GameResult":null`; one such row
    // failed the whole page.
    let body = br#"{"Status":1200,"Result":{"list":[
        {"Id":200505,"GameName":"Cup","BlackName":"A","WhiteName":null,"GameDate":"2026-12-14",
         "BroadcastTime":null,"HandsCount":37,"Status":2,"GameResult":null,"LiveMember":null}]}}"#;
    let page = parse_list(body).expect("a row with null text still parses");
    assert_eq!(page.rooms.len(), 1);
    let row = &page.rooms[0];
    assert_eq!(row.result, None);
    assert_eq!(row.white, "");
    assert_eq!(row.start_time, "");
    assert_eq!(row.moves, 37);

    let body = br#"{"Status":1200,"Result":{"live":{"Content":"(;SZ[19];B[pd])","HandsCount":1,
        "Status":2,"GameResult":null,"GameName":null,"BlackPlayer":null,"WhitePlayer":null}}}"#;
    let record = parse_detail(&room("1"), body).expect("a detail with null text still parses");
    assert_eq!(record.moves, 1);

    let body = br#"{"total":1,"games":[{"id":"57074","event":null,"date":"2008-12-16",
        "black":"Ke Jie","white":null,"black_rank":null,"white_rank":null,"komi":null,"result":null}]}"#;
    let page = parse_history(body).expect("a history row with null text still parses");
    assert_eq!(page.games.len(), 1);
    assert_eq!(page.games[0].result, None);
    assert_eq!(page.games[0].komi, None);

    let body = br#"{"matches":[{"name":null,"pid":"1"},{"name":"Ke Jie","pid":"1195"}]}"#;
    let players = parse_players("Ke Jie", body).expect("a search with null text still parses");
    assert_eq!(players.len(), 1);
}
