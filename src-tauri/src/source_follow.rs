//! Following a game at its source (live-follow design, section 4): a task fetches the source's
//! whole line on L7's schedule and merges each answer into the open game. Not `follow.rs`, which
//! follows the engine's results.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aji_core::game::{LineDiff, SourceLine};
use aji_core::sgf::{SgfNode, SgfProp, SgfTree, parse_sgf, write_sgf};
use aji_live::yike::YikeSource;
use aji_live::{LiveError, LiveRecord, LiveStatus, RoomId};
use tokio::sync::Notify;
use tokio::task::AbortHandle;

use crate::follow;
use crate::game::GameSession;
use crate::protocol::{
    AppEvent, ErrorCode, FollowSource, FollowState, FollowStatus, ProtocolError, TrendChange,
};
use crate::service::{AppContext, publish, push_trend};

/// One fetch's answer, whatever the source.
#[derive(Debug, Clone)]
pub struct Fetched {
    pub line: SourceLine,
    pub status: LiveStatus,
    pub result: Option<String>,
    /// The record as an SGF with its metadata, so a follow that has no moves yet can reopen the
    /// game when its real start differs (an upcoming room with handicap stones). Fox has none.
    pub record: Option<String>,
}

pub type FetchFuture<'a> = Pin<Box<dyn Future<Output = Result<Fetched, LiveError>> + Send + 'a>>;

/// Where a followed game's line comes from.
pub trait LineSource: Send + Sync + 'static {
    fn fetch(&self) -> FetchFuture<'_>;
}

/// What is followed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowInfo {
    pub source: FollowSource,
    pub room: String,
    pub link: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    Finished,
    Stopped,
    OtherGame,
    Restart,
    Quit,
}

/// The one follow the backend runs, if any.
pub struct SourceFollow {
    state: Option<FollowState>,
    task: Option<AbortHandle>,
    visible: bool,
    wake: Arc<Notify>,
}

impl Default for SourceFollow {
    fn default() -> Self {
        SourceFollow {
            state: None,
            task: None,
            visible: true,
            wake: Arc::new(Notify::new()),
        }
    }
}

fn lock(ctx: &AppContext) -> std::sync::MutexGuard<'_, SourceFollow> {
    ctx.source_follow.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn state(ctx: &AppContext) -> Option<FollowState> {
    lock(ctx).state.clone()
}

