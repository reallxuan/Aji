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
use tokio::sync::{Notify, mpsc};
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

/// One report from a source that pushes its line, such as Fox's window: the line when it is
/// known, and how the source is doing.
#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub line: Option<SourceLine>,
    pub status: FollowStatus,
    pub waiting: u32,
    pub result: Option<String>,
    pub title: Option<String>,
    /// The source's own move number, which a game synced mid-way counts from its real start.
    pub number: Option<u32>,
    /// The source shows a position but not yet whose turn it is.
    pub held: bool,
}

/// What ends a pushed source: its capture thread or its replay.
pub type OnStop = Box<dyn FnOnce() + Send>;

/// The one follow the backend runs, if any.
pub struct SourceFollow {
    state: Option<FollowState>,
    task: Option<AbortHandle>,
    /// Counts follows, so a task stops only its own follow.
    task_id: u64,
    on_stop: Option<OnStop>,
    visible: bool,
    wake: Arc<Notify>,
    /// The Fox window followed, for `syncKeepBehind` and `syncReopen`.
    pub(crate) fox: Option<crate::fox_sync::FoxFollow>,
}

impl Default for SourceFollow {
    fn default() -> Self {
        SourceFollow {
            state: None,
            task: None,
            task_id: 0,
            on_stop: None,
            visible: true,
            wake: Arc::new(Notify::new()),
            fox: None,
        }
    }
}

pub(crate) fn lock(ctx: &AppContext) -> std::sync::MutexGuard<'_, SourceFollow> {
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

/// Updates follow `id`'s state, if it still runs, and tells the clients.
fn update(ctx: &AppContext, id: u64, change: impl FnOnce(&mut FollowState)) {
    let state = {
        let mut follow = lock(ctx);
        if follow.task_id != id {
            return;
        }
        let Some(state) = follow.state.as_mut() else {
            return;
        };
        change(state);
        state.clone()
    };
    emit(ctx, Some(state));
}

/// Ends any follow and starts a new one with `state`; `spawn` gets its id. The state goes out
/// before the task can report anything.
fn begin(
    ctx: &AppContext,
    state: FollowState,
    on_stop: Option<OnStop>,
    fox: Option<crate::fox_sync::FoxFollow>,
    spawn: impl FnOnce(u64) -> tokio::task::JoinHandle<()>,
) {
    let previous = {
        let mut follow = lock(ctx);
        if let Some(task) = follow.task.take() {
            task.abort();
        }
        follow.task_id += 1;
        follow.state = Some(state.clone());
        follow.fox = fox;
        // The first state goes out before the task can report anything, and the task starts
        // under the same lock, so no stop can fall between the two.
        emit(ctx, Some(state));
        let id = follow.task_id;
        follow.task = Some(spawn(id).abort_handle());
        std::mem::replace(&mut follow.on_stop, on_stop)
    };
    if let Some(stop) = previous {
        stop();
    }
}

fn first_state(info: FollowInfo, status: FollowStatus, moves: u32) -> FollowState {
    FollowState {
        source: info.source,
        room: info.room,
        link: info.link,
        status,
        moves,
        result: None,
        last_fetch_ms: None,
        next_fetch_ms: None,
        error: None,
        waiting: 0,
        title: None,
    }
}

/// Starts fetching `source` for the game of `revision` (the revision the open returned, so a
/// game opened meanwhile is never taken for it), ending any other follow.
pub async fn start(
    ctx: &AppContext,
    source: Arc<dyn LineSource>,
    info: FollowInfo,
    status: FollowStatus,
    revision: u64,
) {
    let moves = ctx.game.lock().await.source_len();
    let live = match status {
        FollowStatus::Upcoming => LiveStatus::Upcoming,
        _ => LiveStatus::Live,
    };
    let ctx2 = ctx.clone();
    begin(
        ctx,
        first_state(info, status, moves),
        None,
        None,
        move |id| tokio::spawn(run(ctx2, id, source, revision, live)),
    );
}

/// Starts following a source that pushes its updates on `updates`, for the game of `revision`.
/// `on_stop` ends the source when the follow ends.
pub async fn start_stream(
    ctx: &AppContext,
    info: FollowInfo,
    updates: mpsc::Receiver<Update>,
    on_stop: OnStop,
    fox: Option<crate::fox_sync::FoxFollow>,
    revision: u64,
) {
    let moves = ctx.game.lock().await.source_len();
    let ctx2 = ctx.clone();
    begin(
        ctx,
        first_state(info, FollowStatus::Live, moves),
        Some(on_stop),
        fox,
        move |id| tokio::spawn(run_stream(ctx2, id, updates, revision)),
    );
}