/// How long to wait before the next fetch (L7).
pub fn next_wait(status: LiveStatus, visible: bool, failures: u32) -> Duration {
    let base: u64 = if status == LiveStatus::Live && visible {
        5
    } else {
        30
    };
    let wait = base.saturating_mul(1u64 << failures.min(16));
    Duration::from_secs(wait.min(120))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn emit(ctx: &AppContext, state: Option<FollowState>) {
    ctx.events.emit(AppEvent::FollowState { state });
}

/// Updates the running follow's state and tells the clients.
fn update(ctx: &AppContext, change: impl FnOnce(&mut FollowState)) {
    let state = {
        let mut follow = lock(ctx);
        let Some(state) = follow.state.as_mut() else {
            return;
        };
        change(state);
        state.clone()
    };
    emit(ctx, Some(state));
}

/// Starts following `source` for the open game, ending any other follow.
pub async fn start(
    ctx: &AppContext,
    source: Arc<dyn LineSource>,
    info: FollowInfo,
    status: FollowStatus,
) {
    let revision = ctx.game.lock().await.game_revision;
    let state = FollowState {
        source: info.source,
        room: info.room,
        link: info.link,
        status,
        moves: ctx.game.lock().await.source_len(),
        result: None,
        last_fetch_ms: None,
        next_fetch_ms: None,
        error: None,
    };
    {
        let mut follow = lock(ctx);
        if let Some(task) = follow.task.take() {
            task.abort();
        }
        follow.state = Some(state.clone());
        let live = match status {
            FollowStatus::Upcoming => LiveStatus::Upcoming,
            _ => LiveStatus::Live,
        };
        let task = tokio::spawn(run(ctx.clone(), source, revision, live));
        follow.task = Some(task.abort_handle());
    }
    emit(ctx, Some(state));
}

/// Ends the follow without waiting for its task and without the game lock. A finished or
/// restarted follow leaves its last state for the line to show until `FollowStop` clears it.
pub fn stop(ctx: &AppContext, reason: StopReason) {
    let state = {
        let mut follow = lock(ctx);
        let running = follow.task.take();
        if let Some(task) = &running {
            task.abort();
        }
        let last = match reason {
            StopReason::Finished | StopReason::Restart => follow.state.take().map(|mut s| {
                if reason == StopReason::Restart {
                    s.status = FollowStatus::OtherGame;
                }
                s.next_fetch_ms = None;
                s
            }),
            _ => {
                if running.is_none() && follow.state.is_none() {
                    return;
                }
                None
            }
        };
        follow.state = last.clone();
        last
    };
    emit(ctx, state);
}

pub fn set_visible(ctx: &AppContext, visible: bool) {
    let mut follow = lock(ctx);
    if follow.visible != visible {
        follow.visible = visible;
        follow.wake.notify_one();
    }
}

fn error_code(error: &LiveError) -> ErrorCode {
    ProtocolError::from(error.clone()).code
}

async fn run(ctx: AppContext, source: Arc<dyn LineSource>, mut revision: u64, live: LiveStatus) {
    let mut status = live;
    let mut failures = 0;
    loop {
        let (visible, wake) = {
            let follow = lock(&ctx);
            (follow.visible, Arc::clone(&follow.wake))
        };
        let wait = next_wait(status, visible, failures);
        update(&ctx, |s| {
            s.next_fetch_ms = Some(now_ms() + wait.as_millis() as u64)
        });
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = wake.notified() => continue,
        }
        match source.fetch().await {
            Err(error) => {
                failures += 1;
                update(&ctx, |s| {
                    s.status = FollowStatus::Failing;
                    s.error = Some(error_code(&error));
                });
            }
            Ok(fetched) => {
                failures = 0;
                status = fetched.status;
                match round(&ctx, fetched, revision).await {
                    Some(next) => revision = next,
                    None => return,
                }
            }
        }
    }
}

/// Merges one answer into the game. Returns the game revision to follow next, or `None` once
/// the follow ended.
async fn round(ctx: &AppContext, fetched: Fetched, revision: u64) -> Option<u64> {
    let mut session = ctx.game.lock().await;
    if session.game_revision != revision {
        stop(ctx, StopReason::OtherGame);
        return None;
    }
    let (line, tree, current) = (
        session.line_revision,
        session.tree_revision,
        session.current_node(),
    );
    let merged = session.merge(&fetched.line);
    let mut revision = revision;
    if merged.diff == LineDiff::Restart {
        let reopened = (session.source_len() == 0 && !session.changed())
            .then_some(fetched.record.as_deref())
            .flatten()
            .and_then(|sgf| reopen(&session, sgf));
        let Some(next) = reopened else {
            session.end_source();
            publish(ctx, &session, false, false).await;
            stop(ctx, StopReason::Restart);
            return None;
        };
        follow::stop_job(ctx).await;
        session.replace(next);
        revision = session.game_revision;
        publish(ctx, &session, false, true).await;
        ctx.events.emit(AppEvent::GameTree {
            tree: session.tree(),
        });
        push_trend(ctx, &session, TrendChange::Reset).await;
    } else if merged.diff != LineDiff::Same {
        let line_changed = session.line_revision != line;
        publish(
            ctx,
            &session,
            false,
            current != session.current_node() || line_changed,
        )
        .await;
        if session.tree_revision != tree {
            ctx.events.emit(AppEvent::GameTree {
                tree: session.tree(),
            });
        }
        if line_changed {
            push_trend(ctx, &session, TrendChange::LineChanged).await;
        }
        let options = follow::lock(ctx).flow.options();
        if merged.added > 0
            && let Some(options) = options
        {
            follow::stop_job(ctx).await;
            if let Err(e) = follow::start_on(ctx, &session, options).await {
                eprintln!("aji: cannot analyse the followed game: {}", e.message);
            }
        }
    }
    let moves = session.source_len();
    if fetched.status == LiveStatus::Finished {
        if let Some(result) = &fetched.result {
            session.write_result(result);
        }
        session.end_source();
        publish(ctx, &session, false, false).await;
        update(ctx, |s| {
            s.status = FollowStatus::Finished;
            s.moves = moves;
            s.result.clone_from(&fetched.result);
            s.last_fetch_ms = Some(now_ms());
            s.error = None;
        });
        stop(ctx, StopReason::Finished);
        return None;
    }
    update(ctx, |s| {
        s.status = match fetched.status {
            LiveStatus::Upcoming => FollowStatus::Upcoming,
            _ => FollowStatus::Live,
        };
        s.moves = moves;
        s.last_fetch_ms = Some(now_ms());
        s.error = None;
    });
    Some(revision)
}

/// The game of `sgf`, followed from its own start, at its last move.
fn reopen(old: &GameSession, sgf: &str) -> Option<GameSession> {
    let mut next = GameSession::open("live.sgf", sgf.as_bytes(), old.rules()).ok()?;
    next.open_at_end();
    next.begin_source();
    Some(next)
}

/// The record as an SGF with the live room's players, event and date on the root where the
/// record lacks them, and `note` (the source and the room's link) added to the root comment.
pub fn live_record_sgf(record: &LiveRecord, note: Option<&str>) -> String {
    let text = if record.sgf.trim().is_empty() {
        "(;GM[1]FF[4]SZ[19])"
    } else {
        record.sgf.as_str()
    };
    let Some(mut tree) = parse_sgf(text)
        .ok()
        .and_then(|c| c.games.into_iter().next())
    else {
        return text.to_owned();
    };
    if tree.nodes.is_empty() {
        tree.nodes.push(SgfNode::default());
    }
    let root = &mut tree.nodes[0];
    for (id, value) in [
        ("PB", &record.black),
        ("PW", &record.white),
        ("EV", &record.event),
        ("DT", &record.date),
    ] {
        let missing = root.first(id).is_none_or(|v| v.trim().is_empty());
        if missing && !value.trim().is_empty() {
            set(root, id, value.trim().to_owned());
        }
    }
    if let Some(note) = note.map(str::trim).filter(|n| !n.is_empty()) {
        let comment = match root.first("C").map(str::trim).filter(|c| !c.is_empty()) {
            Some(own) => format!("{own}\n\n{note}"),
            None => note.to_owned(),
        };
        set(root, "C", comment);
    }
    write_sgf(&[tree])
}

fn set(node: &mut SgfNode, id: &str, value: String) {
    node.props.retain(|p| p.id != id);
    node.props.push(SgfProp {
        id: id.to_owned(),
        values: vec![value],
    });
}

/// A live record's line, read the way a followed game reads its own.
pub fn yike_line(record: &LiveRecord, note: Option<&str>) -> Option<SourceLine> {
    let sgf = live_record_sgf(record, note);
    let tree: SgfTree = parse_sgf(&sgf).ok()?.games.into_iter().next()?;
    SourceLine::from_sgf(&tree).ok()
}

/// A Yike room as a line source.
pub struct YikeLine {
    pub source: YikeSource,
    pub room: RoomId,
    pub note: Option<String>,
}