/// Ends the follow without waiting for its task and without the game lock. A finished or
/// restarted follow leaves its last state for the line to show until `FollowStop` clears it.
pub fn stop(ctx: &AppContext, reason: StopReason) {
    stop_if(ctx, None, reason);
}

/// Ends follow `id` only: a task never ends a newer follow.
fn stop_own(ctx: &AppContext, id: u64, reason: StopReason) {
    stop_if(ctx, Some(id), reason);
}

fn stop_if(ctx: &AppContext, id: Option<u64>, reason: StopReason) {
    let (state, on_stop) = {
        let mut follow = lock(ctx);
        if id.is_some_and(|id| id != follow.task_id) {
            return;
        }
        let running = follow.task.take();
        if let Some(task) = &running {
            task.abort();
        }
        // The stopped task's id is retired, so nothing it still does counts.
        follow.task_id += 1;
        follow.fox = None;
        let on_stop = follow.on_stop.take();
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
                    drop(follow);
                    if let Some(stop) = on_stop {
                        stop();
                    }
                    return;
                }
                None
            }
        };
        follow.state = last.clone();
        (last, on_stop)
    };
    if let Some(stop) = on_stop {
        stop();
    }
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

async fn run(
    ctx: AppContext,
    id: u64,
    source: Arc<dyn LineSource>,
    mut revision: u64,
    live: LiveStatus,
) {
    let mut status = live;
    let mut failures = 0;
    loop {
        let (visible, wake) = {
            let follow = lock(&ctx);
            (follow.visible, Arc::clone(&follow.wake))
        };
        let wait = next_wait(status, visible, failures);
        update(&ctx, id, |s| {
            s.next_fetch_ms = Some(now_ms() + wait.as_millis() as u64)
        });
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = wake.notified() => continue,
        }
        match source.fetch().await {
            Err(error) => {
                failures += 1;
                update(&ctx, id, |s| {
                    s.status = FollowStatus::Failing;
                    s.error = Some(error_code(&error));
                });
            }
            Ok(fetched) => {
                failures = 0;
                status = fetched.status;
                let Some(next) =
                    merge_line(&ctx, id, &fetched.line, fetched.record.as_deref(), revision).await
                else {
                    return;
                };
                revision = next;
                if fetched.status == LiveStatus::Finished {
                    finish(&ctx, id, fetched.result).await;
                    return;
                }
                let moves = ctx.game.lock().await.source_len();
                update(&ctx, id, |s| {
                    s.status = match fetched.status {
                        LiveStatus::Upcoming => FollowStatus::Upcoming,
                        _ => FollowStatus::Live,
                    };
                    s.moves = moves;
                    s.last_fetch_ms = Some(now_ms());
                    s.error = None;
                });
            }
        }
    }
}

async fn run_stream(
    ctx: AppContext,
    id: u64,
    mut updates: mpsc::Receiver<Update>,
    mut revision: u64,
) {
    while let Some(next) = updates.recv().await {
        if let Some(line) = &next.line {
            let Some(merged) = merge_line(&ctx, id, line, None, revision).await else {
                return;
            };
            revision = merged;
        }
        if next.status == FollowStatus::Finished {
            finish(&ctx, id, next.result).await;
            return;
        }
        let moves = match next.number {
            Some(number) => number,
            None => ctx.game.lock().await.source_len(),
        };
        update(&ctx, id, |s| {
            s.status = next.status;
            s.waiting = next.waiting;
            s.title = next.title;
            s.moves = moves;
            s.last_fetch_ms = Some(now_ms());
            s.error = None;
        });
    }
    // The source ended (Fox closed): the game stays as it is.
    let mut session = ctx.game.lock().await;
    if session.game_revision == revision && session.is_following() {
        session.end_source();
        publish(&ctx, &session, false, false).await;
    }
    drop(session);
    stop_own(&ctx, id, StopReason::Stopped);
}