impl LineSource for YikeLine {
    fn fetch(&self) -> FetchFuture<'_> {
        Box::pin(async move {
            let record = self.source.fetch(&self.room).await?;
            let line = yike_line(&record, self.note.as_deref()).ok_or(LiveError::Empty)?;
            Ok(Fetched {
                line,
                status: record.status,
                result: record.result.clone(),
                record: Some(live_record_sgf(&record, self.note.as_deref())),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Arc;
    use std::time::Duration;

    use aji_core::game::{AnalysisRules, SourceLine};
    use aji_core::sgf::parse_sgf;
    use aji_live::{LiveError, LiveStatus};
    use tokio::time::{Instant, sleep};

    use super::*;
    use crate::game::GameSession;
    use crate::protocol::{AppEvent, ErrorCode, FollowSource, FollowStatus};
    use crate::service::tests::{Recorded, ctx_with};
    use crate::service::{AppContext, install_game};

    fn fetched(sgf: &str, status: LiveStatus) -> Fetched {
        let tree = parse_sgf(sgf).unwrap().games.into_iter().next().unwrap();
        Fetched {
            line: SourceLine::from_sgf(&tree).unwrap(),
            status,
            result: None,
            record: Some(sgf.to_owned()),
        }
    }

    /// A source that hands out queued answers, then repeats its last good one.
    struct Fake {
        answers: std::sync::Mutex<VecDeque<Result<Fetched, LiveError>>>,
        last: std::sync::Mutex<Option<Fetched>>,
        calls: std::sync::Mutex<Vec<Instant>>,
        delay: Duration,
    }

    impl Fake {
        fn new(answers: Vec<Result<Fetched, LiveError>>) -> Arc<Fake> {
            Self::slow(answers, Duration::ZERO)
        }

        fn slow(answers: Vec<Result<Fetched, LiveError>>, delay: Duration) -> Arc<Fake> {
            Arc::new(Fake {
                answers: std::sync::Mutex::new(answers.into()),
                last: std::sync::Mutex::default(),
                calls: std::sync::Mutex::default(),
                delay,
            })
        }

        fn calls(&self, since: Instant) -> Vec<u64> {
            let calls = self.calls.lock().unwrap();
            calls.iter().map(|at| (*at - since).as_secs()).collect()
        }
    }

    impl LineSource for Fake {
        fn fetch(&self) -> FetchFuture<'_> {
            Box::pin(async move {
                self.calls.lock().unwrap().push(Instant::now());
                sleep(self.delay).await;
                let next = self.answers.lock().unwrap().pop_front();
                match next {
                    Some(Ok(answer)) => {
                        *self.last.lock().unwrap() = Some(answer.clone());
                        Ok(answer)
                    }
                    Some(Err(e)) => Err(e),
                    None => Ok(self.last.lock().unwrap().clone().expect("an answer")),
                }
            })
        }
    }

    fn info() -> FollowInfo {
        FollowInfo {
            source: FollowSource::Yike,
            room: "1".into(),
            link: "https://home.yikeweiqi.com/#/live/room/1".into(),
        }
    }

    /// A context whose game is `sgf`, followed by `source` from now on.
    async fn following(
        sgf: &str,
        source: Arc<Fake>,
        status: FollowStatus,
    ) -> (AppContext, Arc<Recorded>) {
        let events = Arc::new(Recorded::default());
        let ctx = ctx_with(events.clone());
        let mut session =
            GameSession::open("live.sgf", sgf.as_bytes(), AnalysisRules::Chinese).unwrap();
        session.open_at_end();
        session.begin_source();
        install_game(&ctx, session, Vec::new(), None, None)
            .await
            .unwrap();
        start(&ctx, source, info(), status).await;
        (ctx, events)
    }

    fn states(events: &Recorded) -> Vec<Option<FollowState>> {
        events
            .take()
            .into_iter()
            .filter_map(|e| match e {
                AppEvent::FollowState { state } => Some(state),
                _ => None,
            })
            .collect()
    }

    const ONE: &str = "(;SZ[19];B[pd])";
    const TWO: &str = "(;SZ[19];B[pd];W[dp])";
    const THREE: &str = "(;SZ[19];B[pd];W[dp];B[pp])";
    const FIVE: &str = "(;SZ[19];B[pd];W[dp];B[pp];W[dd];B[fc])";

    #[test]
    fn the_wait_follows_l7() {
        let secs = |status, visible, failures| next_wait(status, visible, failures).as_secs();
        assert_eq!(secs(LiveStatus::Live, true, 0), 5);
        assert_eq!(secs(LiveStatus::Live, false, 0), 30);
        assert_eq!(secs(LiveStatus::Upcoming, true, 0), 30);
        let backoff: Vec<u64> = (1..=6).map(|n| secs(LiveStatus::Live, true, n)).collect();
        assert_eq!(backoff, [10, 20, 40, 80, 120, 120]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_followed_game_gains_moves_each_round() {
        let source = Fake::new(vec![
            Ok(fetched(TWO, LiveStatus::Live)),
            Ok(fetched(THREE, LiveStatus::Live)),
            Ok(fetched(FIVE, LiveStatus::Live)),
        ]);
        let (ctx, events) = following(ONE, source, FollowStatus::Live).await;
        let snapshots_before = events.count(|e| matches!(e, AppEvent::GameSnapshot { .. }));
        sleep(Duration::from_secs(16)).await;
        assert_eq!(ctx.game.lock().await.source_len(), 5);
        let snapshots = events.count(|e| matches!(e, AppEvent::GameSnapshot { .. }));
        assert!(snapshots >= snapshots_before + 2);
        let states = states(&events);
        assert!(states.len() >= 3);
        let last = states.last().unwrap().clone().unwrap();
        assert_eq!((last.status, last.moves), (FollowStatus::Live, 5));
        assert!(last.last_fetch_ms.is_some() && last.next_fetch_ms.is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn failures_back_off_and_recover() {
        let begin = Instant::now();
        let source = Fake::new(vec![
            Err(LiveError::Network("down".into())),
            Err(LiveError::Network("down".into())),
            Ok(fetched(TWO, LiveStatus::Live)),
        ]);
        let (ctx, events) = following(ONE, source.clone(), FollowStatus::Live).await;
        sleep(Duration::from_secs(6)).await;
        let failing = states(&events).pop().flatten().unwrap();
        assert_eq!(failing.status, FollowStatus::Failing);
        assert_eq!(failing.error, Some(ErrorCode::LiveUnavailable));
        sleep(Duration::from_secs(30)).await;
        assert_eq!(&source.calls(begin)[..3], [5, 15, 35]);
        let live = states(&events).pop().flatten().unwrap();
        assert_eq!((live.status, live.error), (FollowStatus::Live, None));
        assert_eq!(ctx.game.lock().await.source_len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_finished_answer_writes_the_result_and_stops() {
        let begin = Instant::now();
        let mut finished = fetched(TWO, LiveStatus::Finished);
        finished.result = Some("W+R".into());
        let source = Fake::new(vec![Ok(finished)]);
        let (ctx, events) = following(ONE, source.clone(), FollowStatus::Live).await;
        sleep(Duration::from_secs(60)).await;
        let session = ctx.game.lock().await;
        assert_eq!(session.snapshot().info.result.as_deref(), Some("W+R"));
        assert_eq!(session.source_len(), 2);
        assert!(!session.is_following());
        assert!(!session.changed());
        drop(session);
        let state = states(&events).pop().flatten().unwrap();
        assert_eq!(state.status, FollowStatus::Finished);
        assert_eq!(state.next_fetch_ms, None);
        assert_eq!(source.calls(begin), [5]);
    }

    #[tokio::test(start_paused = true)]
    async fn another_game_stops_the_follow_and_is_left_alone() {
        let begin = Instant::now();
        let source = Fake::slow(
            vec![Ok(fetched(FIVE, LiveStatus::Live))],
            Duration::from_secs(3),
        );
        let (ctx, events) = following(ONE, source.clone(), FollowStatus::Live).await;
        sleep(Duration::from_secs(6)).await;
        let next = GameSession::new(19, AnalysisRules::Chinese).unwrap();
        install_game(&ctx, next, Vec::new(), None, None)
            .await
            .unwrap();
        sleep(Duration::from_secs(30)).await;
        let session = ctx.game.lock().await;
        assert_eq!(session.source_tip(), None);
        assert!(!session.snapshot().has_moves);
        drop(session);
        assert_eq!(states(&events).pop(), Some(None));
        assert_eq!(source.calls(begin), [5]);
        assert!(state(&ctx).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn opening_a_file_stops_a_failing_follow() {
        let begin = Instant::now();
        let errors = (0..20)
            .map(|_| Err(LiveError::Network("down".into())))
            .collect();
        let source = Fake::new(errors);
        let (ctx, events) = following(ONE, source.clone(), FollowStatus::Live).await;
        sleep(Duration::from_secs(6)).await;
        let next =
            GameSession::open("other.sgf", b"(;SZ[19];B[aa])", AnalysisRules::Chinese).unwrap();
        install_game(&ctx, next, Vec::new(), None, None)
            .await
            .unwrap();
        assert!(state(&ctx).is_none());
        assert_eq!(states(&events).pop(), Some(None));
        sleep(Duration::from_secs(600)).await;
        assert_eq!(source.calls(begin), [5]);
    }

    #[tokio::test(start_paused = true)]
    async fn opening_a_file_closes_the_line_of_a_finished_follow() {
        let source = Fake::new(vec![Ok(fetched(TWO, LiveStatus::Finished))]);
        let (ctx, _) = following(ONE, source, FollowStatus::Live).await;
        sleep(Duration::from_secs(6)).await;
        assert_eq!(state(&ctx).unwrap().status, FollowStatus::Finished);
        let next =
            GameSession::open("other.sgf", b"(;SZ[19];B[aa])", AnalysisRules::Chinese).unwrap();
        install_game(&ctx, next, Vec::new(), None, None)
            .await
            .unwrap();
        assert!(state(&ctx).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_restart_stops_with_a_message() {
        let source = Fake::new(vec![Ok(fetched("(;SZ[13];B[dd])", LiveStatus::Live))]);
        let (ctx, events) = following(THREE, source, FollowStatus::Live).await;
        sleep(Duration::from_secs(6)).await;
        let state = states(&events).pop().flatten().unwrap();
        assert_eq!(state.status, FollowStatus::OtherGame);
        let session = ctx.game.lock().await;
        assert_eq!(session.source_len(), 3);
        assert!(!session.is_following());
    }

    #[tokio::test(start_paused = true)]
    async fn an_upcoming_game_takes_its_real_start() {
        let handicap = "(;SZ[19]HA[2]AB[dp][pd];W[qp])";
        let source = Fake::new(vec![
            Ok(fetched(handicap, LiveStatus::Live)),
            Ok(fetched(
                "(;SZ[19]HA[2]AB[dp][pd];W[qp];B[dd])",
                LiveStatus::Live,
            )),
        ]);
        let (ctx, events) = following("(;GM[1]FF[4]SZ[19])", source, FollowStatus::Upcoming).await;
        sleep(Duration::from_secs(31)).await;
        assert_eq!(ctx.game.lock().await.source_len(), 1);
        sleep(Duration::from_secs(10)).await;
        assert_eq!(ctx.game.lock().await.source_len(), 2);
        assert_eq!(
            states(&events).pop().flatten().unwrap().status,
            FollowStatus::Live
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_upcoming_game_the_owner_edited_stops_on_another_start() {
        let source = Fake::new(vec![Ok(fetched(
            "(;SZ[19]HA[2]AB[dp][pd];W[qp])",
            LiveStatus::Live,
        ))]);
        let (ctx, events) = following("(;GM[1]FF[4]SZ[19])", source, FollowStatus::Upcoming).await;
        crate::service::handle(
            &ctx,
            crate::protocol::Request::GameEdit {
                edit: crate::game::SessionEdit::SetComment {
                    node: 0,
                    text: Some("mine".into()),
                },
            },
        )
        .await
        .unwrap();
        sleep(Duration::from_secs(31)).await;
        assert_eq!(
            states(&events).pop().flatten().unwrap().status,
            FollowStatus::OtherGame
        );
        assert_eq!(ctx.game.lock().await.source_len(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_long_gap_merges_at_the_next_fetch() {
        let mut sgf = String::from("(;SZ[19]");
        for i in 0..41u8 {
            let color = if i % 2 == 0 { 'B' } else { 'W' };
            let (x, y) = (b'a' + i % 19, b'a' + i / 19 * 2);
            sgf.push_str(&format!(";{color}[{}{}]", x as char, y as char));
        }
        sgf.push(')');
        let source = Fake::new(vec![Ok(fetched(&sgf, LiveStatus::Live))]);
        let (ctx, _) = following(ONE, source, FollowStatus::Live).await;
        sleep(Duration::from_secs(6)).await;
        assert_eq!(ctx.game.lock().await.source_len(), 41);
    }

    #[tokio::test(start_paused = true)]
    async fn hiding_the_interface_slows_the_schedule() {
        let begin = Instant::now();
        let source = Fake::new(vec![Ok(fetched(ONE, LiveStatus::Live))]);
        let (ctx, _) = following(ONE, source.clone(), FollowStatus::Live).await;
        set_visible(&ctx, false);
        sleep(Duration::from_secs(40)).await;
        assert_eq!(source.calls(begin), [30]);
    }

    #[test]
    fn a_live_record_adds_its_metadata_and_note_to_the_root() {
        let body = std::fs::read(format!(
            "{}/../crates/aji-live/tests/fixtures/detail-live.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let room = aji_live::RoomId::new("199703").unwrap();
        let mut record = aji_live::yike::parse_detail(&room, &body).unwrap();
        let sgf = live_record_sgf(&record, Some("Yike live https://x"));
        let root = &parse_sgf(&sgf).unwrap().games[0].nodes[0];
        assert_eq!(root.first("PB"), Some(record.black.as_str()));
        assert_eq!(root.first("PW"), Some(record.white.as_str()));
        assert_eq!(root.first("EV"), Some(record.event.as_str()));
        assert_eq!(root.first("DT"), Some("2026-12-04"));
        assert_eq!(root.first("C"), Some("Yike live https://x"));

        record.sgf = "(;SZ[19]PB[Own]C[operator];B[pd])".into();
        let sgf = live_record_sgf(&record, Some("note"));
        let root = &parse_sgf(&sgf).unwrap().games[0].nodes[0];
        assert_eq!(root.first("PB"), Some("Own"));
        assert_eq!(root.first("C"), Some("operator\n\nnote"));

        record.sgf = String::new();
        let sgf = live_record_sgf(&record, None);
        let tree = parse_sgf(&sgf).unwrap().games.into_iter().next().unwrap();
        assert!(SourceLine::from_sgf(&tree).unwrap().moves.is_empty());
    }

    #[test]
    fn a_real_live_record_merges_with_itself_as_same() {
        let body = std::fs::read(format!(
            "{}/../crates/aji-live/tests/fixtures/detail-live.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let room = aji_live::RoomId::new("199703").unwrap();
        let record = aji_live::yike::parse_detail(&room, &body).unwrap();
        let sgf = live_record_sgf(&record, Some("Yike live https://x"));
        let mut session =
            GameSession::open("live.sgf", sgf.as_bytes(), AnalysisRules::Chinese).unwrap();
        session.begin_source();
        let line = yike_line(&record, None).unwrap();
        assert_eq!(session.merge(&line).diff, aji_core::game::LineDiff::Same);
        assert_eq!(session.source_len(), line.moves.len() as u32);

        // An operator's correction: the last move replaced by another.
        let mut corrected = record.clone();
        corrected.sgf = record.sgf.replacen("B[pd])", "B[pc])", 1);
        assert_ne!(corrected.sgf, record.sgf);
        let line = yike_line(&corrected, None).unwrap();
        assert!(matches!(
            session.merge(&line).diff,
            aji_core::game::LineDiff::Correct { .. }
        ));
    }
}