/// Merges one line into the game of `revision`. Returns the game revision to follow next, or
/// `None` once the follow ended.
async fn merge_line(
    ctx: &AppContext,
    id: u64,
    line: &SourceLine,
    record: Option<&str>,
    revision: u64,
) -> Option<u64> {
    let mut session = ctx.game.lock().await;
    if session.game_revision != revision {
        stop_own(ctx, id, StopReason::OtherGame);
        return None;
    }
    let (line_revision, tree, current) = (
        session.line_revision,
        session.tree_revision,
        session.current_node(),
    );
    let merged = session.merge(line);
    if merged.diff == LineDiff::Restart {
        // Only a game the source started, untouched and still without moves, takes its real
        // start (an upcoming room with handicap stones).
        let reopened =
            (session.source_tip().is_some() && session.source_len() == 0 && !session.changed())
                .then_some(record)
                .flatten()
                .and_then(|sgf| reopen(&session, sgf));
        let Some(next) = reopened else {
            session.end_source();
            publish(ctx, &session, false, false).await;
            stop_own(ctx, id, StopReason::Restart);
            return None;
        };
        follow::stop_job(ctx).await;
        session.replace(next);
        publish(ctx, &session, false, true).await;
        ctx.events.emit(AppEvent::GameTree {
            tree: session.tree(),
        });
        push_trend(ctx, &session, TrendChange::Reset).await;
        return Some(session.game_revision);
    }
    if merged.diff != LineDiff::Same {
        let line_changed = session.line_revision != line_revision;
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
    Some(revision)
}

/// The source ended the game: its result goes on the root, and the follow ends.
async fn finish(ctx: &AppContext, id: u64, result: Option<String>) {
    let mut session = ctx.game.lock().await;
    if let Some(result) = &result {
        session.write_result(result);
    }
    session.end_source();
    let moves = session.source_len();
    publish(ctx, &session, false, false).await;
    drop(session);
    update(ctx, id, |s| {
        s.status = FollowStatus::Finished;
        s.moves = moves;
        s.result = result;
        s.last_fetch_ms = Some(now_ms());
        s.error = None;
    });
    stop_own(ctx, id, StopReason::Finished);
}

/// The game of `sgf`, followed from its own start, at its last move, under the old game's name.
fn reopen(old: &GameSession, sgf: &str) -> Option<GameSession> {
    let name = format!("{}.sgf", old.name().unwrap_or("live"));
    let mut next = GameSession::open(&name, sgf.as_bytes(), old.rules()).ok()?;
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
    use std::sync::atomic::{AtomicBool, Ordering};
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
            GameSession::open("yike-1.sgf", sgf.as_bytes(), AnalysisRules::Chinese).unwrap();
        session.open_at_end();
        session.begin_source();
        install_game(&ctx, session, Vec::new(), None, None)
            .await
            .unwrap();
        let revision = ctx.game.lock().await.game_revision;
        start(&ctx, source, info(), status, revision).await;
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

    /// A context whose game is `sgf`, followed from Fox through a channel the test feeds.
    async fn streaming(
        sgf: &str,
    ) -> (
        AppContext,
        Arc<Recorded>,
        mpsc::Sender<Update>,
        Arc<AtomicBool>,
    ) {
        let events = Arc::new(Recorded::default());
        let ctx = ctx_with(events.clone());
        let mut session =
            GameSession::open("fox-1.sgf", sgf.as_bytes(), AnalysisRules::Chinese).unwrap();
        session.open_at_end();
        session.begin_source_with(true);
        install_game(&ctx, session, Vec::new(), None, None)
            .await
            .unwrap();
        let revision = ctx.game.lock().await.game_revision;
        let (sender, updates) = mpsc::channel(8);
        let stopped = Arc::new(AtomicBool::new(false));
        let flag = stopped.clone();
        let info = FollowInfo {
            source: FollowSource::Fox,
            room: "1号".into(),
            link: String::new(),
        };
        let on_stop: OnStop = Box::new(move || flag.store(true, Ordering::SeqCst));
        start_stream(&ctx, info, updates, on_stop, None, revision).await;
        (ctx, events, sender, stopped)
    }

    fn fox(sgf: Option<&str>, status: FollowStatus) -> Update {
        Update {
            line: sgf.map(|sgf| fetched(sgf, LiveStatus::Live).line),
            status,
            waiting: 0,
            result: None,
            title: Some("> [高级房1] > 1号对弈房 观战中[第3手] - 升降级".into()),
            number: None,
            held: false,
        }
    }

    async fn settle() {
        sleep(Duration::from_millis(50)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_stream_merges_each_update() {
        let (ctx, _, sender, _) = streaming(ONE).await;
        sender
            .send(fox(Some(TWO), FollowStatus::Live))
            .await
            .unwrap();
        sender
            .send(fox(Some(THREE), FollowStatus::Live))
            .await
            .unwrap();
        settle().await;
        assert_eq!(ctx.game.lock().await.source_len(), 3);
        let state = state(&ctx).unwrap();
        assert_eq!(
            (state.source, state.status, state.moves),
            (FollowSource::Fox, FollowStatus::Live, 3)
        );
        assert!(state.title.unwrap().contains("1号对弈房"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stream_shows_the_sources_move_number() {
        let (ctx, _, sender, _) = streaming(ONE).await;
        let mut update = fox(Some(TWO), FollowStatus::Live);
        update.number = Some(121);
        sender.send(update).await.unwrap();
        settle().await;
        assert_eq!(state(&ctx).unwrap().moves, 121);
    }

    #[tokio::test(start_paused = true)]
    async fn stopping_retires_the_follows_id() {
        let (ctx, _, _sender, _) = streaming(ONE).await;
        let id = lock(&ctx).task_id;
        stop(&ctx, StopReason::Stopped);
        assert_ne!(lock(&ctx).task_id, id);
    }

    #[tokio::test(start_paused = true)]
    async fn an_unreadable_update_keeps_the_game_and_shows_the_state() {
        let (ctx, _, sender, _) = streaming(TWO).await;
        sender
            .send(fox(Some(TWO), FollowStatus::Unreadable))
            .await
            .unwrap();
        settle().await;
        assert_eq!(state(&ctx).unwrap().status, FollowStatus::Unreadable);
        assert_eq!(ctx.game.lock().await.source_len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn minimised_reports_waiting_moves() {
        let (ctx, _, sender, _) = streaming(TWO).await;
        let mut update = fox(Some(TWO), FollowStatus::Minimised);
        update.waiting = 3;
        sender.send(update).await.unwrap();
        settle().await;
        let state = state(&ctx).unwrap();
        assert_eq!((state.status, state.waiting), (FollowStatus::Minimised, 3));
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_game_pauses_and_keeps_the_game() {
        let (ctx, _, sender, stopped) = streaming(TWO).await;
        sender
            .send(fox(Some(TWO), FollowStatus::NewGame))
            .await
            .unwrap();
        settle().await;
        assert_eq!(state(&ctx).unwrap().status, FollowStatus::NewGame);
        assert!(ctx.game.lock().await.is_following());
        assert!(!stopped.load(Ordering::SeqCst));
    }

    #[tokio::test(start_paused = true)]
    async fn a_fox_move_makes_the_game_unsaved_and_saving_clears_it() {
        let (ctx, _, sender, _) = streaming(ONE).await;
        assert!(!ctx.game.lock().await.changed());
        sender
            .send(fox(Some(TWO), FollowStatus::Live))
            .await
            .unwrap();
        settle().await;
        let mut session = ctx.game.lock().await;
        assert!(session.changed());
        assert!(session.snapshot().changed);
        let kept = session.last_kept();
        session.mark_saved(kept, false);
        assert!(!session.changed());
    }

    #[tokio::test(start_paused = true)]
    async fn stopping_a_stream_calls_on_stop() {
        let (ctx, _, _sender, stopped) = streaming(ONE).await;
        stop(&ctx, StopReason::Stopped);
        assert!(stopped.load(Ordering::SeqCst));
        assert!(state(&ctx).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_closed_source_ends_the_follow_and_keeps_the_game() {
        let (ctx, events, sender, _) = streaming(ONE).await;
        sender
            .send(fox(Some(TWO), FollowStatus::Live))
            .await
            .unwrap();
        drop(sender);
        settle().await;
        assert!(state(&ctx).is_none());
        assert_eq!(states(&events).pop(), Some(None));
        let session = ctx.game.lock().await;
        assert_eq!(session.source_len(), 2);
        assert!(!session.is_following());
    }

    #[tokio::test(start_paused = true)]
    async fn a_stale_task_cannot_stop_a_newer_follow() {
        let (ctx, _, _old, _) = streaming(ONE).await;
        let old = lock(&ctx).task_id;
        let (_, _, _new, _) = {
            let (sender, updates) = mpsc::channel(8);
            let revision = ctx.game.lock().await.game_revision;
            let info = FollowInfo {
                source: FollowSource::Fox,
                room: "2号".into(),
                link: String::new(),
            };
            start_stream(&ctx, info, updates, Box::new(|| {}), None, revision).await;
            ((), (), sender, ())
        };
        stop_own(&ctx, old, StopReason::OtherGame);
        assert_eq!(state(&ctx).unwrap().room, "2号");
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
        assert_eq!(ctx.game.lock().await.name(), Some("yike-1"));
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
        assert!(SourceLine::from_sgf(&tree).unwrap().steps.is_empty());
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
        assert_eq!(session.source_len(), line.steps.len() as u32);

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
