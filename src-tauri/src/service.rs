//! The dispatcher behind every transport. It knows nothing about Tauri, so the WebSocket server of
//! Phase 3 can call the same [`handle`] with the same messages.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aji_core::game::{AnalysisRules, PositionScope, estimate, final_score, suggested_dead};
use aji_core::{Move, ScoringRule};
use aji_engine::{
    ClearScope, ConsoleSendError, Engine, EngineError, EngineEvent, EngineFiles, Row,
};
use aji_manager::Setup;
use aji_manager::install::{
    DownloadSource, ImportError, InstallRequest, InstallRoot, Installed, Installer, ProfileError,
    ProfileSource, RemoveError, StartError, check_own, profile_files, summaries,
};
use base64::Engine as _;
use tokio::sync::{Mutex, mpsc, watch};

use aji_live::yike::YikeSource;
use aji_live::{GameId, LiveError, LiveStatus, PlayerId, RoomId};

use crate::game::{GameSession, OpenError, Refusal};
use crate::protocol::{
    AppEvent, AppInfo, CacheScope, ErrorCode, ExportOptions, FollowSource, FollowStatus, LiveGame,
    LiveHistoryGame, LivePlayer, OsKind, PickPurpose, ProtocolError, Request, Response,
    RunningEngine, ScoreMode, ScoreView, TrendChange,
};
use crate::settings::{
    Settings, UiSettings, load_settings, record_accepted_licences, save_ui_settings,
    update_settings,
};
use crate::source_follow::{self, FollowInfo, StopReason, YikeLine};
use crate::{follow, fox_sync, lizzie};

/// Facts about this installation, and the services, that requests may need.
#[derive(Clone)]
pub struct AppContext {
    pub version: String,
    pub os: OsKind,
    pub arch: String,
    pub engine: Engine,
    pub setup: Arc<Setup>,
    pub installer: Arc<Installer>,
    pub settings_path: PathBuf,
    pub files: Arc<dyn FilePicker>,
    /// The download source the installer reads; `setupSetDownloadSource` changes it.
    pub source: watch::Sender<DownloadSource>,
    /// Where events go, for those a request causes (`settingsChanged`).
    pub events: Arc<dyn EventSink>,
    /// The open game. Held across the engine call that follows a change, so positions reach
    /// the engine in the order the requests came.
    pub game: Arc<Mutex<GameSession>>,
    /// The trend's line and the job's passes, as the engine's events update them.
    pub follow: Arc<std::sync::Mutex<crate::follow::Follow>>,
    /// Yike's live rooms. Reads only; the source reads its own signing key.
    pub live: YikeSource,
    /// The game followed at its source, if any (live-follow design).
    pub source_follow: Arc<std::sync::Mutex<crate::source_follow::SourceFollow>>,
}

/// Asks the user for a file. Blocking: call it through `spawn_blocking`.
pub trait FilePicker: Send + Sync {
    /// A KataGo network file, or `None` when the user cancels.
    fn pick_network(&self) -> Option<PathBuf>;
    /// One of an own-files profile's files, or `None` when the user cancels.
    fn pick_file(&self, purpose: PickPurpose) -> Option<PathBuf>;
}

/// The files the engine starts with: the development engine named in the settings, else the
/// current profile, else none.
pub fn startup_files(
    settings: &Settings,
    installed: &Installed,
    root: &InstallRoot,
) -> Option<EngineFiles> {
    if let Some(dev) = &settings.dev_engine {
        return Some(dev.files());
    }
    profile_files(root, installed, &installed.current_key()?)
}

/// What the engine card names: the development engine named in the settings, else the current
/// profile, as [`startup_files`] chooses.
pub fn running_engine(settings: &Settings, installed: &Installed) -> Option<RunningEngine> {
    if let Some(dev) = &settings.dev_engine {
        let network_name = dev.model.file_name()?.to_string_lossy().into_owned();
        return Some(RunningEngine {
            backend: None,
            network_name,
            profile: None,
        });
    }
    let current = summaries(installed).into_iter().find(|p| p.current)?;
    let (backend, network_name) = match current.source {
        ProfileSource::Managed {
            backend,
            network_name,
            ..
        } => (Some(backend), network_name),
        ProfileSource::Own { model, .. } => (
            None,
            Path::new(&model)
                .file_name()?
                .to_string_lossy()
                .into_owned(),
        ),
    };
    Some(RunningEngine {
        backend,
        network_name,
        profile: Some(current.name),
    })
}

/// Pushes the session's trend to every client. Called with the session locked.
pub(crate) async fn push_trend(ctx: &AppContext, session: &GameSession, reason: TrendChange) {
    follow::trend_of(ctx, session, Some(reason)).await;
}

/// Where pushed events go: the Tauri webview now, a WebSocket in Phase 3.
pub trait EventSink: Send + Sync + 'static {
    fn emit(&self, event: AppEvent);
}

/// The callback to give `Engine::spawn`: it turns engine events into [`AppEvent`]s for `sink`,
/// and hands kept results and job statuses to [`follow::follow_engine`] through `follow`.
pub fn forward_engine_events(
    sink: Arc<dyn EventSink>,
    follow: mpsc::UnboundedSender<EngineEvent>,
) -> impl Fn(EngineEvent) + Send + Sync + 'static {
    move |event| {
        sink.emit(match event {
            EngineEvent::State(engine) => AppEvent::EngineState { engine },
            EngineEvent::Analysis(analysis) => AppEvent::AnalysisUpdate { analysis },
            EngineEvent::Rejected(rejection) => AppEvent::AnalysisRejected { rejection },
            followed @ (EngineEvent::Stored { .. } | EngineEvent::Job(_)) => {
                // A closed follower means the app is shutting down.
                let _ = follow.send(followed);
                return;
            }
        });
    }
}

impl From<EngineError> for ProtocolError {
    fn from(error: EngineError) -> Self {
        let code = match error {
            EngineError::NotConfigured => ErrorCode::EngineNotConfigured,
            EngineError::NotRunning => ErrorCode::EngineNotRunning,
            EngineError::InvalidPosition => ErrorCode::InvalidPosition,
        };
        ProtocolError {
            code,
            message: error.to_string(),
            detail: None,
        }
    }
}

pub async fn handle(ctx: &AppContext, request: Request) -> Result<Response, ProtocolError> {
    match request {
        Request::AppInfo => Ok(Response::AppInfo(AppInfo {
            version: ctx.version.clone(),
            os: ctx.os,
            arch: ctx.arch.clone(),
            board_sync: cfg!(windows) || fox_replay(ctx).is_some(),
        })),
        Request::EngineStatus => {
            let status = ctx.engine.status();
            let running = load_settings(&ctx.settings_path)
                .ok()
                .and_then(|settings| running_engine(&settings, &ctx.installer.installed()));
            Ok(Response::EngineStatus {
                engine: status.state,
                position: status.position,
                analysis: status.analysis,
                rejected: status.rejected,
                running,
            })
        }
        Request::EngineRestart => {
            refuse_while_held(ctx)?;
            ctx.engine.restart().await.map(|()| Response::Ok)
        }
        Request::EngineStop => ctx.engine.stop().await.map(|()| Response::Ok),
        Request::AnalysisPause => ctx.engine.pause().await.map(|()| Response::Ok),
        Request::AnalysisContinue => {
            refuse_while_held(ctx)?;
            ctx.engine.continue_analysis().await.map(|()| Response::Ok)
        }
        Request::AnalysisResume => {
            refuse_while_held(ctx)?;
            ctx.engine.resume().await.map(|()| Response::Ok)
        }
        Request::SetupDetect { refresh } => Ok(Response::SetupDetect {
            hardware: match refresh {
                true => ctx.setup.refresh().await,
                false => ctx.setup.hardware().await,
            },
        }),
        Request::SetupBackends => Ok(Response::SetupBackends {
            recommendation: ctx.setup.backends().await,
        }),
        Request::SetupVersions { backend } => {
            let installed = ctx.installer.installed();
            let mut versions = ctx.setup.versions(backend).await;
            for choice in &mut versions {
                choice.installed = installed.engines.contains_key(&choice.engine);
            }
            Ok(Response::SetupVersions { versions })
        }
        Request::SetupNetworks { engine } => {
            let Some(mut networks) = ctx.setup.networks(&engine).await else {
                return Err(unknown_engine(&engine));
            };
            let installed = ctx.installer.installed();
            for choice in networks.networks.iter_mut().chain(networks.human.as_mut()) {
                choice.installed = installed.networks.contains_key(&choice.network);
            }
            Ok(Response::SetupNetworks { networks })
        }
        Request::SetupLicences { engine } => return setup_licences(ctx, &engine),
        Request::SetupInstall {
            engine,
            network,
            accept_licences,
            benchmark,
        } => return setup_install(ctx, engine, network, accept_licences, benchmark),
        Request::SetupCancel => {
            ctx.installer.cancel();
            Ok(Response::Ok)
        }
        Request::SetupStatus => Ok(Response::SetupStatus {
            job: ctx.installer.status(),
        }),
        Request::SetupSetDownloadSource { source } => return set_download_source(ctx, source),
        Request::SetupImportNetwork => return import_network(ctx).await,
        Request::SetupInstalled => return setup_installed(ctx).await,
        Request::SetupRemoveUnused => return remove_unused(ctx).await,
        Request::SetupPickFile { purpose } => return pick_file(ctx, purpose).await,
        Request::EngineProfiles => return Ok(engine_profiles(ctx)),
        Request::EngineProfileSwitch { id } => return switch_profile(ctx, &id).await,
        Request::EngineProfileRename { id, name } => {
            return ctx
                .installer
                .rename_profile(&id, name)
                .map(|()| Response::Ok)
                .map_err(profile_error);
        }
        Request::EngineProfileRemove { id } => {
            return ctx
                .installer
                .remove_profile(&id)
                .map(|()| Response::Ok)
                .map_err(profile_error);
        }
        Request::EngineProfileAddOwn {
            katago,
            model,
            config,
            name,
        } => return add_own_profile(ctx, [katago, model, config], name).await,
        Request::EngineConsoleOpen { open } => {
            ctx.engine.console().set_open(open);
            return Ok(Response::Ok);
        }
        Request::EngineConsoleLines { after } => {
            return Ok(Response::EngineConsoleLines {
                lines: ctx.engine.console().lines_after(after),
            });
        }
        Request::EngineConsoleSend { query } => {
            return match ctx.engine.console_send(&query).await {
                Ok(id) => Ok(Response::EngineConsoleSent { id }),
                Err(ConsoleSendError::Refused(refusal)) => Err(ProtocolError {
                    detail: Some(camel_case(&refusal)),
                    ..error(
                        ErrorCode::EngineConsoleRefused,
                        "the console refused the query",
                    )
                }),
                Err(ConsoleSendError::NotRunning) => {
                    Err(error(ErrorCode::EngineNotRunning, "KataGo is not running"))
                }
            };
        }
        Request::SettingsGet => Ok(Response::Settings {
            settings: load_settings(&ctx.settings_path)
                .map(|s| s.ui)
                .unwrap_or_default(),
        }),
        Request::SettingsSet { settings } => return set_settings(ctx, settings).await,
        Request::GameNew {
            size,
            expected_revision,
        } => return game_new(ctx, size, expected_revision).await,
        Request::GameOpen {
            expected_revision,
            name,
            bytes,
            at_end,
        } => return game_open(ctx, name, bytes, at_end, expected_revision).await,
        Request::GameNavigate { to } => return update_game(ctx, |s| Ok(s.navigate(to))).await,
        Request::GameEdit { edit } => return update_game(ctx, |s| s.edit(edit)).await,
        Request::GameUndo => return update_game(ctx, |s| Ok(s.undo())).await,
        Request::GameRedo => return update_game(ctx, |s| Ok(s.redo())).await,
        Request::GameSaved {
            game_revision,
            edit_id,
            utf8,
        } => {
            return update_game(ctx, |s| {
                Ok(s.game_revision == game_revision && s.mark_saved(edit_id, utf8))
            })
            .await;
        }
        Request::GameTree => return Ok(Response::GameTree(ctx.game.lock().await.tree())),
        Request::GameTrend => {
            let session = ctx.game.lock().await;
            let (revision, nodes) = follow::trend_of(ctx, &session, None).await;
            return Ok(Response::Trend { revision, nodes });
        }
        Request::GamePreview { moves } => return Ok(game_preview(ctx, &moves).await),
        Request::GameSnapshot => {
            let session = ctx.game.lock().await;
            Ok(Response::Game {
                snapshot: Box::new(session.snapshot()),
                warnings: session.warnings().to_vec(),
            })
        }
        Request::GameExport { options } => return game_export(ctx, options).await,
        Request::JobStart { options } => return follow::job_start(ctx, options).await,
        Request::JobStop => {
            let _session = ctx.game.lock().await;
            follow::stop_job(ctx).await;
            Ok(Response::Ok)
        }
        Request::CacheClear { scope } => return cache_clear(ctx, scope).await,
        Request::CacheStats => Ok(Response::CacheStats(ctx.engine.cache_stats().await)),
        Request::GameScore { mode } => return game_score(ctx, mode).await,
        Request::LiveList { page } => return live_list(ctx, page).await,
        Request::LiveSearchPlayers { name } => return live_search_players(ctx, &name).await,
        Request::LivePlayerGames { pid, start } => {
            return live_player_games(ctx, &pid, start).await;
        }
        Request::LiveOpen {
            id,
            expected_revision,
            note,
        } => return live_open(ctx, &id, expected_revision, note).await,
        Request::FollowStop => {
            let mut session = ctx.game.lock().await;
            if session.is_following() {
                session.end_source();
                publish(ctx, &session, false, false).await;
            }
            source_follow::stop(ctx, StopReason::Stopped);
            Ok(Response::Ok)
        }
        Request::FollowVisible { visible } => {
            source_follow::set_visible(ctx, visible);
            Ok(Response::Ok)
        }
        Request::FollowState => Ok(Response::FollowState {
            state: source_follow::state(ctx),
        }),
        Request::SyncWindows => {
            let replay = fox_replay(ctx).map(|(folder, _)| folder);
            Ok(Response::SyncWindows {
                windows: fox_sync::windows(replay.as_deref()),
            })
        }
        Request::SyncStart {
            expected_revision,
            window,
            note,
        } => return sync_start(ctx, &window, expected_revision, note).await,
        Request::SyncKeepBehind { always } => {
            let fox = source_follow::lock(ctx)
                .fox
                .as_ref()
                .map(|fox| (Arc::clone(&fox.control), Arc::clone(&fox.keep_behind)));
            if let Some((control, keep_behind)) = fox {
                if always {
                    keep_behind.store(true, std::sync::atomic::Ordering::Release);
                }
                control
                    .keep_behind()
                    .map_err(|e| error(ErrorCode::SyncNoWindow, e))?;
            }
            if always {
                let mut ui = ui_settings(ctx);
                ui.fox_keep_behind = true;
                save_ui_settings(&ctx.settings_path, &ui)
                    .map_err(|e| error(ErrorCode::Internal, e.to_string()))?;
                ctx.events.emit(AppEvent::SettingsChanged { settings: ui });
            }
            Ok(Response::Ok)
        }
        Request::SyncReopen { expected_revision } => {
            let fox = source_follow::lock(ctx)
                .fox
                .as_ref()
                .map(|fox| (fox.window.clone(), fox.note.clone()));
            let Some((window, note)) = fox else {
                return Err(error(ErrorCode::SyncNoWindow, "no Fox window is followed"));
            };
            return sync_start(ctx, &window, expected_revision, note).await;
        }
        Request::LiveHistoryOpen {
            gid,
            expected_revision,
        } => return live_history_open(ctx, &gid, expected_revision).await,
    }
    .map_err(Into::into)
}

/// Restart and resume would take the GPU back from a job's benchmark or test query.
fn refuse_while_held(ctx: &AppContext) -> Result<(), ProtocolError> {
    match ctx.installer.holds_engine() {
        true => Err(error(
            ErrorCode::EngineBusy,
            "an install job is measuring the engine",
        )),
        false => Ok(()),
    }
}

/// Saves the preferences, hands the visit limit to the engine, and tells every client.
async fn set_settings(ctx: &AppContext, settings: UiSettings) -> Result<Response, ProtocolError> {
    if !settings.default_rules.is_valid() {
        return Err(error(ErrorCode::Internal, "default komi out of range"));
    }
    save_ui_settings(&ctx.settings_path, &settings)
        .map_err(|e| error(ErrorCode::Internal, e.to_string()))?;
    ctx.engine.set_visit_limit(settings.visit_limit).await?;
    ctx.engine
        .set_cache_cap(u64::from(settings.cache_cap_mb.max(1)) * 1024 * 1024);
    ctx.events.emit(AppEvent::SettingsChanged {
        settings: settings.clone(),
    });
    Ok(Response::Settings { settings })
}

/// Walking the install folders blocks, so it runs on the blocking pool.
async fn setup_installed(ctx: &AppContext) -> Result<Response, ProtocolError> {
    let installer = Arc::clone(&ctx.installer);
    tokio::task::spawn_blocking(move || Response::SetupInstalled {
        active: installer.active_summary(),
        unused_bytes: installer.unused_bytes(),
    })
    .await
    .map_err(|e| error(ErrorCode::Internal, e.to_string()))
}

async fn remove_unused(ctx: &AppContext) -> Result<Response, ProtocolError> {
    let installer = Arc::clone(&ctx.installer);
    match tokio::task::spawn_blocking(move || installer.remove_unused()).await {
        Ok(Ok(freed_bytes)) => Ok(Response::SetupRemoved { freed_bytes }),
        Ok(Err(RemoveError::Busy)) => Err(error(ErrorCode::SetupBusy, "an install job is running")),
        Ok(Err(RemoveError::Io(e))) => Err(error(ErrorCode::Internal, e)),
        Err(e) => Err(error(ErrorCode::Internal, e.to_string())),
    }
}

/// The profile list, and whether `devEngine` overrides it.
fn engine_profiles(ctx: &AppContext) -> Response {
    Response::EngineProfiles {
        profiles: ctx.installer.profiles(),
        dev_override: dev_override(ctx),
    }
}

fn dev_override(ctx: &AppContext) -> bool {
    load_settings(&ctx.settings_path).is_ok_and(|settings| settings.dev_engine.is_some())
}

fn refuse_dev_override(ctx: &AppContext) -> Result<(), ProtocolError> {
    match dev_override(ctx) {
        true => Err(error(
            ErrorCode::EngineDevOverride,
            "devEngine in settings.json decides what runs",
        )),
        false => Ok(()),
    }
}

/// Stops a whole-game job (its results stay), switches, and sends every client the trend read
/// under the new engine (design 6.2). The profile already running is left as it is, and a
/// refusal comes before the job is stopped.
async fn switch_profile(ctx: &AppContext, id: &str) -> Result<Response, ProtocolError> {
    refuse_dev_override(ctx)?;
    let Some(profile) = ctx.installer.profiles().into_iter().find(|p| p.id == id) else {
        return Err(profile_error(ProfileError::NoSuchProfile));
    };
    if profile.current {
        return Ok(Response::Ok);
    }
    if ctx.installer.busy() {
        return Err(profile_error(ProfileError::Busy));
    }
    ctx.engine.stop_job().await;
    ctx.installer
        .switch_profile(id)
        .await
        .map_err(profile_error)?;
    reset_trend(ctx).await;
    Ok(Response::Ok)
}

/// Checks the files and a running install first, so a refused add leaves a running whole-game
/// job alone; then adds and runs
/// them as [`switch_profile`] does.
async fn add_own_profile(
    ctx: &AppContext,
    [katago, model, config]: [String; 3],
    name: Option<String>,
) -> Result<Response, ProtocolError> {
    refuse_dev_override(ctx)?;
    let (katago, model, config) = (
        PathBuf::from(katago),
        PathBuf::from(model),
        PathBuf::from(config),
    );
    check_own(&katago, &model, &config)
        .await
        .map_err(|refusal| profile_error(ProfileError::Own(refusal)))?;
    if ctx.installer.busy() {
        return Err(profile_error(ProfileError::Busy));
    }
    ctx.engine.stop_job().await;
    ctx.installer
        .add_own_profile(katago, model, config, name)
        .await
        .map_err(profile_error)?;
    reset_trend(ctx).await;
    Ok(engine_profiles(ctx))
}

async fn reset_trend(ctx: &AppContext) {
    let session = ctx.game.lock().await;
    push_trend(ctx, &session, TrendChange::Reset).await;
}

fn profile_error(e: ProfileError) -> ProtocolError {
    match e {
        ProfileError::NoSuchProfile => error(ErrorCode::EngineNoSuchProfile, "no such profile"),
        ProfileError::Current => error(
            ErrorCode::EngineProfileCurrent,
            "the current profile cannot be removed",
        ),
        ProfileError::Busy => error(ErrorCode::SetupBusy, "an install job is running"),
        ProfileError::Own(refusal) => ProtocolError {
            detail: Some(format!(
                "{}:{}",
                camel_case(&refusal.file),
                camel_case(&refusal.problem)
            )),
            ..error(ErrorCode::EngineOwnFile, format!("{refusal:?}"))
        },
        ProfileError::Io(e) => error(ErrorCode::Internal, e),
    }
}

/// A unit variant's serialised name, for an error's `detail`.
fn camel_case(value: &impl serde::Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Opens the file dialog on the blocking pool.
async fn pick_file(ctx: &AppContext, purpose: PickPurpose) -> Result<Response, ProtocolError> {
    let files = Arc::clone(&ctx.files);
    let picked = tokio::task::spawn_blocking(move || files.pick_file(purpose))
        .await
        .map_err(|e| error(ErrorCode::Internal, e.to_string()))?;
    Ok(Response::SetupPickFile {
        path: picked.map(|p| p.to_string_lossy().into_owned()),
    })
}

pub(crate) fn error(code: ErrorCode, message: impl Into<String>) -> ProtocolError {
    ProtocolError {
        code,
        message: message.into(),
        detail: None,
    }
}

impl From<Refusal> for ProtocolError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Illegal(reason) => {
                let detail = match reason {
                    aji_core::game::Illegal::Occupied => "occupied",
                    aji_core::game::Illegal::Suicide => "suicide",
                    aji_core::game::Illegal::Ko => "ko",
                    aji_core::game::Illegal::OffBoard => "offBoard",
                };
                ProtocolError {
                    code: ErrorCode::GameIllegalMove,
                    message: format!("illegal move: {detail}"),
                    detail: Some(detail.into()),
                }
            }
            Refusal::EndTryoutFirst => error(ErrorCode::GameEndTryoutFirst, "end try-out first"),
            Refusal::SourceMove => error(
                ErrorCode::GameSourceMove,
                "moves from the followed source cannot be changed",
            ),
            Refusal::NoSuchNode => error(ErrorCode::GameNoSuchNode, "no such node"),
            Refusal::InvalidRules => error(ErrorCode::Internal, "komi out of range"),
            Refusal::LaterMovesIllegal(count) => ProtocolError {
                code: ErrorCode::GameLaterMovesIllegal,
                message: format!("{count} later moves would become illegal"),
                detail: Some(count.to_string()),
            },
        }
    }
}

impl From<OpenError> for ProtocolError {
    fn from(e: OpenError) -> Self {
        match e {
            OpenError::TooLarge => error(ErrorCode::SgfTooLarge, "the file is over 20 MB"),
            OpenError::NotAGame => error(ErrorCode::SgfNotAGame, "no game in the file"),
            OpenError::NotGo => error(ErrorCode::SgfNotGo, "the file records another game"),
            OpenError::UnsupportedSize { width, height } => {
                let size = format!("{width}x{height}");
                ProtocolError {
                    detail: Some(size.clone()),
                    ..error(ErrorCode::SgfUnsupportedSize, size)
                }
            }
        }
    }
}

/// The interface preferences; the defaults when the settings cannot be read.
fn ui_settings(ctx: &AppContext) -> UiSettings {
    load_settings(&ctx.settings_path)
        .map(|s| s.ui)
        .unwrap_or_default()
}

/// The rules new games and rule-less files start with; Chinese when the settings cannot be read.
fn default_rules(ctx: &AppContext) -> AnalysisRules {
    ui_settings(ctx).default_rules
}

/// Tells every client of the current node, then hands its position to the engine (or idles it
/// on an illegal node). Called with the session locked, so engines and clients see nodes in the
/// same order. The snapshot goes first: an engine that has analysed the position answers at once
/// from its cache, and a client drops analysis for a position it has not been told of. An engine
/// that cannot take the position (shut down) is logged: the board still moves.
pub(crate) async fn publish(
    ctx: &AppContext,
    session: &GameSession,
    warnings: bool,
    send_position: bool,
) -> Response {
    let snapshot = session.snapshot();
    ctx.events.emit(AppEvent::GameSnapshot {
        snapshot: Box::new(snapshot.clone()),
    });
    if send_position {
        let sent = match session.position() {
            Some(position) => ctx.engine.set_position_next(position, session.next()).await,
            None => ctx.engine.clear_position().await,
        };
        if let Err(e) = sent {
            eprintln!("aji: the engine did not take the position: {e}");
        }
    }
    Response::Game {
        snapshot: Box::new(snapshot),
        warnings: match warnings {
            true => session.warnings().to_vec(),
            false => Vec::new(),
        },
    }
}

fn unchanged(session: &GameSession) -> Response {
    Response::Game {
        snapshot: Box::new(session.snapshot()),
        warnings: Vec::new(),
    }
}

pub(crate) fn check_revision(
    session: &GameSession,
    expected: Option<u64>,
) -> Result<(), ProtocolError> {
    if expected.is_some_and(|revision| revision != session.revision()) {
        return Err(error(
            ErrorCode::GameChanged,
            "the game changed after confirmation",
        ));
    }
    Ok(())
}

async fn game_new(
    ctx: &AppContext,
    size: u8,
    expected_revision: Option<u64>,
) -> Result<Response, ProtocolError> {
    let next = GameSession::new(size, default_rules(ctx))?;
    let mut session = ctx.game.lock().await;
    check_revision(&session, expected_revision)?;
    source_follow::stop(ctx, StopReason::OtherGame);
    follow::stop_job(ctx).await;
    session.replace(next);
    let reply = publish(ctx, &session, false, true).await;
    ctx.events.emit(AppEvent::GameTree {
        tree: session.tree(),
    });
    push_trend(ctx, &session, TrendChange::Reset).await;
    Ok(reply)
}

/// Decoding and parsing a large file takes a while, so they run on the blocking pool, before
/// the session is locked.
async fn game_open(
    ctx: &AppContext,
    name: String,
    bytes: String,
    at_end: bool,
    expected_revision: Option<u64>,
) -> Result<Response, ProtocolError> {
    // Base64 is 4 bytes per 3; anything longer than this decodes to more than the limit.
    if bytes.len() > (crate::game::MAX_SGF_BYTES / 3 + 1) * 4 {
        return Err(OpenError::TooLarge.into());
    }
    // Older clients can omit an approval revision. Their parse must still lose
    // to an edit committed while the blocking task is running.
    let expected_revision = match expected_revision {
        Some(revision) => revision,
        None => ctx.game.lock().await.revision(),
    };
    let ui = ui_settings(ctx);
    let defaults = ui.default_rules;
    let (next, rows) = tokio::task::spawn_blocking(move || {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(bytes.as_bytes())
            .map_err(|e| error(ErrorCode::Internal, format!("bytes are not base64: {e}")))?;
        let mut rows = Vec::new();
        let mut session =
            GameSession::open_with_analysis(&name, &bytes, defaults, |data, key, size, player| {
                rows.push(Row {
                    update: lizzie::update_from_lz(data, key, size, player),
                    imported: true,
                    katago_version: String::new(),
                });
            })
            .map_err(ProtocolError::from)?;
        if at_end {
            session.open_at_end();
        }
        Ok::<_, ProtocolError>((session, rows))
    })
    .await
    .map_err(|e| error(ErrorCode::Internal, e.to_string()))??;
    install_game(
        ctx,
        next,
        rows,
        Some(expected_revision),
        ui.analyse_on_open.then_some(ui.job_options),
    )
    .await
}

/// Takes a parsed game as the session's, and tells every client: the snapshot, the tree, the
/// trend, and the engine's position. `analyse` starts a whole-game job once all of that is out.
pub(crate) async fn install_game(
    ctx: &AppContext,
    next: GameSession,
    rows: Vec<Row>,
    expected_revision: Option<u64>,
    analyse: Option<crate::job::JobOptions>,
) -> Result<Response, ProtocolError> {
    let mut session = ctx.game.lock().await;
    check_revision(&session, expected_revision)?;
    source_follow::stop(ctx, StopReason::OtherGame);
    follow::stop_job(ctx).await;
    session.replace(next);
    // Before the position goes out, so a stored row shows at once.
    if !rows.is_empty() {
        ctx.engine.import(rows).await;
    }
    let reply = publish(ctx, &session, true, true).await;
    ctx.events.emit(AppEvent::GameTree {
        tree: session.tree(),
    });
    push_trend(ctx, &session, TrendChange::Reset).await;
    if let Some(options) = analyse
        && let Err(e) = follow::start_on(ctx, &session, options).await
    {
        eprintln!("aji: cannot analyse the opened game: {}", e.message);
    }
    Ok(reply)
}

async fn live_list(ctx: &AppContext, page: Option<u32>) -> Result<Response, ProtocolError> {
    let listed = ctx
        .live
        .list(page.unwrap_or(1).max(1))
        .await
        .map_err(ProtocolError::from)?;
    Ok(Response::LiveList {
        games: listed.rooms.into_iter().map(live_game).collect(),
        more: listed.more,
    })
}

/// The players whose name starts with `name`, from Yike's public player database.
async fn live_search_players(ctx: &AppContext, name: &str) -> Result<Response, ProtocolError> {
    let players = ctx
        .live
        .search_players(name)
        .await
        .map_err(ProtocolError::from)?;
    Ok(Response::LivePlayers {
        players: players
            .into_iter()
            .map(|player| LivePlayer {
                name: player.name,
                pid: player.pid.as_str().to_owned(),
            })
            .collect(),
    })
}

/// One offset-addressed page of a player's archived games.
async fn live_player_games(
    ctx: &AppContext,
    pid: &str,
    start: u32,
) -> Result<Response, ProtocolError> {
    let pid = PlayerId::new(pid)
        .ok_or_else(|| error(ErrorCode::LiveNoPlayer, "the id is not a player id"))?;
    let page = ctx
        .live
        .history(&pid, start)
        .await
        .map_err(ProtocolError::from)?;
    let count = page.games.len() as u32;
    Ok(Response::LiveHistory {
        total: page.total,
        more: start.saturating_add(count) < page.total,
        games: page.games.into_iter().map(live_history_game).collect(),
    })
}

fn live_history_game(game: aji_live::HistorySummary) -> LiveHistoryGame {
    LiveHistoryGame {
        id: game.game.as_str().to_owned(),
        event: game.event,
        date: game.date,
        black: game.black,
        white: game.white,
        black_rank: game.black_rank,
        white_rank: game.white_rank,
        komi: game.komi,
        result: game.result,
    }
}

fn live_game(room: aji_live::LiveSummary) -> LiveGame {
    LiveGame {
        id: room.room.as_str().to_owned(),
        link: aji_live::yike::room_link(&room.room),
        event: room.event,
        black: room.black,
        white: room.white,
        date: room.date,
        start_time: room.start_time,
        moves: room.moves,
        status: room.status,
        result: room.result,
        relayed_by: room.relayed_by,
    }
}

/// Opens a live room's record as the game. A room id and a link from the source's web client are
/// both accepted, since that is what a user has at hand.
async fn live_open(
    ctx: &AppContext,
    id: &str,
    expected_revision: Option<u64>,
    note: Option<String>,
) -> Result<Response, ProtocolError> {
    let room = RoomId::new(id)
        .or_else(|| aji_live::yike::parse_link(id))
        .ok_or_else(|| {
            error(
                ErrorCode::LiveNoGame,
                "the id is not a room id or a room link",
            )
        })?;
    let record = ctx.live.fetch(&room).await.map_err(ProtocolError::from)?;
    let sgf = source_follow::live_record_sgf(&record, note.as_deref());
    let status = match record.status {
        LiveStatus::Finished => None,
        LiveStatus::Upcoming => Some(FollowStatus::Upcoming),
        LiveStatus::Live => Some(FollowStatus::Live),
    };
    let reply = open_sgf(
        ctx,
        format!("yike-{room}.sgf"),
        sgf,
        expected_revision,
        status.is_some(),
    )
    .await?;
    if let Some(status) = status {
        let source = YikeLine {
            source: ctx.live.clone(),
            room: room.clone(),
            note,
        };
        let info = FollowInfo {
            source: FollowSource::Yike,
            room: room.to_string(),
            link: aji_live::yike::room_link(&room),
        };
        let revision = match &reply {
            Response::Game { snapshot, .. } => snapshot.game_revision,
            _ => ctx.game.lock().await.game_revision,
        };
        source_follow::start(ctx, Arc::new(source), info, status, revision).await;
    }
    Ok(reply)
}

/// The recording the settings replay as a Fox window, with its speed.
fn fox_replay(ctx: &AppContext) -> Option<(PathBuf, f64)> {
    load_settings(&ctx.settings_path)
        .ok()?
        .dev_fox_replay
        .map(|replay| (replay.folder, replay.speed))
}

/// Opens the game a Fox window shows and follows it (board sync design, section 5): the first
/// position the tracker accepts becomes the root, and the window's moves follow.
async fn sync_start(
    ctx: &AppContext,
    window: &str,
    expected_revision: Option<u64>,
    note: Option<String>,
) -> Result<Response, ProtocolError> {
    let ui = ui_settings(ctx);
    if !ui.board_sync {
        return Err(error(ErrorCode::SyncOff, "board sync is off"));
    }
    let (sender, mut updates) = mpsc::channel(64);
    let keep_behind = Arc::new(std::sync::atomic::AtomicBool::new(ui.fox_keep_behind));
    let spawned = fox_sync::spawn(window, fox_replay(ctx), Arc::clone(&keep_behind), sender);
    let (on_stop, control) =
        spawned.ok_or_else(|| error(ErrorCode::SyncNoWindow, "no such Fox window"))?;
    // The first line, or the last thing the window said while there was none.
    let mut last = None;
    let first = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while let Some(update) = updates.recv().await {
            if update.line.is_some() {
                return Some(update);
            }
            last = Some(update);
        }
        None
    })
    .await
    .ok()
    .flatten();
    let Some(first) = first else {
        on_stop();
        return Err(match last {
            Some(u) if u.status == FollowStatus::Minimised => {
                error(ErrorCode::SyncMinimised, "the Fox window is minimised")
            }
            Some(u) if u.held => error(
                ErrorCode::SyncWaiting,
                "whose turn it is shows with the next move",
            ),
            _ => error(
                ErrorCode::SyncUnreadable,
                "the Fox window's board could not be read",
            ),
        });
    };
    let line = first.line.expect("a line");
    let room = first
        .title
        .as_deref()
        .and_then(aji_sync::title::parse)
        .and_then(|title| match title {
            aji_sync::FoxTitle::Room { room, .. } => Some(room),
            aji_sync::FoxTitle::Record { .. } => None,
        })
        .unwrap_or_default();
    let sgf = fox_sync::start_sgf(&line.start, note.as_deref());
    let mut session = match GameSession::open(
        &format!("fox-{}.sgf", room.trim_end_matches('号')),
        sgf.as_bytes(),
        ui.default_rules,
    ) {
        Ok(session) => session,
        Err(e) => {
            on_stop();
            return Err(e.into());
        }
    };
    session.begin_source_with(true);
    session.merge(&line);
    let reply = match install_game(
        ctx,
        session,
        Vec::new(),
        expected_revision,
        ui.analyse_on_open.then_some(ui.job_options),
    )
    .await
    {
        Ok(reply) => reply,
        Err(e) => {
            on_stop();
            return Err(e);
        }
    };
    let revision = match &reply {
        Response::Game { snapshot, .. } => snapshot.game_revision,
        _ => ctx.game.lock().await.game_revision,
    };
    let info = FollowInfo {
        source: FollowSource::Fox,
        room,
        link: String::new(),
    };
    let fox = fox_sync::FoxFollow {
        window: window.to_owned(),
        note,
        control,
        keep_behind,
    };
    source_follow::start_stream(ctx, info, updates, on_stop, Some(fox), revision).await;
    Ok(reply)
}

/// Opens one archived game from a player's history. The archive's SGF leaves the players, komi,
/// result and date to its JSON, so they go into the root first.
async fn live_history_open(
    ctx: &AppContext,
    gid: &str,
    expected_revision: Option<u64>,
) -> Result<Response, ProtocolError> {
    let game =
        GameId::new(gid).ok_or_else(|| error(ErrorCode::LiveNoGame, "the id is not a game id"))?;
    let record = ctx
        .live
        .history_record(&game)
        .await
        .map_err(ProtocolError::from)?;
    let sgf = record.sgf_with_metadata();
    open_sgf(
        ctx,
        format!("yike-history-{game}.sgf"),
        sgf,
        expected_revision,
        false,
    )
    .await
}

/// Installs an SGF as the game, with the same guard, analysis and warnings as opening a file.
async fn open_sgf(
    ctx: &AppContext,
    name: String,
    sgf: String,
    expected_revision: Option<u64>,
    follow: bool,
) -> Result<Response, ProtocolError> {
    let ui = ui_settings(ctx);
    let bytes = sgf.into_bytes();
    let defaults = ui.default_rules;
    let next = tokio::task::spawn_blocking(move || {
        let mut session =
            GameSession::open(&name, &bytes, defaults).map_err(ProtocolError::from)?;
        session.open_at_end();
        if follow {
            session.begin_source();
        }
        Ok::<_, ProtocolError>(session)
    })
    .await
    .map_err(|e| error(ErrorCode::Internal, e.to_string()))??;
    install_game(
        ctx,
        next,
        Vec::new(),
        expected_revision,
        ui.analyse_on_open.then_some(ui.job_options),
    )
    .await
}

impl From<LiveError> for ProtocolError {
    fn from(error: LiveError) -> Self {
        let code = match &error {
            LiveError::KeyRejected => ErrorCode::LiveKeyRejected,
            LiveError::Empty => ErrorCode::LiveNoGame,
            LiveError::ClientTooOld
            | LiveError::Refused { .. }
            | LiveError::Http(_)
            | LiveError::Network(_)
            | LiveError::NotJson(_) => ErrorCode::LiveUnavailable,
        };
        ProtocolError {
            code,
            message: error.to_string(),
            detail: None,
        }
    }
}

async fn update_game(
    ctx: &AppContext,
    update: impl FnOnce(&mut GameSession) -> Result<bool, Refusal>,
) -> Result<Response, ProtocolError> {
    let mut session = ctx.game.lock().await;
    let (line, tree) = (session.line_revision, session.tree_revision);
    let current = session.current_node();
    let rules = session.rules();
    if !update(&mut session)? {
        return Ok(unchanged(&session));
    }
    let rules_changed = !rules.same_effect(&session.rules());
    if rules_changed {
        follow::stop_job(ctx).await;
    }
    let line_changed = session.line_revision != line;
    let reply = publish(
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
        let reason = if rules_changed {
            TrendChange::Reset
        } else {
            TrendChange::LineChanged
        };
        push_trend(ctx, &session, reason).await;
    }
    Ok(reply)
}

/// Forgets results. `game` and `all` stop the job: its passes would only search them again.
async fn cache_clear(ctx: &AppContext, scope: CacheScope) -> Result<Response, ProtocolError> {
    let session = ctx.game.lock().await;
    let cleared = match scope {
        CacheScope::Position => match session.position() {
            Some(position) => ClearScope::Keys(vec![position.key()]),
            None => return Ok(Response::Ok),
        },
        CacheScope::Game => {
            follow::stop_job(ctx).await;
            ClearScope::Keys(
                session
                    .analysis_keys(PositionScope::All)
                    .into_iter()
                    .map(|(_, key, _)| key)
                    .collect(),
            )
        }
        CacheScope::All => {
            follow::stop_job(ctx).await;
            ClearScope::All
        }
    };
    ctx.engine.clear(cleared).await;
    push_trend(ctx, &session, TrendChange::Reset).await;
    ctx.events.emit(AppEvent::CacheStatus {
        status: ctx.engine.cache_stats().await,
    });
    Ok(Response::Ok)
}

/// The current position's ownership: the board's latest analysis, else its kept result.
async fn ownership_of(ctx: &AppContext, key: aji_core::PositionKey) -> Option<Vec<i8>> {
    let status = ctx.engine.status();
    if status.position == Some(key)
        && let Some(ownership) = status.analysis.and_then(|a| a.ownership)
    {
        return Some(ownership);
    }
    ctx.engine
        .updates(vec![key])
        .await
        .pop()
        .flatten()
        .and_then(|u| u.ownership)
}

async fn game_score(ctx: &AppContext, mode: ScoreMode) -> Result<Response, ProtocolError> {
    let session = ctx.game.lock().await;
    let rules = session.rules();
    let (scoring, komi) = (ScoringRule::from(rules.scoring()), rules.komi());
    let board = session.board();
    let ownership = match session.position() {
        Some(position) => ownership_of(ctx, position.key()).await,
        None => None,
    };
    let suggested_dead = ownership
        .as_deref()
        .map(|o| suggested_dead(board, o))
        .unwrap_or_default();
    let score = match mode {
        ScoreMode::Estimate => {
            let ownership = ownership.ok_or_else(|| {
                error(
                    ErrorCode::ScoreUnavailable,
                    "no ownership for this position yet",
                )
            })?;
            estimate(board, &ownership, scoring, komi, board.captures())
        }
        ScoreMode::Final { dead } => final_score(
            board,
            &dead,
            ownership.as_deref(),
            scoring,
            komi,
            board.captures(),
        ),
    };
    Ok(Response::Score(ScoreView {
        score,
        suggested_dead,
    }))
}

async fn game_preview(ctx: &AppContext, moves: &[Move]) -> Response {
    Response::GamePreview {
        preview: ctx.game.lock().await.preview(moves),
    }
}

/// A save acknowledgement refers to exactly the edits in this export.
async fn game_export(ctx: &AppContext, options: ExportOptions) -> Result<Response, ProtocolError> {
    let session = ctx.game.lock().await;
    let mut lz = HashMap::new();
    if !options.clean && ui_settings(ctx).save_analysis {
        let nodes = session.analysis_keys(session.export_scope(options.scope));
        let keys = nodes.iter().map(|(_, key, _)| *key).collect();
        let updates = ctx.engine.updates(keys).await;
        for ((id, _, player), update) in nodes.into_iter().zip(updates) {
            if let Some(update) = update {
                let data = lizzie::lz_from_update(&update, session.size(), player);
                lz.insert(id, aji_core::sgf::write_lz(&data));
            }
        }
    }
    let (name, encoded) = session
        .export_with(options, &lz)
        .ok_or_else(|| error(ErrorCode::GameEmpty, "the record is empty"))?;
    let (text, bytes) = if options.in_place {
        if encoded.bytes.len() > crate::game::MAX_SGF_BYTES {
            return Err(OpenError::TooLarge.into());
        }
        (
            None,
            Some(base64::engine::general_purpose::STANDARD.encode(encoded.bytes)),
        )
    } else {
        (
            Some(String::from_utf8(encoded.bytes).expect("Save As always encodes UTF-8")),
            None,
        )
    };
    Ok(Response::GameExport {
        name,
        text,
        bytes,
        fell_back: encoded.fell_back,
        edit_id: session.last_kept(),
        game_revision: session.game_revision,
    })
}

fn unknown_engine(engine: &str) -> ProtocolError {
    error(
        ErrorCode::SetupUnknownEngine,
        format!("no engine {engine} in the manifest"),
    )
}

/// The licence hashes the settings record as accepted. Unreadable settings accept nothing, so
/// the user is asked again.
fn accepted_licences(path: &Path) -> BTreeSet<String> {
    match load_settings(path) {
        Ok(settings) => settings.accepted_licences.into_keys().collect(),
        Err(e) => {
            eprintln!("aji: reading the accepted licences: {e}");
            BTreeSet::new()
        }
    }
}

fn setup_licences(ctx: &AppContext, engine: &str) -> Result<Response, ProtocolError> {
    let licences = ctx
        .installer
        .licences(engine)
        .ok_or_else(|| unknown_engine(engine))?;
    let accepted = accepted_licences(&ctx.settings_path);
    let accepted = licences
        .iter()
        .filter(|l| accepted.contains(&l.text_sha256))
        .map(|l| l.text_sha256.clone())
        .collect();
    Ok(Response::SetupLicences { licences, accepted })
}

/// Records the newly accepted licences of `engine`, then starts the job with every licence
/// accepted so far. Hashes that are not `engine`'s licences are ignored. The acceptance stays
/// recorded when the job then cannot start.
fn setup_install(
    ctx: &AppContext,
    engine: String,
    network: String,
    accept_licences: Vec<String>,
    benchmark: bool,
) -> Result<Response, ProtocolError> {
    let licences = ctx
        .installer
        .licences(&engine)
        .ok_or_else(|| unknown_engine(&engine))?;
    let fresh: Vec<String> = accept_licences
        .into_iter()
        .filter(|hash| licences.iter().any(|l| &l.text_sha256 == hash))
        .collect();
    if !fresh.is_empty() {
        record_accepted_licences(&ctx.settings_path, &fresh)
            .map_err(|e| error(ErrorCode::Internal, e.to_string()))?;
    }
    let mut accepted = accepted_licences(&ctx.settings_path);
    accepted.extend(fresh);
    let request = InstallRequest {
        engine,
        network,
        accepted_licences: accepted,
        benchmark,
    };
    match ctx.installer.start(request.clone()) {
        Ok(()) => Ok(Response::Ok),
        Err(StartError::Busy) => Err(error(
            ErrorCode::SetupBusy,
            "an install job is already running",
        )),
        Err(StartError::UnknownEngine) => Err(unknown_engine(&request.engine)),
        Err(StartError::UnknownNetwork) => Err(error(
            ErrorCode::SetupUnknownNetwork,
            format!(
                "no network {} in the manifest or the record",
                request.network
            ),
        )),
    }
}

/// Writes the source to the settings, then hands it to the installer, which applies it from
/// the next download attempt on.
fn set_download_source(
    ctx: &AppContext,
    source: DownloadSource,
) -> Result<Response, ProtocolError> {
    source
        .validate()
        .map_err(|e| error(ErrorCode::SetupInvalidSource, e))?;
    let value =
        serde_json::to_value(&source).map_err(|e| error(ErrorCode::Internal, e.to_string()))?;
    update_settings(&ctx.settings_path, |map| {
        map.insert("downloadSource".into(), value);
    })
    .map_err(|e| error(ErrorCode::Internal, e.to_string()))?;
    ctx.source.send_replace(source);
    Ok(Response::Ok)
}

/// Opens the file dialog, then copies the chosen file into the install root. Both block, so
/// both run on the blocking pool.
async fn import_network(ctx: &AppContext) -> Result<Response, ProtocolError> {
    let internal = |e: tokio::task::JoinError| error(ErrorCode::Internal, e.to_string());
    let files = Arc::clone(&ctx.files);
    let picked = tokio::task::spawn_blocking(move || files.pick_network())
        .await
        .map_err(internal)?;
    let Some(file) = picked else {
        return Ok(Response::SetupImportNetwork { network: None });
    };
    let installer = Arc::clone(&ctx.installer);
    let imported = tokio::task::spawn_blocking(move || installer.import_network(&file))
        .await
        .map_err(internal)?;
    match imported {
        Ok(network) => Ok(Response::SetupImportNetwork {
            network: Some(network),
        }),
        Err(ImportError::NotGzip) => Err(error(
            ErrorCode::SetupImportFailed,
            "the file is not gzip-compressed",
        )),
        // Reading or copying failed: not the file's fault, so not `setupImportFailed`'s text.
        Err(ImportError::Io(e)) => Err(error(ErrorCode::Internal, e)),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    use aji_engine::EngineState;
    use aji_manager::install::{
        EngineSet, FailureCode, InstalledEngine, InstalledNetwork, JobOutcome, engine_files,
        save_installed,
    };
    use aji_manager::manifest::Backend;

    use crate::settings::{DevEngine, Settings, load_settings};
    use crate::test_support::{apple_m5, installer, setup, unconfigured};
    use aji_manager::install::{OwnProfile, ProfileKey, load_installed, own_files};

    /// The dialog's answer: a file, or `None` for a cancelled dialog.
    struct Picks(Option<PathBuf>);

    impl FilePicker for Picks {
        fn pick_network(&self) -> Option<PathBuf> {
            self.0.clone()
        }

        fn pick_file(&self, _: PickPurpose) -> Option<PathBuf> {
            self.0.clone()
        }
    }

    /// A context whose install root and `settings.json` live in `dir`. Must run on a Tokio
    /// runtime: the installer runs its jobs there.
    fn ctx_in(dir: &Path, picks: Option<PathBuf>) -> AppContext {
        ctx_events(dir, picks, Arc::new(Recorded::default()))
    }

    /// A context whose events go to `events`, for tests elsewhere in the crate.
    pub(crate) fn ctx_with(events: Arc<Recorded>) -> AppContext {
        ctx_events(Path::new("no-such-aji-folder"), None, events)
    }

    fn ctx_events(dir: &Path, picks: Option<PathBuf>, events: Arc<Recorded>) -> AppContext {
        let setup = setup(apple_m5());
        let engine = unconfigured();
        let source = watch::Sender::new(DownloadSource::Direct);
        let installer = installer(
            &dir.join("data"),
            Arc::clone(&setup),
            engine.clone(),
            source.subscribe(),
        );
        AppContext {
            version: "0.1.0".into(),
            os: OsKind::Macos,
            arch: "aarch64".into(),
            engine,
            setup,
            installer,
            settings_path: dir.join("config").join("settings.json"),
            files: Arc::new(Picks(picks)),
            source,
            events,
            game: Arc::new(Mutex::new(
                GameSession::new(19, AnalysisRules::Chinese).unwrap(),
            )),
            follow: Arc::default(),
            live: aji_live::yike::YikeSource::new(
                aji_manager::manifest::http_client(
                    "Aji/test",
                    aji_manager::manifest::ClientOptions::default(),
                )
                .unwrap(),
            ),
            source_follow: Arc::default(),
        }
    }

    /// Keeps every event, for tests that check what a request emits.
    #[derive(Default)]
    pub(crate) struct Recorded(std::sync::Mutex<Vec<AppEvent>>);

    impl Recorded {
        /// The events so far, which are then forgotten.
        pub(crate) fn take(&self) -> Vec<AppEvent> {
            std::mem::take(&mut *self.0.lock().unwrap())
        }

        pub(crate) fn count(&self, matches: impl Fn(&AppEvent) -> bool) -> usize {
            self.0.lock().unwrap().iter().filter(|e| matches(e)).count()
        }
    }

    impl EventSink for Recorded {
        fn emit(&self, event: AppEvent) {
            self.0.lock().unwrap().push(event);
        }
    }

    /// A context whose folders are never written.
    fn ctx() -> AppContext {
        ctx_in(Path::new("no-such-aji-folder"), None)
    }

    fn settings_json(ctx: &AppContext) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(&ctx.settings_path).unwrap()).unwrap()
    }

    const CUDA_ENGINE: &str = "katago-v1.18.2-cuda12.8-cudnn9.8.0-windows-x64";
    const NETWORK: &str = "kata1-tf3-b11c768-s12382M-d6533M";
    const CUDA_EULA: &str = "e2c71babfd18a8e69542dd7e9ca018f9caa438094001a58e6bc4d8c999bf0d07";

    /// A context following a fake source that always answers `sgf`.
    async fn following_fake(sgf: &'static str) -> (AppContext, Arc<Recorded>) {
        struct Fixed(&'static str);
        impl source_follow::LineSource for Fixed {
            fn fetch(&self) -> source_follow::FetchFuture<'_> {
                Box::pin(async move {
                    let tree = aji_core::sgf::parse_sgf(self.0)
                        .unwrap()
                        .games
                        .into_iter()
                        .next()
                        .unwrap();
                    Ok(source_follow::Fetched {
                        line: aji_core::game::SourceLine::from_sgf(&tree).unwrap(),
                        status: LiveStatus::Live,
                        result: None,
                        record: None,
                    })
                })
            }
        }
        let events = Arc::new(Recorded::default());
        let ctx = ctx_with(events.clone());
        let mut session =
            GameSession::open("live.sgf", sgf.as_bytes(), AnalysisRules::Chinese).unwrap();
        session.open_at_end();
        session.begin_source();
        install_game(&ctx, session, Vec::new(), None, None)
            .await
            .unwrap();
        let info = FollowInfo {
            source: FollowSource::Yike,
            room: "1".into(),
            link: "https://home.yikeweiqi.com/#/live/room/1".into(),
        };
        let revision = ctx.game.lock().await.game_revision;
        source_follow::start(
            &ctx,
            Arc::new(Fixed(sgf)),
            info,
            FollowStatus::Live,
            revision,
        )
        .await;
        (ctx, events)
    }

    #[tokio::test(start_paused = true)]
    async fn follow_stop_keeps_the_game_and_clears_the_state() {
        let (ctx, _) = following_fake("(;SZ[19];B[pd];W[dp];B[pp])").await;
        let third = ctx.game.lock().await.source_tip().unwrap() as u32;
        let delete = || Request::GameEdit {
            edit: crate::game::SessionEdit::DeleteFrom { node: third },
        };
        let refused = handle(&ctx, delete()).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::GameSourceMove);
        handle(&ctx, Request::FollowStop).await.unwrap();
        let state = handle(&ctx, Request::FollowState).await.unwrap();
        assert_eq!(state, Response::FollowState { state: None });
        assert_eq!(ctx.game.lock().await.source_len(), 3);
        handle(&ctx, delete()).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn follow_visible_changes_the_wait() {
        let (ctx, _) = following_fake("(;SZ[19];B[pd])").await;
        handle(&ctx, Request::FollowVisible { visible: false })
            .await
            .unwrap();
        tokio::task::yield_now().await;
        let Response::FollowState { state: Some(state) } =
            handle(&ctx, Request::FollowState).await.unwrap()
        else {
            panic!("a follow runs");
        };
        let wait = state.next_fetch_ms.unwrap() as i64 - source_follow_now() as i64;
        assert!((29_000..=30_500).contains(&wait), "{wait}");
    }

    fn source_follow_now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_game_ends_the_follow() {
        let (ctx, events) = following_fake("(;SZ[19];B[pd])").await;
        events.take();
        handle(
            &ctx,
            Request::GameNew {
                expected_revision: None,
                size: 19,
            },
        )
        .await
        .unwrap();
        let states: Vec<_> = events
            .take()
            .into_iter()
            .filter_map(|e| match e {
                AppEvent::FollowState { state } => Some(state),
                _ => None,
            })
            .collect();
        assert_eq!(states, [None]);
        assert!(source_follow::state(&ctx).is_none());
    }

    /// A context in `dir` whose settings turn sync on and replay `recording`.
    fn sync_ctx(dir: &Path, recording: &Path, on: bool) -> AppContext {
        let ctx = ctx_in(dir, None);
        std::fs::create_dir_all(ctx.settings_path.parent().unwrap()).unwrap();
        let settings = serde_json::json!({
            "boardSync": on,
            "devFoxReplay": { "folder": recording, "speed": 50.0 },
        });
        std::fs::write(&ctx.settings_path, settings.to_string()).unwrap();
        ctx
    }

    /// A recording whose title is Fox's and whose pictures could not be taken.
    fn unreadable_recording(folder: &Path) {
        let mut recorder = aji_sync::recording::Recorder::create(folder).unwrap();
        for at_ms in [0, 1000] {
            recorder
                .add(aji_sync::recording::Sample {
                    at_ms,
                    step: "watch",
                    method: aji_sync::recording::Method::Surface,
                    window: aji_sync::recording::WindowState::Normal,
                    title: "> [高级房1] > 7号对弈房 观战中[第12手] - 升降级",
                    picture: Err(format!("no picture {at_ms}")),
                })
                .unwrap();
        }
        recorder.finish(60_000).unwrap();
    }

    #[tokio::test]
    async fn sync_is_refused_while_the_setting_is_off() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec");
        unreadable_recording(&recording);
        let ctx = sync_ctx(dir.path(), &recording, false);
        let start = Request::SyncStart {
            expected_revision: None,
            window: fox_sync::REPLAY.into(),
            note: None,
        };
        assert_eq!(
            handle(&ctx, start).await.unwrap_err().code,
            ErrorCode::SyncOff
        );
    }

    #[tokio::test]
    async fn sync_lists_the_replayed_window_and_says_it_can_sync() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec");
        unreadable_recording(&recording);
        let ctx = sync_ctx(dir.path(), &recording, true);
        let Response::SyncWindows { windows } = handle(&ctx, Request::SyncWindows).await.unwrap()
        else {
            panic!("windows");
        };
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].id, fox_sync::REPLAY);
        assert!(windows[0].title.contains("7号对弈房"));
        let Response::AppInfo(info) = handle(&ctx, Request::AppInfo).await.unwrap() else {
            panic!("app info");
        };
        assert!(info.board_sync);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_unreadable_window_gives_sync_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec");
        unreadable_recording(&recording);
        let ctx = sync_ctx(dir.path(), &recording, true);
        let start = Request::SyncStart {
            expected_revision: None,
            window: fox_sync::REPLAY.into(),
            note: None,
        };
        let refused = handle(&ctx, start).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::SyncUnreadable);
        assert!(source_follow::state(&ctx).is_none());
    }

    /// A recording of `window` states and Fox's title, written by the recorder as the probe does.
    fn recording_of(
        folder: &Path,
        window: aji_sync::recording::WindowState,
        picture: Option<&Path>,
    ) {
        let mut recorder = aji_sync::recording::Recorder::create(folder).unwrap();
        let picture = picture.map(|p| aji_sync::Picture::load_png(p).unwrap());
        for at_ms in [0, 1000] {
            recorder
                .add(aji_sync::recording::Sample {
                    at_ms,
                    step: "watch",
                    method: aji_sync::recording::Method::Surface,
                    window,
                    title: "> [高级房1] > 7号对弈房 观战中[第58手] - 升降级",
                    picture: picture.clone().ok_or_else(|| "minimised".to_owned()),
                })
                .unwrap();
        }
        recorder.finish(60_000).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_minimised_window_gives_sync_minimised() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec");
        recording_of(
            &recording,
            aji_sync::recording::WindowState::Minimised,
            None,
        );
        let ctx = sync_ctx(dir.path(), &recording, true);
        let start = Request::SyncStart {
            expected_revision: None,
            window: fox_sync::REPLAY.into(),
            note: None,
        };
        assert_eq!(
            handle(&ctx, start).await.unwrap_err().code,
            ErrorCode::SyncMinimised
        );
    }

    /// Aji's own drawing of the 58-move Samsung position stands for Fox's board.
    #[tokio::test(flavor = "multi_thread")]
    async fn sync_starts_from_a_board_aji_can_read() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec");
        let picture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../src/board/__screenshots__/samsung-58@1x.png");
        recording_of(
            &recording,
            aji_sync::recording::WindowState::Normal,
            Some(&picture),
        );
        let ctx = sync_ctx(dir.path(), &recording, true);
        let start = Request::SyncStart {
            expected_revision: None,
            window: fox_sync::REPLAY.into(),
            note: Some("Synced from Fox".into()),
        };
        let reply = handle(&ctx, start).await.unwrap();
        let Response::Game { snapshot, .. } = reply else {
            panic!("a game");
        };
        assert_eq!(snapshot.comment.as_deref(), Some("Synced from Fox"));
        assert!(snapshot.stones.iter().flatten().count() > 50);
        let state = source_follow::state(&ctx).unwrap();
        assert_eq!(state.source, FollowSource::Fox);
        assert!(ctx.game.lock().await.is_following());
        handle(&ctx, Request::FollowStop).await.unwrap();
    }

    #[tokio::test]
    async fn keeping_fox_behind_always_is_saved_and_announced() {
        let dir = tempfile::tempdir().unwrap();
        let events = Arc::new(Recorded::default());
        let ctx = ctx_events(dir.path(), None, events.clone());
        handle(&ctx, Request::SyncKeepBehind { always: true })
            .await
            .unwrap();
        assert!(
            load_settings(&ctx.settings_path)
                .unwrap()
                .ui
                .fox_keep_behind
        );
        assert!(events.take().iter().any(|e| matches!(
            e,
            AppEvent::SettingsChanged { settings } if settings.fox_keep_behind
        )));
    }

    #[tokio::test]
    async fn an_unknown_window_gives_sync_no_window() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec");
        unreadable_recording(&recording);
        let ctx = sync_ctx(dir.path(), &recording, true);
        let start = Request::SyncStart {
            expected_revision: None,
            window: "12345".into(),
            note: None,
        };
        assert_eq!(
            handle(&ctx, start).await.unwrap_err().code,
            ErrorCode::SyncNoWindow
        );
    }

    /// Syncs the owner's private recordings end to end, when `AJI_FOX_RECORDINGS` names them.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_real_recording_syncs_into_a_game() {
        let Some(root) = std::env::var_os("AJI_FOX_RECORDINGS") else {
            return;
        };
        let folder = std::fs::read_dir(root)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.join("recording.jsonl").exists())
            .min()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let ctx = sync_ctx(dir.path(), &folder, true);
        let start = Request::SyncStart {
            expected_revision: None,
            window: fox_sync::REPLAY.into(),
            note: Some("Synced from Fox".into()),
        };
        handle(&ctx, start).await.unwrap();
        for _ in 0..40 {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        let session = ctx.game.lock().await;
        println!(
            "synced {} steps from {}",
            session.source_len(),
            folder.display()
        );
        assert!(session.source_len() > 0);
        assert!(session.changed());
    }

    #[tokio::test]
    async fn opening_something_that_is_not_a_room_is_refused_before_any_request() {
        let ctx = ctx();
        for id in ["", "abc", "https://home.yikeweiqi.com/#/live"] {
            let replied = handle(
                &ctx,
                Request::LiveOpen {
                    id: id.into(),
                    expected_revision: None,
                    note: None,
                },
            )
            .await;
            assert!(
                matches!(
                    replied,
                    Err(ProtocolError {
                        code: ErrorCode::LiveNoGame,
                        ..
                    })
                ),
                "{id}: {replied:?}"
            );
        }
    }

    #[tokio::test]
    async fn setup_status_is_empty_before_any_job() {
        assert_eq!(
            handle(&ctx(), Request::SetupStatus).await,
            Ok(Response::SetupStatus { job: None })
        );
    }

    #[tokio::test]
    async fn setup_install_with_an_unknown_engine_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx_in(dir.path(), None);
        let error = handle(
            &ctx,
            Request::SetupInstall {
                engine: "nope".into(),
                network: NETWORK.into(),
                accept_licences: vec![CUDA_EULA.into()],
                benchmark: false,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::SetupUnknownEngine);
        assert_eq!(
            handle(&ctx, Request::SetupStatus).await,
            Ok(Response::SetupStatus { job: None })
        );
        assert!(
            !ctx.settings_path.exists(),
            "nothing is recorded for an unknown engine"
        );
    }

    #[tokio::test]
    async fn setup_install_with_an_unknown_network_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx_in(dir.path(), None);
        let error = handle(
            &ctx,
            Request::SetupInstall {
                engine: CUDA_ENGINE.into(),
                network: "nope".into(),
                accept_licences: vec![],
                benchmark: false,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::SetupUnknownNetwork);
    }

    #[tokio::test]
    async fn setting_the_download_source_writes_settings() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx_in(dir.path(), None);
        let mirror = DownloadSource::Mirror {
            url: "https://mirror.example/katago".into(),
        };
        let mut seen = ctx.source.subscribe();
        assert_eq!(
            handle(
                &ctx,
                Request::SetupSetDownloadSource {
                    source: mirror.clone()
                }
            )
            .await,
            Ok(Response::Ok)
        );
        assert_eq!(*seen.borrow_and_update(), mirror);
        assert_eq!(
            settings_json(&ctx)["downloadSource"],
            serde_json::json!({"kind": "mirror", "url": "https://mirror.example/katago"})
        );
        assert_eq!(
            load_settings(&ctx.settings_path).unwrap().download_source,
            mirror
        );
    }

    #[tokio::test]
    async fn an_invalid_download_source_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx_in(dir.path(), None);
        let error = handle(
            &ctx,
            Request::SetupSetDownloadSource {
                source: DownloadSource::Mirror {
                    url: "ftp://x".into(),
                },
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::SetupInvalidSource);
        assert_eq!(*ctx.source.borrow(), DownloadSource::Direct);
        assert!(!ctx.settings_path.exists());
    }

    #[tokio::test]
    async fn accepted_licences_are_recorded_with_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx_in(dir.path(), None);
        let Ok(Response::SetupLicences { licences, accepted }) = handle(
            &ctx,
            Request::SetupLicences {
                engine: CUDA_ENGINE.into(),
            },
        )
        .await
        else {
            panic!("expected setupLicences");
        };
        assert!(
            licences.iter().any(|l| l.text_sha256 == CUDA_EULA),
            "{licences:?}"
        );
        assert!(accepted.is_empty());

        let response = handle(
            &ctx,
            Request::SetupInstall {
                engine: CUDA_ENGINE.into(),
                network: NETWORK.into(),
                // A hash that is not one of this engine's licences is not recorded.
                accept_licences: vec![CUDA_EULA.into(), "not-a-licence".into()],
                benchmark: false,
            },
        )
        .await;
        assert_eq!(response, Ok(Response::Ok));
        // The job fails its space check without fetching anything.
        let job = ctx.installer.finished().await.expect("a job ran");
        assert!(job.outcome.is_some(), "{job:?}");

        let recorded = settings_json(&ctx)["acceptedLicences"].clone();
        let recorded = recorded.as_object().expect("an object");
        assert_eq!(recorded.keys().collect::<Vec<_>>(), [CUDA_EULA]);
        let time = recorded[CUDA_EULA].as_str().unwrap();
        assert!(
            time.len() == 20 && time.as_bytes()[10] == b'T' && time.ends_with('Z'),
            "{time}"
        );

        let Ok(Response::SetupLicences { accepted, .. }) = handle(
            &ctx,
            Request::SetupLicences {
                engine: CUDA_ENGINE.into(),
            },
        )
        .await
        else {
            panic!("expected setupLicences");
        };
        assert_eq!(accepted, [CUDA_EULA]);
    }

    /// Licences accepted in an earlier session reach the job, so it gets past its licence
    /// check (here to the space check) without the UI sending them again.
    #[tokio::test]
    async fn earlier_acceptances_carry_into_a_later_install() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx_in(dir.path(), None);
        let licences = ctx.installer.licences(CUDA_ENGINE).unwrap();
        assert!(!licences.is_empty());
        let earlier: serde_json::Map<_, _> = licences
            .iter()
            .map(|l| (l.text_sha256.clone(), "2026-01-01T00:00:00Z".into()))
            .collect();
        update_settings(&ctx.settings_path, |map| {
            map.insert("acceptedLicences".into(), earlier.clone().into());
        })
        .unwrap();
        let response = handle(
            &ctx,
            Request::SetupInstall {
                engine: CUDA_ENGINE.into(),
                network: NETWORK.into(),
                accept_licences: vec![],
                benchmark: false,
            },
        )
        .await;
        assert_eq!(response, Ok(Response::Ok));
        let job = ctx.installer.finished().await.expect("a job ran");
        assert!(
            matches!(
                job.outcome,
                Some(JobOutcome::Failed {
                    failure: FailureCode::NotEnoughSpace,
                    ..
                })
            ),
            "{job:?}"
        );
        // Nothing new was accepted, so the earlier times stand.
        assert_eq!(
            settings_json(&ctx)["acceptedLicences"],
            serde_json::Value::from(earlier)
        );
    }

    #[tokio::test]
    async fn setup_licences_for_an_unknown_engine_is_an_error() {
        let error = handle(
            &ctx(),
            Request::SetupLicences {
                engine: "nope".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::SetupUnknownEngine);
    }

    #[tokio::test]
    async fn a_cancelled_import_dialog_gives_no_network() {
        assert_eq!(
            handle(&ctx(), Request::SetupImportNetwork).await,
            Ok(Response::SetupImportNetwork { network: None })
        );
    }

    #[tokio::test]
    async fn importing_a_file_that_is_not_gzip_fails() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.txt");
        std::fs::write(&file, "not a network").unwrap();
        let ctx = ctx_in(dir.path(), Some(file));
        let error = handle(&ctx, Request::SetupImportNetwork).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::SetupImportFailed);
    }

    #[tokio::test]
    async fn importing_a_network_records_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("my net.bin.gz");
        std::fs::write(&file, [0x1f, 0x8b, 8, 0]).unwrap();
        let ctx = ctx_in(dir.path(), Some(file));
        let Ok(Response::SetupImportNetwork {
            network: Some(network),
        }) = handle(&ctx, Request::SetupImportNetwork).await
        else {
            panic!("expected an imported network");
        };
        assert_eq!(network.name, "my net");
        assert!(ctx.installer.installed().networks.contains_key(&network.id));
    }

    fn installed_with_an_active_set(root: &InstallRoot) -> Installed {
        let mut installed = Installed::default();
        installed.engines.insert(
            "eng".into(),
            InstalledEngine {
                backend: Backend::Metal,
                version: "1.18.2".into(),
                binary: "katago".into(),
            },
        );
        installed.networks.insert(
            "net".into(),
            InstalledNetwork {
                file: "net.bin.gz".into(),
                name: "net".into(),
                imported: false,
            },
        );
        let set = EngineSet {
            engine: "eng".into(),
            network: "net".into(),
            runtime: None,
            config: "configs/eng/net.cfg".into(),
            threads: 8,
            benchmark: vec![],
            name: None,
        };
        installed.active = Some(set.key());
        installed.put_set(set);
        assert!(engine_files(root, &installed, installed.active_set().unwrap()).is_some());
        installed
    }

    #[test]
    fn startup_prefers_the_dev_engine_then_the_active_set() {
        let base = std::env::temp_dir().join("aji-startup");
        let root = InstallRoot::new(base.join("data"));
        let installed = installed_with_an_active_set(&root);
        let dev = DevEngine {
            katago: base.join("dev").join("katago"),
            model: base.join("dev").join("m.bin.gz"),
            config: base.join("dev").join("a.cfg"),
        };
        let with_dev = Settings {
            dev_engine: Some(dev.clone()),
            ..Settings::default()
        };
        assert_eq!(
            startup_files(&with_dev, &installed, &root),
            Some(dev.files())
        );
        let active = startup_files(&Settings::default(), &installed, &root).unwrap();
        assert_eq!(active.katago, root.engine_dir("eng").join("katago"));
        assert_eq!(active.working_dir, root.root());
        assert_eq!(
            startup_files(&Settings::default(), &Installed::default(), &root),
            None
        );
    }

    #[test]
    fn running_names_the_dev_engine_without_a_backend() {
        let root = InstallRoot::new(std::env::temp_dir().join("aji-running").join("data"));
        let installed = installed_with_an_active_set(&root);
        let dev = DevEngine {
            katago: "/dev/katago".into(),
            model: "/dev/models/m.bin.gz".into(),
            config: "/dev/a.cfg".into(),
        };
        let settings = Settings {
            dev_engine: Some(dev),
            ..Settings::default()
        };
        assert_eq!(
            running_engine(&settings, &installed),
            Some(RunningEngine {
                backend: None,
                network_name: "m.bin.gz".into(),
                profile: None,
            })
        );
    }

    #[test]
    fn running_names_the_active_set() {
        let root = InstallRoot::new(std::env::temp_dir().join("aji-running").join("data"));
        let installed = installed_with_an_active_set(&root);
        assert_eq!(
            running_engine(&Settings::default(), &installed),
            Some(RunningEngine {
                backend: Some(Backend::Metal),
                network_name: "net".into(),
                profile: Some("net".into()),
            })
        );
        assert_eq!(
            running_engine(&Settings::default(), &Installed::default()),
            None
        );
    }

    #[test]
    fn a_rejection_is_forwarded_as_analysis_rejected() {
        let recorder = Arc::new(Recorder::default());
        let (tx, mut rx) = mpsc::unbounded_channel();
        let forward = forward_engine_events(recorder.clone(), tx);
        let rejection = aji_engine::Rejection {
            position: aji_core::PositionKey(9),
            message: "no".into(),
        };
        forward(EngineEvent::Rejected(rejection.clone()));
        assert_eq!(
            *recorder.0.lock().unwrap(),
            vec![AppEvent::AnalysisRejected { rejection }]
        );
        // Kept results go to the follower, not to clients.
        forward(EngineEvent::Stored {
            key: aji_core::PositionKey(9),
            stats: aji_engine::TrendStats {
                winrate: 0.5,
                score_lead: 0.0,
                visits: 1,
            },
        });
        assert_eq!(recorder.0.lock().unwrap().len(), 1);
        assert!(matches!(rx.try_recv(), Ok(EngineEvent::Stored { .. })));
    }

    #[tokio::test]
    async fn analysis_continue_reaches_the_engine() {
        let error = handle(&ctx(), Request::AnalysisContinue).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::EngineNotRunning);
    }

    #[tokio::test]
    async fn setup_backends_defaults_to_metal() {
        let Ok(Response::SetupBackends { recommendation }) =
            handle(&ctx(), Request::SetupBackends).await
        else {
            panic!("expected setupBackends");
        };
        assert_eq!(recommendation.default, Some(Backend::Metal));
    }

    #[tokio::test]
    async fn setup_versions_lists_the_metal_engine() {
        let Ok(Response::SetupVersions { versions }) = handle(
            &ctx(),
            Request::SetupVersions {
                backend: Backend::Metal,
            },
        )
        .await
        else {
            panic!("expected setupVersions");
        };
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].version, "1.18.2");
    }

    async fn metal_versions(ctx: &AppContext) -> Vec<aji_manager::recommend::EngineVersionChoice> {
        let Ok(Response::SetupVersions { versions }) = handle(
            ctx,
            Request::SetupVersions {
                backend: Backend::Metal,
            },
        )
        .await
        else {
            panic!("expected setupVersions");
        };
        versions
    }

    #[tokio::test]
    async fn setup_lists_mark_what_is_already_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx_in(dir.path(), None);
        let engine = metal_versions(&ctx).await[0].engine.clone();
        let Ok(Response::SetupNetworks { networks }) = handle(
            &ctx,
            Request::SetupNetworks {
                engine: engine.clone(),
            },
        )
        .await
        else {
            panic!("expected setupNetworks");
        };
        assert!(networks.networks.len() > 1);
        assert!(networks.networks.iter().all(|n| !n.installed));
        let network = networks.networks[1].network.clone();

        let root = InstallRoot::new(dir.path().join("data"));
        let mut installed = Installed::default();
        installed.engines.insert(
            engine.clone(),
            InstalledEngine {
                backend: Backend::Metal,
                version: "1.18.2".into(),
                binary: "katago".into(),
            },
        );
        installed.networks.insert(
            network.clone(),
            InstalledNetwork {
                file: format!("{network}.bin.gz"),
                name: network.clone(),
                imported: false,
            },
        );
        save_installed(&root.record_file(), &installed).unwrap();

        assert!(metal_versions(&ctx).await[0].installed);
        let Ok(Response::SetupNetworks { networks }) =
            handle(&ctx, Request::SetupNetworks { engine }).await
        else {
            panic!("expected setupNetworks");
        };
        let marked: Vec<&str> = networks
            .networks
            .iter()
            .filter(|n| n.installed)
            .map(|n| n.network.as_str())
            .collect();
        assert_eq!(marked, [network.as_str()]);
    }

    #[tokio::test]
    async fn setup_networks_for_an_unknown_engine_is_an_error() {
        let error = handle(
            &ctx(),
            Request::SetupNetworks {
                engine: "nope".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::SetupUnknownEngine);
    }

    #[tokio::test]
    async fn setup_detect_returns_the_report() {
        assert_eq!(
            handle(&ctx(), Request::SetupDetect { refresh: false }).await,
            Ok(Response::SetupDetect {
                hardware: apple_m5()
            })
        );
    }

    #[tokio::test]
    async fn app_info_reports_the_context() {
        assert_eq!(
            handle(&ctx(), Request::AppInfo).await,
            Ok(Response::AppInfo(AppInfo {
                version: "0.1.0".into(),
                os: OsKind::Macos,
                arch: "aarch64".into(),
                // Fox sync is built only into Windows builds, whatever OS the context names.
                board_sync: cfg!(windows),
            }))
        );
    }

    #[test]
    fn invalid_position_has_its_own_code() {
        let error = ProtocolError::from(EngineError::InvalidPosition);
        assert_eq!(error.code, ErrorCode::InvalidPosition);
    }

    #[tokio::test]
    async fn engine_status_reports_not_configured() {
        assert_eq!(
            handle(&ctx(), Request::EngineStatus).await,
            Ok(Response::EngineStatus {
                engine: EngineState::NotConfigured,
                position: Some(aji_core::PositionKey(0x3edb_a656_b924_370b)),
                analysis: None,
                rejected: None,
                running: None,
            })
        );
    }

    #[tokio::test]
    async fn restart_without_an_engine_is_not_configured() {
        let error = handle(&ctx(), Request::EngineRestart).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::EngineNotConfigured);
    }

    #[tokio::test]
    async fn pause_without_an_engine_is_not_running() {
        let error = handle(&ctx(), Request::AnalysisPause).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::EngineNotRunning);
    }

    #[derive(Default)]
    struct Recorder(std::sync::Mutex<Vec<AppEvent>>);

    impl EventSink for Recorder {
        fn emit(&self, event: AppEvent) {
            self.0.lock().unwrap().push(event);
        }
    }

    #[test]
    fn engine_state_events_are_forwarded() {
        let recorder = Arc::new(Recorder::default());
        let forward = forward_engine_events(recorder.clone(), mpsc::unbounded_channel().0);
        forward(EngineEvent::State(EngineState::Starting));
        assert_eq!(
            *recorder.0.lock().unwrap(),
            vec![AppEvent::EngineState {
                engine: EngineState::Starting
            }]
        );
    }

    // ------------------------------------------------------------ M5

    #[tokio::test]
    async fn settings_set_saves_applies_and_emits() {
        use crate::settings::{DiscField, LanguagePreference, ThemePreference};
        let dir = tempfile::tempdir().unwrap();
        let mut ctx = ctx_in(dir.path(), None);
        let recorded = Arc::new(Recorded::default());
        ctx.events = recorded.clone();
        let settings = UiSettings {
            language: LanguagePreference::En,
            theme: ThemePreference::Light,
            disc_lines: [DiscField::ScoreLead, DiscField::Visits],
            visit_limit: Some(800),
            default_rules: AnalysisRules::JapaneseKorean,
            show_coordinates: false,
            perspective: crate::settings::Perspective::White,
            ..UiSettings::default()
        };
        assert_eq!(
            handle(
                &ctx,
                Request::SettingsSet {
                    settings: settings.clone()
                }
            )
            .await,
            Ok(Response::Settings {
                settings: settings.clone()
            })
        );
        assert_eq!(load_settings(&ctx.settings_path).unwrap().ui, settings);
        assert_eq!(
            handle(&ctx, Request::SettingsGet).await,
            Ok(Response::Settings {
                settings: settings.clone()
            })
        );
        assert_eq!(
            *recorded.0.lock().unwrap(),
            [AppEvent::SettingsChanged { settings }]
        );
    }

    #[tokio::test]
    async fn settings_get_without_a_file_gives_the_defaults() {
        assert_eq!(
            handle(&ctx(), Request::SettingsGet).await,
            Ok(Response::Settings {
                settings: UiSettings::default()
            })
        );
    }

    #[tokio::test]
    async fn restart_is_refused_while_the_installer_holds_the_engine() {
        let ctx = ctx();
        ctx.installer.set_holds_engine(true);
        for request in [Request::EngineRestart, Request::AnalysisResume] {
            assert_eq!(
                handle(&ctx, request).await.unwrap_err().code,
                ErrorCode::EngineBusy
            );
        }
        ctx.installer.set_holds_engine(false);
        assert_eq!(
            handle(&ctx, Request::EngineRestart).await.unwrap_err().code,
            ErrorCode::EngineNotConfigured
        );
    }

    #[tokio::test]
    async fn detect_with_refresh_redetects() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let mut ctx = ctx();
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        ctx.setup = Arc::new(Setup::with_detector(
            aji_manager::manifest::ManifestStore::fixed(
                aji_manager::manifest::parse_manifest(aji_manager::manifest::BUNDLED).unwrap(),
            ),
            Arc::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
                apple_m5()
            }),
        ));
        handle(&ctx, Request::SetupDetect { refresh: false })
            .await
            .unwrap();
        handle(&ctx, Request::SetupDetect { refresh: false })
            .await
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        handle(&ctx, Request::SetupDetect { refresh: true })
            .await
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn installed_reports_no_active_set_on_an_empty_root() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx_in(dir.path(), None);
        assert_eq!(
            handle(&ctx, Request::SetupInstalled).await,
            Ok(Response::SetupInstalled {
                active: None,
                unused_bytes: 0
            })
        );
        assert_eq!(
            handle(&ctx, Request::SetupRemoveUnused).await,
            Ok(Response::SetupRemoved { freed_bytes: 0 })
        );
    }

    // ------------------------------------------------------------ M6: the game session

    use aji_core::game::{AnalysisRules, Game, Scoring};
    use aji_core::sgf::parse_sgf;
    use aji_core::{BoardSize, Komi, Move, Point};

    use crate::game::{GameWarning, NavTarget, SessionEdit};
    use crate::protocol::GameSnapshot;

    const SAMSUNG: &[u8] =
        include_bytes!("../../crates/aji-core/tests/fixtures/sgf/samsung-2025-final-2.sgf");
    const GBK_NO_CA: &[u8] =
        include_bytes!("../../crates/aji-core/tests/fixtures/sgf/gbk-no-ca.sgf");
    const COLLECTION: &[u8] =
        include_bytes!("../../crates/aji-core/tests/fixtures/sgf/collection.sgf");
    const SMALL: &str = "(;GM[1]FF[4]SZ[9]KM[7]RU[Chinese];B[ee];W[gc];B[cg];W[ce])";

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    async fn open(ctx: &AppContext, name: &str, bytes: &[u8]) -> Result<Response, ProtocolError> {
        handle(
            ctx,
            Request::GameOpen {
                expected_revision: None,
                at_end: false,
                name: name.into(),
                bytes: b64(bytes),
            },
        )
        .await
    }

    fn snap(response: Result<Response, ProtocolError>) -> (GameSnapshot, Vec<GameWarning>) {
        match response {
            Ok(Response::Game { snapshot, warnings }) => (*snapshot, warnings),
            other => panic!("expected a game reply, got {other:?}"),
        }
    }

    async fn navigate(ctx: &AppContext, to: NavTarget) -> GameSnapshot {
        snap(handle(ctx, Request::GameNavigate { to }).await).0
    }

    async fn wire(ctx: &AppContext, request: serde_json::Value) -> Result<Response, ProtocolError> {
        handle(ctx, serde_json::from_value(request).unwrap()).await
    }

    async fn exported(
        ctx: &AppContext,
        scope: &str,
        clean: bool,
        in_place: bool,
    ) -> serde_json::Value {
        let request = serde_json::json!({"type":"gameExport","options":{
            "scope":scope,"clean":clean,"inPlace":in_place
        }});
        serde_json::to_value(wire(ctx, request).await.unwrap()).unwrap()
    }

    fn exported_bytes(reply: &serde_json::Value) -> Vec<u8> {
        assert!(reply["text"].is_null());
        base64::engine::general_purpose::STANDARD
            .decode(reply["bytes"].as_str().unwrap())
            .unwrap()
    }

    // Map each byte to one code point so equality compares the original value bytes.
    // These fixtures have no multibyte character ending in an SGF delimiter.
    async fn assert_in_place_values(bytes: &[u8], encoding: &str) {
        let decoded = aji_core::sgf::decode(bytes);
        assert_eq!(decoded.encoding, encoding);
        assert!(!decoded.replaced);
        let ctx = ctx();
        assert!(
            !snap(open(&ctx, "roundtrip.sgf", bytes).await)
                .0
                .save_as_first
        );
        let reply = exported(&ctx, "game", false, true).await;
        assert_eq!(reply["fellBack"], false);
        let parsed = |raw: &[u8]| {
            let text: String = raw.iter().copied().map(char::from).collect();
            parse_sgf(&text).unwrap().games
        };
        let mut original = parsed(bytes);
        let root = &mut original[0].nodes[0];
        for (id, value) in [("FF", "4"), ("GM", "1")] {
            if root.get(id).is_none() {
                root.push(id, [value.to_owned()]);
            }
        }
        assert_eq!(original, parsed(&exported_bytes(&reply)));
    }

    #[tokio::test]
    async fn in_place_export_checks_encoded_length_including_the_exact_limit() {
        let ctx = ctx();
        open(&ctx, "size.sgf", b"(;CA[UTF-8]C[x])").await.unwrap();
        let initial = exported_bytes(&exported(&ctx, "game", false, true).await).len();
        let limit = crate::game::MAX_SGF_BYTES;
        // SGF escaping doubles each closing bracket in the comment.
        for extra in [0, 1] {
            let needed = limit - initial + 1 + extra;
            let comment = "]".repeat(needed / 2) + &"x".repeat(needed % 2);
            let edited = snap(
                handle(
                    &ctx,
                    Request::GameEdit {
                        edit: SessionEdit::SetComment {
                            node: 0,
                            text: Some(comment),
                        },
                    },
                )
                .await,
            )
            .0;
            assert!(edited.changed);
            let result = handle(
                &ctx,
                Request::GameExport {
                    options: ExportOptions {
                        in_place: true,
                        ..Default::default()
                    },
                },
            )
            .await;
            if extra == 0 {
                let Ok(Response::GameExport {
                    bytes: Some(bytes), ..
                }) = result
                else {
                    panic!("the exact limit should be writable");
                };
                assert_eq!(
                    base64::engine::general_purpose::STANDARD
                        .decode(bytes)
                        .unwrap()
                        .len(),
                    limit
                );
            } else {
                assert!(matches!(
                    result,
                    Err(ProtocolError {
                        code: ErrorCode::SgfTooLarge,
                        ..
                    })
                ));
                assert!(ctx.game.lock().await.changed());
                assert!(export_text(&ctx).await.len() > limit);
            }
        }
    }

    #[tokio::test]
    async fn gbk_values_round_trip_in_place() {
        assert_in_place_values(
            include_bytes!("../../crates/aji-core/tests/fixtures/sgf/fox-chinese.sgf"),
            "GBK",
        )
        .await;
        assert_in_place_values(
            include_bytes!("../../crates/aji-core/tests/fixtures/sgf/gbk-ca-gb2312.sgf"),
            "GBK",
        )
        .await;
        assert_in_place_values(
            include_bytes!("../../crates/aji-core/tests/fixtures/sgf/gb18030-rare.sgf"),
            "GBK",
        )
        .await;
    }

    #[tokio::test]
    async fn a_wrong_guess_still_round_trips_values() {
        for bytes in [
            include_bytes!("../../crates/aji-core/tests/fixtures/sgf/translated-fujitsu-2008.sgf")
                .as_slice(),
            include_bytes!(
                "../../crates/aji-core/tests/fixtures/sgf/translated-samsung-2009-1.sgf"
            )
            .as_slice(),
            include_bytes!(
                "../../crates/aji-core/tests/fixtures/sgf/translated-samsung-2009-2.sgf"
            )
            .as_slice(),
        ] {
            assert_in_place_values(bytes, "EUC-KR").await;
        }
    }

    #[tokio::test]
    async fn a_shift_jis_yen_sign_cannot_escape_the_following_node() {
        let ctx = ctx();
        // The original comment is the single Shift_JIS character U+65E5.
        let original = b"(;CA[Shift_JIS]C[\x93\xfa];B[aa])";
        open(&ctx, "japanese.sgf", original).await.unwrap();
        wire(
            &ctx,
            serde_json::json!({
                "type":"gameEdit", "edit":{"kind":"setComment","node":0,"text":"100¥"}
            }),
        )
        .await
        .unwrap();
        let reply = exported(&ctx, "game", false, true).await;
        let bytes = exported_bytes(&reply);
        let decoded = aji_core::sgf::decode(&bytes);
        let game = parse_sgf(&decoded.text).unwrap().games.remove(0);
        assert_eq!(game.nodes[0].first("C"), Some("100¥"));
        assert_eq!(game.nodes[1].first("B"), Some("aa"));
        assert_eq!(game.nodes[0].first("CA"), Some("UTF-8"));
        assert_eq!(reply["fellBack"], true);
    }

    #[tokio::test]
    async fn the_source_is_utf8_after_save_as_or_a_fallback() {
        for in_place in [true, false] {
            let ctx = ctx();
            open(&ctx, "gbk.sgf", GBK_NO_CA).await.unwrap();
            if in_place {
                wire(&ctx, serde_json::json!({"type":"gameEdit","edit":{"kind":"setComment","node":0,"text":"🎲"}})).await.unwrap();
            }
            let reply = exported(&ctx, "game", false, in_place).await;
            assert_eq!(reply["fellBack"], in_place);
            let text = if in_place {
                String::from_utf8(exported_bytes(&reply)).unwrap()
            } else {
                reply["text"].as_str().unwrap().to_owned()
            };
            assert!(text.contains("CA[UTF-8]"));
            wire(
                &ctx,
                serde_json::json!({"type":"gameSaved","editId":reply["editId"],"gameRevision":reply["gameRevision"],"utf8":true}),
            )
            .await
            .unwrap();
            let again = exported(&ctx, "game", false, true).await;
            assert_eq!(again["fellBack"], false);
            assert_eq!(exported_bytes(&again), text.as_bytes());
        }
    }

    #[tokio::test]
    async fn branch_export_writes_the_path_and_the_line() {
        let ctx = ctx();
        open(
            &ctx,
            "branches.sgf",
            b"(;SZ[9];B[aa](;W[bb])(;W[dd];B[ee]))(;GN[other])",
        )
        .await
        .unwrap();
        navigate(&ctx, NavTarget::Node(3)).await;
        let reply = exported(&ctx, "branch", false, false).await;
        let games = parse_sgf(reply["text"].as_str().unwrap()).unwrap().games;
        assert_eq!(games.len(), 1);
        assert!(games[0].variations.is_empty());
        assert_eq!(
            games[0].nodes[1..]
                .iter()
                .map(|n| &n.props[0].values[0][..])
                .collect::<Vec<_>>(),
            ["aa", "dd", "ee"]
        );
    }

    #[tokio::test]
    async fn clean_export_has_no_comments_or_analysis() {
        let ctx = ctx();
        open(
            &ctx,
            "branches.sgf",
            b"(;SZ[9]LZOP[root]LZOP2[opaque root]C[root];B[aa](;W[bb]LZ[x]LZ2[opaque move])(;W[dd]C[y]XX[z]))(;GN[other]C[other]LZ2[opaque other])",
        )
        .await
        .unwrap();
        let reply = exported(&ctx, "game", true, false).await;
        let text = reply["text"].as_str().unwrap();
        assert!(!text.contains("C[") && !text.contains("LZ"), "{text}");
        assert!(text.contains("XX[z]"));
        let normal = export_text(&ctx).await;
        for original in [
            "LZOP2[opaque root]",
            "LZ2[opaque move]",
            "LZ2[opaque other]",
            "C[other]",
        ] {
            assert!(normal.contains(original));
        }
        let branch = exported(&ctx, "branch", false, false).await;
        let branch = branch["text"].as_str().unwrap();
        assert!(branch.contains("LZOP2[opaque root]") && branch.contains("LZ2[opaque move]"));
    }

    #[tokio::test]
    async fn an_edit_after_export_stays_unsaved() {
        let ctx = ctx();
        for i in 1..=7 {
            wire(&ctx, serde_json::json!({"type":"gameEdit","edit":{"kind":"setComment","node":0,"text":i.to_string()}})).await.unwrap();
        }
        let reply = exported(&ctx, "game", false, false).await;
        assert_eq!(reply["editId"], 7);
        wire(
            &ctx,
            serde_json::json!({"type":"gameEdit","edit":{"kind":"pass"}}),
        )
        .await
        .unwrap();
        let s = snap(
            wire(
                &ctx,
                serde_json::json!({"type":"gameSaved","editId":reply["editId"],"gameRevision":reply["gameRevision"],"utf8":true}),
            )
            .await,
        )
        .0;
        assert!(s.changed);
    }

    #[tokio::test]
    async fn a_header_only_game_saves() {
        let ctx = ctx();
        open(&ctx, "header.sgf", b"(;GN[final])").await.unwrap();
        assert!(export_text(&ctx).await.contains("GN[final]"));
    }

    #[tokio::test]
    async fn flatten_checks_the_source_roots_analysis_before_export_and_reopen() {
        let lz = "KataGo 51.3 800 -0.5 15.0\nmove D4 visits 700 winrate 4870 prior 2010 scoreMean -0.5 pv D4";
        let input = format!("(;SZ[9]AB[aa]PL[W]LZOP[{lz}]LZOP2[opaque];W[bb])");
        for write_analysis in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let ctx = ctx_in(dir.path(), None);
            open(&ctx, "flatten.sgf", input.as_bytes()).await.unwrap();
            save_analysis(&ctx, write_analysis).await;
            let flatten = Request::GameEdit {
                edit: SessionEdit::Flatten,
            };
            // Rebuilding an identical setup root preserves its analysis.
            let unchanged = snap(handle(&ctx, flatten.clone()).await).0;
            assert!(export_text(&ctx).await.contains("LZOP[KataGo "));
            handle(&ctx, Request::GameUndo).await.unwrap();
            navigate(&ctx, NavTarget::Last).await;
            let changed = snap(handle(&ctx, flatten).await).0;
            assert_ne!(changed.position_key, unchanged.position_key);
            let text = export_text(&ctx).await;
            assert!(text.contains("LZOP2[opaque]"));
            let again = ctx_in(&dir.path().join("reopen"), None);
            let reopened = snap(open(&again, "copy.sgf", text.as_bytes()).await).0;
            assert!(
                again
                    .engine
                    .updates(vec![reopened.position_key.unwrap()])
                    .await[0]
                    .is_none()
            );
            assert!(!text.contains("LZOP["));
            handle(&ctx, Request::GameUndo).await.unwrap();
            save_analysis(&ctx, false).await;
            assert!(export_text(&ctx).await.contains(lz));
        }
    }

    #[tokio::test]
    async fn clearing_the_game_also_clears_attached_tryout_positions() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, _) = nine(dir.path()).await;
        for edit in [
            SessionEdit::TryoutStart,
            SessionEdit::Play { mv: Move::Pass },
        ] {
            handle(&ctx, Request::GameEdit { edit }).await.unwrap();
        }
        let scratch = ctx.game.lock().await.position().unwrap().key();
        ctx.engine.import(vec![kept(scratch, 0.61, None)]).await;
        assert!(ctx.engine.summaries(vec![scratch]).await[0].is_some());
        handle(
            &ctx,
            Request::CacheClear {
                scope: CacheScope::Game,
            },
        )
        .await
        .unwrap();
        assert!(ctx.engine.summaries(vec![scratch]).await[0].is_none());
    }

    #[tokio::test]
    async fn edited_positions_do_not_reimport_stale_analysis_and_undo_restores_it() {
        let lz = "KataGo 51.3 800 -0.5 15.0\nmove D4 visits 700 winrate 4870 prior 2010 scoreMean -0.5 pv D4";
        let original = format!("(;SZ[9]RU[Chinese]LZOP[{lz}](;B[bb]LZ[opaque])(;B[dd]LZ[{lz}]))");
        for write_analysis in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let ctx = ctx_in(dir.path(), None);
            open(&ctx, "analysis.sgf", original.as_bytes())
                .await
                .unwrap();
            let original_branch = navigate(&ctx, NavTarget::Node(2))
                .await
                .position_key
                .unwrap();
            let mut replacement = ctx
                .engine
                .updates(vec![original_branch])
                .await
                .remove(0)
                .unwrap();
            navigate(&ctx, NavTarget::First).await;
            save_analysis(&ctx, write_analysis).await;
            let edited = snap(
                handle(
                    &ctx,
                    Request::GameEdit {
                        edit: SessionEdit::SetRules {
                            rules: Some(AnalysisRules::JapaneseKorean),
                        },
                    },
                )
                .await,
            )
            .0;
            let edited_root = edited.position_key.unwrap();
            let edited_branch = navigate(&ctx, NavTarget::Node(2))
                .await
                .position_key
                .unwrap();
            let text = export_text(&ctx).await;
            let again = ctx_in(&dir.path().join("reopen"), None);
            open(&again, "export.sgf", text.as_bytes()).await.unwrap();
            assert!(
                again
                    .engine
                    .updates(vec![edited_root, edited_branch])
                    .await
                    .iter()
                    .all(Option::is_none)
            );
            assert!(text.contains("LZ[opaque]"));
            assert!(!text.contains("LZOP[") && !text.contains(lz));

            // A fresh cached result for the edited key takes precedence on an analysis export.
            replacement.position = edited_branch;
            replacement.winrate = 0.75;
            replacement.root_visits = 600;
            ctx.engine
                .import(vec![Row {
                    update: replacement,
                    imported: false,
                    katago_version: "test".into(),
                }])
                .await;
            let text = export_text(&ctx).await;
            let game = parse_sgf(&text).unwrap().games.remove(0);
            let written = game.variations[1].nodes[0].first("LZ");
            assert_eq!(written.is_some(), write_analysis);
            if let Some(written) = written {
                assert!(written.starts_with("KataGo 75.0 600"));
            }

            handle(&ctx, Request::GameUndo).await.unwrap();
            save_analysis(&ctx, false).await;
            let text = export_text(&ctx).await;
            let restored = parse_sgf(&text).unwrap().games.remove(0);
            assert_eq!(restored.nodes[0].first("LZOP"), Some(lz));
            assert_eq!(restored.variations[1].nodes[0].first("LZ"), Some(lz));

            // Inserting above the branches changes their positions while the root still matches.
            navigate(&ctx, NavTarget::First).await;
            handle(
                &ctx,
                Request::GameEdit {
                    edit: SessionEdit::InsertMove {
                        color: aji_core::Color::Black,
                        mv: Move::Pass,
                    },
                },
            )
            .await
            .unwrap();
            let text = export_text(&ctx).await;
            let inserted = parse_sgf(&text).unwrap().games.remove(0);
            assert_eq!(inserted.nodes[0].first("LZOP"), Some(lz));
            assert_eq!(inserted.variations[1].nodes[0].first("LZ"), None);
        }
    }

    #[tokio::test]
    async fn lz_on_branch_nodes_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx_in(dir.path(), None);
        open(&ctx, "branches.sgf", b"(;SZ[9](;B[bb])(;B[dd]))")
            .await
            .unwrap();
        let key = navigate(&ctx, NavTarget::Node(2))
            .await
            .position_key
            .unwrap();
        let mut row = kept(key, 0.42, None);
        row.update.candidates.push(aji_engine::Candidate {
            mv: Move::Pass,
            order: 0,
            visits: 600,
            winrate: 0.42,
            score_lead: 0.0,
            prior: 0.1,
            pv: vec![Move::Pass],
        });
        ctx.engine.import(vec![row]).await;
        save_analysis(&ctx, true).await;
        let text = export_text(&ctx).await;
        let game = parse_sgf(&text).unwrap().games.remove(0);
        assert!(game.variations[0].nodes[0].get("LZ").is_none());
        assert!(game.variations[1].nodes[0].get("LZ").is_some());
        let other = ctx_in(&dir.path().join("again"), None);
        open(&other, "again.sgf", text.as_bytes()).await.unwrap();
        assert_eq!(
            other.engine.updates(vec![key]).await[0]
                .as_ref()
                .unwrap()
                .root_visits,
            600
        );
    }

    #[tokio::test]
    async fn edit_undo_redo_answer_with_snapshots() {
        use serde_json::json;
        let ctx = ctx();
        let run = |request| wire(&ctx, request);
        let play = snap(run(json!({"type":"gameEdit","edit":{"kind":"pass"}})).await).0;
        assert_eq!((play.move_number, play.last_move), (1, Some(Move::Pass)));
        assert!(play.can_undo);
        let undone = snap(run(json!({"type":"gameUndo"})).await).0;
        assert_eq!(undone.move_number, 0);
        assert!(undone.can_redo);
        let redone = snap(run(json!({"type":"gameRedo"})).await).0;
        assert_eq!(redone.move_number, 1);
        assert!(redone.changed);
    }

    #[tokio::test]
    async fn tree_event_only_on_structure_changes() {
        use serde_json::json;
        let mut ctx = ctx();
        let recorded = Arc::new(Recorded::default());
        ctx.events = recorded.clone();
        open(&ctx, "branches.sgf", b"(;SZ[9];B[aa](;W[bb])(;W[cc]))")
            .await
            .unwrap();
        navigate(&ctx, NavTarget::Node(3)).await;
        let edit = |text| {
            wire(
                &ctx,
                json!({"type":"gameEdit","edit":{"kind":"setComment","node":3,"text":text}}),
            )
        };
        edit("one").await.unwrap();
        edit("two").await.unwrap();
        wire(&ctx, json!({"type":"gameUndo"})).await.unwrap();
        wire(&ctx, json!({"type":"gameUndo"})).await.unwrap();
        wire(&ctx, json!({"type":"gameRedo"})).await.unwrap();
        handle(
            &ctx,
            Request::GameNew {
                size: 9,
                expected_revision: None,
            },
        )
        .await
        .unwrap();
        let events: Vec<_> = recorded
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|e| serde_json::to_value(e).unwrap())
            .collect();
        let trees: Vec<_> = events
            .iter()
            .filter(|e| e["type"] == "gameTree")
            .map(|e| &e["tree"])
            .collect();
        assert_eq!(
            trees
                .iter()
                .map(|t| t["revision"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            [1, 2, 3, 4, 5]
        );
        assert_eq!(trees[1]["nodes"][3]["flags"], 1);
        let lines: Vec<_> = events
            .iter()
            .filter(|e| e["type"] == "gameTrend")
            .map(|e| e["revision"].as_u64().unwrap())
            .collect();
        assert_eq!(lines, [1, 2, 3]);
    }

    #[tokio::test]
    async fn rules_edit_stops_the_job() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let (ctx, _) = nine(dir.path()).await;
        for request in [
            json!({"type":"gameEdit","edit":{"kind":"setRules","rules":{"kind":"japaneseKorean"}}}),
            json!({"type":"gameUndo"}),
            json!({"type":"gameRedo"}),
        ] {
            started(&ctx).await;
            wire(&ctx, request).await.unwrap();
            assert!(!ctx.follow.lock().unwrap().flow.is_running());
        }
    }

    #[tokio::test]
    async fn an_illegal_move_is_refused_with_its_reason() {
        use serde_json::json;
        let ctx = ctx();
        open(&ctx, "occupied.sgf", b"(;SZ[9]AB[aa])").await.unwrap();
        let request =
            json!({"type":"gameEdit","edit":{"kind":"play","mv":{"type":"play","x":0,"y":0}}});
        let error = serde_json::to_value(wire(&ctx, request).await.unwrap_err()).unwrap();
        assert_eq!(error["code"], "gameIllegalMove");
        assert_eq!(error["detail"], "occupied");
    }

    #[tokio::test]
    async fn an_edit_while_the_open_request_is_pending_wins_before_replacement() {
        let ctx = ctx();
        let mut game = ctx.game.lock().await;
        let old_revision = game.revision();
        let opening = game_open(
            &ctx,
            "later.sgf".into(),
            b64(SMALL.as_bytes()),
            false,
            Some(old_revision),
        );
        tokio::pin!(opening);
        // Poll the real open future into the parser while we hold the commit lock.
        tokio::select! {
            biased;
            result = &mut opening => panic!("open completed with the old session locked: {result:?}"),
            () = tokio::task::yield_now() => {}
        }
        game.edit(SessionEdit::Pass).unwrap();
        drop(game);
        assert_eq!(opening.await.unwrap_err().code, ErrorCode::GameChanged);
        let snapshot = ctx.game.lock().await.snapshot();
        assert_eq!(snapshot.move_number, 1);
        assert!(snapshot.changed);
        assert!(snapshot.name.is_none());
    }

    #[tokio::test]
    async fn open_at_end_lands_on_the_last_move() {
        use serde_json::json;
        let ctx = ctx();
        let request = json!({"type":"gameOpen","name":"end.sgf","bytes":b64(b"(;SZ[9];B[aa];W[];C[end]"),"atEnd":true});
        let s = snap(wire(&ctx, request).await).0;
        assert_eq!((s.line_index, s.last_move), (2, Some(Move::Pass)));
        assert!(s.save_as_first);
        let s = snap(
            wire(
                &ctx,
                json!({"type":"gameSaved","editId":0,"gameRevision":s.game_revision,"utf8":true}),
            )
            .await,
        )
        .0;
        assert!(!s.save_as_first);
    }

    /// Follows a real Yike broadcast for a while. Run by hand with `--ignored` while one is live.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs the network and a live Yike broadcast"]
    async fn follows_a_live_yike_room() {
        aji_live::ensure_crypto_provider();
        let ctx = ctx();
        let Response::LiveList { games, .. } = handle(&ctx, Request::LiveList { page: None })
            .await
            .unwrap()
        else {
            panic!("a list");
        };
        let Some(room) = games.iter().find(|g| g.status == LiveStatus::Live) else {
            eprintln!("no live room now; nothing to follow");
            return;
        };
        eprintln!(
            "following room {} ({} vs {})",
            room.id, room.black, room.white
        );
        let open = Request::LiveOpen {
            id: room.id.clone(),
            expected_revision: None,
            note: Some(format!("Yike live {}", room.link)),
        };
        handle(&ctx, open).await.unwrap();
        let opened = ctx.game.lock().await.source_len();
        for _ in 0..12 {
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            let state = source_follow::state(&ctx).expect("still followed");
            let len = ctx.game.lock().await.source_len();
            eprintln!(
                "{:?}: source says {} moves, the game has {len}",
                state.status, state.moves
            );
            assert_eq!(state.moves, len);
        }
        let session = ctx.game.lock().await;
        assert!(session.source_len() >= opened);
        let root = session.snapshot().info;
        eprintln!(
            "opened at {opened}, now {}; root {root:?}",
            session.source_len()
        );
    }

    #[tokio::test]
    #[ignore = "release performance budget"]
    async fn tree_payload_for_ten_thousand_nodes_is_fast() {
        use serde_json::json;
        let ctx = ctx();
        let branch = format!("({})", ";B[];W[]".repeat(10));
        let text = format!("(;SZ[19]{})", branch.repeat(500));
        open(&ctx, "tree.sgf", text.as_bytes()).await.unwrap();
        let now = std::time::Instant::now();
        let tree = wire(&ctx, json!({"type":"gameTree"})).await.unwrap();
        let elapsed = now.elapsed();
        let value = serde_json::to_value(tree).unwrap();
        assert_eq!(value["nodes"].as_array().unwrap().len(), 10001);
        eprintln!("10,001-node tree payload: {elapsed:?}");
        assert!(elapsed < std::time::Duration::from_millis(100));
    }

    #[tokio::test]
    #[ignore = "release performance budget"]
    async fn edit_undo_redo_on_three_hundred_moves() {
        let ctx = ctx();
        let source = parse_sgf(std::str::from_utf8(SAMSUNG).unwrap()).unwrap();
        let moves = &source.games[0].nodes[1..];
        let mut fixture = String::from("(;SZ[19]");
        for i in 0..300 {
            if i % 6 == 0 {
                fixture.push('(');
            }
            let color = if i % 2 == 0 { "B" } else { "W" };
            let point = moves
                .get(i)
                .and_then(|node| node.first(color))
                .unwrap_or("");
            fixture.push_str(&format!(";{color}[{point}]"));
        }
        fixture.push_str(&")(;B[])".repeat(50));
        fixture.push(')');
        open(&ctx, "performance.sgf", fixture.as_bytes())
            .await
            .unwrap();
        let last = navigate(&ctx, NavTarget::Last).await;
        assert_eq!(last.line_length, 300);
        let tree = ctx.game.lock().await.tree();
        assert_eq!(tree.nodes.len(), 351);
        for request in [
            Request::GameEdit {
                edit: SessionEdit::Pass,
            },
            Request::GameUndo,
            Request::GameRedo,
        ] {
            let now = std::time::Instant::now();
            let s = snap(handle(&ctx, request.clone()).await).0;
            let elapsed = now.elapsed();
            assert_eq!(
                s.move_number,
                if request == Request::GameUndo {
                    300
                } else {
                    301
                }
            );
            eprintln!("{request:?} on 300 moves / 50 variations: {elapsed:?}");
            assert!(elapsed < std::time::Duration::from_millis(50));
        }
    }

    /// The game the tests opened, built again, to compute the positions the engine should get.
    fn reference(bytes: &[u8]) -> Game {
        let text = aji_core::sgf::decode(bytes).text;
        let tree = parse_sgf(&text).unwrap().games.remove(0);
        Game::from_sgf(tree, AnalysisRules::Chinese).unwrap().0
    }

    fn main_line_key(game: &Game, index: usize, rules: &AnalysisRules) -> aji_core::PositionKey {
        game.position_at(game.main_line()[index], rules)
            .unwrap()
            .key()
    }

    fn game_events(ctx: &AppContext, recorded: &Recorded) -> Vec<u64> {
        let _ = ctx;
        recorded
            .0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                AppEvent::GameSnapshot { snapshot } => Some(snapshot.revision),
                _ => None,
            })
            .collect()
    }

    #[tokio::test]
    async fn open_navigate_and_export() {
        let ctx = ctx();
        let (s, warnings) = snap(open(&ctx, "small.sgf", SMALL.as_bytes()).await);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.name.as_deref(), Some("small"));
        assert_eq!((s.size, s.move_number, s.line_length), (9, 0, 4));
        assert!(s.at_start && !s.at_end && s.has_moves);
        let game = reference(SMALL.as_bytes());
        let rules = AnalysisRules::Custom {
            details: None,
            komi: Komi::new(7.0).unwrap(),
            scoring: Scoring::Area,
        };
        assert_eq!(s.rules.current, rules);
        assert_eq!(s.position_key, Some(main_line_key(&game, 0, &rules)));
        assert_eq!(ctx.engine.status().position, s.position_key);

        let s = navigate(&ctx, NavTarget::Last).await;
        assert!(s.at_end && !s.at_start);
        assert_eq!(s.move_number, 4);
        assert_eq!(s.next_color, aji_core::Color::Black);
        assert_eq!(s.last_move, Some(Move::Play(Point { x: 2, y: 4 })));
        assert_eq!(
            ctx.engine.status().position,
            Some(main_line_key(&game, 4, &rules))
        );
        assert_eq!(s.stones.iter().flatten().count(), 4);

        navigate(&ctx, NavTarget::First).await;
        let s = navigate(&ctx, NavTarget::Move(9999)).await;
        assert!(s.at_end);
        let s = navigate(&ctx, NavTarget::Move(2)).await;
        assert_eq!(s.move_number, 2);
        let s = navigate(&ctx, NavTarget::Previous).await;
        assert_eq!(s.move_number, 1);
        let s = navigate(&ctx, NavTarget::Next).await;
        assert_eq!(s.move_number, 2);

        let Ok(Response::GameExport {
            name,
            text: Some(text),
            ..
        }) = handle(
            &ctx,
            Request::GameExport {
                options: Default::default(),
            },
        )
        .await
        else {
            panic!("expected an export");
        };
        assert_eq!(name, "small.sgf");
        let again = Game::from_sgf(
            parse_sgf(&text).unwrap().games.remove(0),
            AnalysisRules::Chinese,
        )
        .unwrap()
        .0;
        let moves =
            |g: &Game| -> Vec<_> { g.main_line().iter().map(|&n| g.last_move(n)).collect() };
        assert_eq!(moves(&again), moves(&game));
        assert!(text.contains("KM[7]"), "{text}");
    }

    #[tokio::test]
    async fn an_illegal_node_keeps_its_move_and_has_no_stats() {
        let ctx = ctx();
        open(&ctx, "illegal.sgf", b"(;GM[1]FF[4]SZ[9];B[cc];W[cc])")
            .await
            .unwrap();
        let Ok(Response::Trend { nodes, .. }) = handle(&ctx, Request::GameTrend).await else {
            panic!("expected a trend");
        };
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[2].mover, Some(aji_core::Color::White));
        assert_eq!(nodes[2].mv, Some(Move::Play(Point { x: 2, y: 2 })));
        assert_eq!((nodes[2].stats, nodes[2].loss), (None, None));
    }

    #[tokio::test]
    async fn game_trend_has_a_node_per_main_line_node() {
        let ctx = ctx();
        open(&ctx, "samsung.sgf", SAMSUNG).await.unwrap();
        let Ok(Response::Trend { nodes, .. }) = handle(&ctx, Request::GameTrend).await else {
            panic!("expected a trend");
        };
        let game = reference(SAMSUNG);
        assert_eq!(nodes.len(), game.main_line().len());
        assert!(nodes.iter().all(|n| n.stats.is_none()), "no engine ran");
    }

    #[tokio::test]
    async fn trend_includes_replayed_side_and_job_eligibility() {
        use serde_json::json;
        let mut ctx = ctx();
        let recorded = Arc::new(Recorded::default());
        ctx.events = recorded.clone();
        open(&ctx, "setup.sgf", b"(;SZ[9]AB[aa]PL[W];W[bb];C[note])")
            .await
            .unwrap();
        navigate(&ctx, NavTarget::Last).await;
        wire(
            &ctx,
            json!({"type":"gameEdit","edit":{"kind":"tryoutStart"}}),
        )
        .await
        .unwrap();
        wire(
            &ctx,
            json!({"type":"gameEdit","edit":{"kind":"play","mv":{"type":"play","x":3,"y":3}}}),
        )
        .await
        .unwrap();
        let reply = wire(&ctx, json!({"type":"gameTrend"})).await.unwrap();
        let value = serde_json::to_value(reply).unwrap();
        let nodes = value["nodes"].as_array().unwrap();
        let sides: Vec<_> = nodes.iter().map(|n| (&n["toPlay"], &n["tryout"])).collect();
        assert_eq!(
            serde_json::to_value(sides).unwrap(),
            json!([
                ["white", false],
                ["black", false],
                ["black", false],
                ["white", true]
            ])
        );
        let scratch = nodes[3]["node"].clone();
        for (request, expected_tryout) in [
            (
                json!({"type":"gameEdit","edit":{"kind":"tryoutKeep","node":scratch}}),
                false,
            ),
            (json!({"type":"gameUndo"}), true),
            (json!({"type":"gameRedo"}), false),
        ] {
            recorded.0.lock().unwrap().clear();
            wire(&ctx, request).await.unwrap();
            let events = recorded.0.lock().unwrap();
            assert!(events.iter().any(|event| matches!(event,
                AppEvent::GameTrend{nodes,..} if nodes[3].tryout == expected_tryout
            )));
        }
    }

    fn trend_events(recorded: &Recorded) -> usize {
        recorded
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, AppEvent::GameTrend { .. }))
            .count()
    }

    #[tokio::test]
    async fn game_trend_is_pushed_on_open_new_and_rules_change_not_on_navigate() {
        let mut ctx = ctx();
        let recorded = Arc::new(Recorded::default());
        ctx.events = recorded.clone();
        open(&ctx, "samsung.sgf", SAMSUNG).await.unwrap();
        assert_eq!(trend_events(&recorded), 1);
        navigate(&ctx, NavTarget::Next).await;
        navigate(&ctx, NavTarget::Last).await;
        assert_eq!(trend_events(&recorded), 1);
        handle(
            &ctx,
            Request::GameEdit {
                edit: SessionEdit::SetRules {
                    rules: Some(AnalysisRules::Custom {
                        details: None,
                        komi: Komi::new(0.5).unwrap(),
                        scoring: Scoring::Area,
                    }),
                },
            },
        )
        .await
        .unwrap();
        assert_eq!(trend_events(&recorded), 2);
        handle(
            &ctx,
            Request::GameNew {
                size: 9,
                expected_revision: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(trend_events(&recorded), 3);
    }

    #[tokio::test]
    async fn navigation_is_ordered() {
        let ctx = Arc::new(ctx());
        open(&ctx, "samsung.sgf", SAMSUNG).await.unwrap();
        let tasks: Vec<_> = (0..50)
            .map(|_| {
                let ctx = Arc::clone(&ctx);
                tokio::spawn(async move {
                    handle(
                        &ctx,
                        Request::GameNavigate {
                            to: NavTarget::Next,
                        },
                    )
                    .await
                })
            })
            .collect();
        for task in tasks {
            task.await.unwrap().unwrap();
        }
        let s = snap(handle(&ctx, Request::GameSnapshot).await).0;
        assert_eq!(s.move_number, 50);
        let game = reference(SAMSUNG);
        assert_eq!(
            ctx.engine.status().position,
            Some(main_line_key(&game, 50, &s.rules.current))
        );
    }

    #[tokio::test]
    async fn illegal_node_clears_the_engine() {
        let ctx = ctx();
        let text = "(;GM[1]FF[4]SZ[19];B[pd];W[pd];B[dd])";
        open(&ctx, "occupied.sgf", text.as_bytes()).await.unwrap();
        let s = navigate(&ctx, NavTarget::Move(2)).await;
        assert_eq!(s.illegal, Some(aji_core::game::Illegal::Occupied));
        assert_eq!(s.position_key, None);
        assert_eq!(ctx.engine.status().position, None);
        let s = navigate(&ctx, NavTarget::Next).await;
        assert_eq!(s.illegal, None);
        assert!(s.position_key.is_some());
        assert_eq!(ctx.engine.status().position, s.position_key);
    }

    #[tokio::test]
    async fn set_rules() {
        let ctx = ctx();
        open(&ctx, "small.sgf", SMALL.as_bytes()).await.unwrap();
        navigate(&ctx, NavTarget::Next).await;
        let custom = AnalysisRules::Custom {
            details: None,
            komi: Komi::new(7.0).unwrap(),
            scoring: Scoring::Territory,
        };
        let s = snap(
            handle(
                &ctx,
                Request::GameEdit {
                    edit: SessionEdit::SetRules {
                        rules: Some(custom),
                    },
                },
            )
            .await,
        )
        .0;
        assert!(s.rules.changed);
        assert_eq!(s.rules.current, custom);
        assert_eq!(s.rules.ru.as_deref(), Some("Chinese"));
        assert_eq!(s.rules.km.as_deref(), Some("7"));
        let game = reference(SMALL.as_bytes());
        let expected = game.position_at(game.main_line()[1], &custom).unwrap();
        assert_eq!(expected.komi, Komi::new(7.0).unwrap());
        assert_eq!(expected.rules, aji_core::Rules::Japanese.into());
        assert_eq!(ctx.engine.status().position, Some(expected.key()));
        let Ok(Response::GameExport {
            text: Some(text), ..
        }) = handle(
            &ctx,
            Request::GameExport {
                options: Default::default(),
            },
        )
        .await
        else {
            panic!("expected an export");
        };
        assert!(
            text.contains("RU[Japanese]") && text.contains("KM[7]"),
            "{text}"
        );

        let s = snap(
            handle(
                &ctx,
                Request::GameEdit {
                    edit: SessionEdit::SetRules { rules: None },
                },
            )
            .await,
        )
        .0;
        assert!(!s.rules.changed);
        assert_eq!(s.rules.current, s.rules.from_file);
        let Ok(Response::GameExport {
            text: Some(text), ..
        }) = handle(
            &ctx,
            Request::GameExport {
                options: Default::default(),
            },
        )
        .await
        else {
            panic!("expected an export");
        };
        assert!(
            text.contains("RU[Chinese]") && !text.contains("RU[Japanese]"),
            "{text}"
        );

        let wild = AnalysisRules::Custom {
            details: None,
            komi: Komi::new(151.0).unwrap(),
            scoring: Scoring::Area,
        };
        let error = handle(
            &ctx,
            Request::GameEdit {
                edit: SessionEdit::SetRules { rules: Some(wild) },
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::Internal);
    }

    #[tokio::test]
    async fn new_game_uses_default_rules() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx_in(dir.path(), None);
        std::fs::create_dir_all(dir.path().join("config")).unwrap();
        std::fs::write(
            &ctx.settings_path,
            r#"{"defaultRules":{"kind":"japaneseKorean"}}"#,
        )
        .unwrap();
        let s = snap(
            handle(
                &ctx,
                Request::GameNew {
                    size: 13,
                    expected_revision: None,
                },
            )
            .await,
        )
        .0;
        assert_eq!(s.size, 13);
        assert_eq!(s.rules.current, AnalysisRules::JapaneseKorean);
        assert!(!s.has_moves && s.at_start && s.at_end);
        assert_eq!(s.name, None);
        let position = aji_core::Position::empty(
            BoardSize::new(13).unwrap(),
            aji_core::Rules::Japanese.into(),
            Komi::new(6.5).unwrap(),
        );
        assert_eq!(ctx.engine.status().position, Some(position.key()));
        let error = handle(
            &ctx,
            Request::GameNew {
                size: 4,
                expected_revision: None,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::SgfUnsupportedSize);
        assert_eq!(snap(handle(&ctx, Request::GameSnapshot).await).0.size, 13);
        let error = handle(
            &ctx,
            Request::GameExport {
                options: Default::default(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::GameEmpty);
    }

    #[tokio::test]
    async fn open_errors() {
        let ctx = ctx();
        open(&ctx, "small.sgf", SMALL.as_bytes()).await.unwrap();
        let big = vec![b' '; 20 * 1024 * 1024 + 1];
        let cases: [(&[u8], ErrorCode); 4] = [
            (&big, ErrorCode::SgfTooLarge),
            (b"hello", ErrorCode::SgfNotAGame),
            (b"(;GM[2]FF[4]SZ[8];B[aa])", ErrorCode::SgfNotGo),
            (
                b"(;GM[1]FF[4]SZ[19:13];B[aa])",
                ErrorCode::SgfUnsupportedSize,
            ),
        ];
        for (bytes, code) in cases {
            let error = open(&ctx, "bad.sgf", bytes).await.unwrap_err();
            assert_eq!(error.code, code);
            if code == ErrorCode::SgfUnsupportedSize {
                assert_eq!(error.detail.as_deref(), Some("19x13"));
            } else {
                assert_eq!(error.detail, None);
            }
        }
        let error = handle(
            &ctx,
            Request::GameOpen {
                expected_revision: None,
                at_end: false,
                name: "bad.sgf".into(),
                bytes: "not base64!".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::Internal);
        let s = snap(handle(&ctx, Request::GameSnapshot).await).0;
        assert_eq!(s.name.as_deref(), Some("small"));
        assert_eq!(s.size, 9);
    }

    #[tokio::test]
    async fn warnings_are_reported() {
        let ctx = ctx();
        let (_, warnings) = snap(open(&ctx, "gbk.sgf", GBK_NO_CA).await);
        assert_eq!(
            warnings,
            [GameWarning::EncodingGuessed {
                encoding: "GBK".into()
            }]
        );
        let (s, warnings) = snap(open(&ctx, "two.sgf", COLLECTION).await);
        assert_eq!(warnings, [GameWarning::ExtraGames { count: 1 }]);
        assert_eq!(s.info.game_name.as_deref(), Some("first"));
        let Ok(Response::GameExport {
            text: Some(text), ..
        }) = handle(
            &ctx,
            Request::GameExport {
                options: Default::default(),
            },
        )
        .await
        else {
            panic!("expected an export");
        };
        assert_eq!(parse_sgf(&text).unwrap().games.len(), 2, "{text}");

        let (_, warnings) = snap(open(&ctx, "cut.sgf", b"(;GM[1]SZ[19]KM[x];B[pd];W[dd]").await);
        assert_eq!(
            warnings,
            [GameWarning::Truncated, GameWarning::KomiUnreadable]
        );
        let (_, warnings) = snap(open(&ctx, "bad.sgf", b"(;GM[1]SZ[19];B[pd];W[pd])").await);
        assert_eq!(warnings, [GameWarning::IllegalMoves]);
        // The last open's warnings come with a fresh snapshot, for a client that reloads.
        let (_, warnings) = snap(handle(&ctx, Request::GameSnapshot).await);
        assert_eq!(warnings, [GameWarning::IllegalMoves]);
        let (_, warnings) = snap(
            handle(
                &ctx,
                Request::GameNavigate {
                    to: NavTarget::Next,
                },
            )
            .await,
        );
        assert!(warnings.is_empty());
    }

    #[tokio::test]
    async fn snapshot_events() {
        let mut ctx = ctx();
        let recorded = Arc::new(Recorded::default());
        ctx.events = recorded.clone();
        open(&ctx, "small.sgf", SMALL.as_bytes()).await.unwrap();
        navigate(&ctx, NavTarget::Next).await;
        // No change: already at the start after `first`, so `previous` changes nothing.
        navigate(&ctx, NavTarget::First).await;
        navigate(&ctx, NavTarget::Previous).await;
        handle(
            &ctx,
            Request::GameEdit {
                edit: SessionEdit::SetRules {
                    rules: Some(AnalysisRules::Chinese),
                },
            },
        )
        .await
        .unwrap();
        handle(
            &ctx,
            Request::GameNew {
                size: 9,
                expected_revision: None,
            },
        )
        .await
        .unwrap();
        handle(&ctx, Request::GameSnapshot).await.unwrap();
        let revisions = game_events(&ctx, &recorded);
        assert_eq!(revisions.len(), 5, "{revisions:?}");
        assert!(revisions.windows(2).all(|w| w[0] < w[1]), "{revisions:?}");
        let s = snap(handle(&ctx, Request::GameSnapshot).await).0;
        assert_eq!(s.revision, *revisions.last().unwrap());
    }

    /// Records, for each snapshot event, the position the engine was on as it went out.
    struct EngineAtSnapshot {
        engine: Engine,
        seen: std::sync::Mutex<Vec<(Option<aji_core::PositionKey>, Option<aji_core::PositionKey>)>>,
    }

    impl EventSink for EngineAtSnapshot {
        fn emit(&self, event: AppEvent) {
            if let AppEvent::GameSnapshot { snapshot } = event {
                let engine = self.engine.status().position;
                self.seen
                    .lock()
                    .unwrap()
                    .push((snapshot.position_key, engine));
            }
        }
    }

    #[tokio::test]
    async fn the_interface_hears_of_a_position_before_the_engine_takes_it() {
        // The engine answers a position it has analysed with the cached analysis at once; the
        // interface drops analysis for a position it has not been told of yet.
        let mut ctx = ctx();
        let watcher = Arc::new(EngineAtSnapshot {
            engine: ctx.engine.clone(),
            seen: Default::default(),
        });
        ctx.events = watcher.clone();
        open(&ctx, "small.sgf", SMALL.as_bytes()).await.unwrap();
        let first = navigate(&ctx, NavTarget::Next).await.position_key;
        navigate(&ctx, NavTarget::Previous).await;
        let seen = watcher.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 3, "{seen:?}");
        // The two moves along the line; the open may land on the position the engine starts on.
        for (shown, engine) in &seen[1..] {
            assert_ne!(
                shown, engine,
                "the engine was already on {shown:?}: {seen:?}"
            );
        }
        assert_eq!(seen[1].0, first);
        assert_eq!(ctx.engine.status().position, seen[2].0);
    }

    #[tokio::test]
    async fn preview_changes_nothing() {
        let ctx = ctx();
        open(&ctx, "small.sgf", SMALL.as_bytes()).await.unwrap();
        let before = snap(handle(&ctx, Request::GameSnapshot).await).0;
        let engine_before = ctx.engine.status().position;
        let moves = vec![Move::Play(Point { x: 0, y: 0 }), Move::Pass];
        let Ok(Response::GamePreview { preview }) =
            handle(&ctx, Request::GamePreview { moves }).await
        else {
            panic!("expected a preview");
        };
        assert_eq!(preview.stones.len(), 81);
        assert_eq!(preview.stones[0], Some(aji_core::Color::Black));
        assert_eq!(preview.illegal_at, None);
        assert_eq!(snap(handle(&ctx, Request::GameSnapshot).await).0, before);
        assert_eq!(ctx.engine.status().position, engine_before);
    }

    #[test]
    fn game_request_json_shapes() {
        use serde_json::json;
        for (value, request) in [
            (
                json!({"type": "gameNew", "size": 9}),
                Request::GameNew {
                    size: 9,
                    expected_revision: None,
                },
            ),
            (
                json!({"type": "gameNavigate", "to": "previous"}),
                Request::GameNavigate {
                    to: NavTarget::Previous,
                },
            ),
            (
                json!({"type": "gameNavigate", "to": {"move": 12}}),
                Request::GameNavigate {
                    to: NavTarget::Move(12),
                },
            ),
            (
                json!({"type":"gameEdit","edit":{"kind":"setRules","rules":null}}),
                Request::GameEdit {
                    edit: SessionEdit::SetRules { rules: None },
                },
            ),
            (
                json!({"type":"gameEdit","edit":{"kind":"setRules","rules":{"kind":"custom","komi":7,"scoring":"area"}}}),
                Request::GameEdit {
                    edit: SessionEdit::SetRules {
                        rules: Some(AnalysisRules::Custom {
                            details: None,
                            komi: Komi::new(7.0).unwrap(),
                            scoring: Scoring::Area,
                        }),
                    },
                },
            ),
            (
                json!({"type": "gamePreview", "moves": [{"type": "pass"}]}),
                Request::GamePreview {
                    moves: vec![Move::Pass],
                },
            ),
        ] {
            assert_eq!(serde_json::from_value::<Request>(value).unwrap(), request);
        }
        let warning = serde_json::to_value(GameWarning::ExtraGames { count: 2 }).unwrap();
        assert_eq!(warning, json!({"code": "extraGames", "count": 2}));
        let error = serde_json::to_value(ProtocolError {
            code: ErrorCode::SgfUnsupportedSize,
            message: "19x13".into(),
            detail: Some("19x13".into()),
        })
        .unwrap();
        assert_eq!(
            error,
            json!({"code": "sgfUnsupportedSize", "message": "19x13", "detail": "19x13"})
        );
    }

    // ------------------------------------------------------------ P2 M2: jobs and the trend

    use aji_core::PositionKey;
    use aji_engine::{JobRun, JobStatus, Row};

    use crate::job::{JobOptions, JobProgress, JobState};
    use crate::protocol::{CacheScope, ScoreMode, TrendNodeUpdate};

    const NINE: &str = "(;GM[1]FF[4]SZ[9]KM[7.5]RU[Chinese];B[cc];W[gg];B[cg];W[gc])";

    fn kept(key: PositionKey, winrate: f64, ownership: Option<Vec<i8>>) -> Row {
        Row {
            update: aji_engine::AnalysisUpdate {
                position: key,
                board_size: 9,
                root_visits: 600,
                winrate,
                score_lead: 0.0,
                is_final: true,
                candidates: Vec::new(),
                previous_visits: 0,
                ownership,
                next: None,
            },
            imported: true,
            katago_version: "test".into(),
        }
    }

    fn trend_stats(winrate: f64) -> aji_engine::TrendStats {
        aji_engine::TrendStats {
            winrate,
            score_lead: 0.0,
            visits: 600,
        }
    }

    /// A context on `NINE`, recording events.
    async fn nine(dir: &Path) -> (AppContext, Arc<Recorded>) {
        let mut ctx = ctx_in(dir, None);
        let recorded = Arc::new(Recorded::default());
        ctx.events = recorded.clone();
        open(&ctx, "nine.sgf", NINE.as_bytes()).await.unwrap();
        (ctx, recorded)
    }

    async fn line_keys(ctx: &AppContext) -> Vec<PositionKey> {
        let session = ctx.game.lock().await;
        session.line().iter().map(|n| n.key.unwrap()).collect()
    }

    fn progress_events(recorded: &Recorded) -> Vec<JobProgress> {
        recorded
            .0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                AppEvent::JobProgress { progress } => Some(progress.clone()),
                _ => None,
            })
            .collect()
    }

    fn trend_node_events(recorded: &Recorded) -> Vec<(u64, Vec<TrendNodeUpdate>)> {
        recorded
            .0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                AppEvent::TrendNodes { revision, nodes } => Some((*revision, nodes.clone())),
                _ => None,
            })
            .collect()
    }

    /// Starts a job in the service's flow alone: the test engine has no KataGo to run it.
    async fn started(ctx: &AppContext) -> u64 {
        let session = ctx.game.lock().await;
        let plan = ctx.follow.lock().unwrap().flow.start(
            session.job_nodes(crate::job::JobScope::Line),
            session.position().map(|p| p.key()),
            JobOptions::default(),
        );
        plan.id
    }

    fn status(id: u64, run: JobRun, done: u32, total: u32) -> JobStatus {
        JobStatus {
            id,
            run,
            done,
            total,
            skipped: 0,
            working: None,
            queued: Vec::new(),
        }
    }

    #[tokio::test]
    async fn trend_follows_the_new_line_after_entering_a_variation() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, recorded) = nine(dir.path()).await;
        open(&ctx, "fork.sgf", b"(;SZ[9];B[aa](;W[bb];B[cc])(;W[dd]))")
            .await
            .unwrap();
        let old = line_keys(&ctx).await;
        let switched = navigate(&ctx, NavTarget::Node(4)).await;
        let key = switched.position_key.unwrap();
        assert!(follow::stored(&ctx, key, trend_stats(0.7)));
        assert!(follow::stored(&ctx, old[1], trend_stats(0.5)));
        assert!(!follow::stored(&ctx, old[2], trend_stats(0.1)));
        follow::flush(&ctx).await;
        let (revision, changed) = trend_node_events(&recorded).pop().unwrap();
        assert_eq!(revision, switched.line_revision);
        assert!((changed.last().unwrap().loss.unwrap().winrate.abs() - 20.0).abs() < 0.001);
        let events = recorded.0.lock().unwrap();
        let nodes = events
            .iter()
            .rev()
            .find_map(|e| match e {
                AppEvent::GameTrend { nodes, .. } => Some(nodes),
                _ => None,
            })
            .unwrap();
        assert_eq!(serde_json::to_value(nodes).unwrap()[2]["node"], 4);
        assert_eq!(
            serde_json::to_value(nodes).unwrap()[2]["key"],
            key.to_string()
        );
    }

    #[tokio::test]
    async fn streamed_result_during_line_rebuild_reaches_the_new_line() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, recorded) = nine(dir.path()).await;
        open(&ctx, "fork.sgf", b"(;SZ[9];B[aa](;W[bb])(;W[dd]))")
            .await
            .unwrap();
        let mut session = ctx.game.lock().await;
        assert!(session.navigate(NavTarget::Node(3)));
        let key = session.position().unwrap().key();
        ctx.engine.import(vec![kept(key, 0.7, None)]).await;
        let (send, recv) = tokio::sync::mpsc::unbounded_channel();
        send.send(aji_engine::EngineEvent::Stored {
            key,
            stats: trend_stats(0.7),
        })
        .unwrap();
        drop(send);
        let mut receiver = Box::pin(follow::follow_engine(ctx.clone(), recv));
        // Poll the real event handler while the session is switching lines.
        let finished = tokio::time::timeout(std::time::Duration::from_millis(1), &mut receiver)
            .await
            .is_ok();
        let revision = session.line_revision;
        push_trend(&ctx, &session, TrendChange::LineChanged).await;
        drop(session);
        if !finished {
            receiver.await;
        }
        follow::flush(&ctx).await;
        let (at, updates) = trend_node_events(&recorded).pop().unwrap();
        assert_eq!(at, revision);
        assert_eq!(updates.last().unwrap().stats, Some(trend_stats(0.7)));
    }

    #[tokio::test]
    async fn delayed_stored_events_do_not_restore_cleared_stats_or_losses() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ctx, recorded) = nine(dir.path()).await;
        let keys = line_keys(&ctx).await;
        let (send, mut recv) = tokio::sync::mpsc::unbounded_channel();
        let position = ctx.game.lock().await.position().unwrap();
        ctx.engine = Engine::spawn(
            None,
            position,
            aji_engine::EngineOptions::default(),
            forward_engine_events(ctx.events.clone(), send),
        );
        ctx.engine
            .import(vec![kept(keys[0], 0.5, None), kept(keys[1], 0.7, None)])
            .await;
        recv.close();
        assert_eq!(recv.len(), 2);

        // The engine's two stored notifications are already queued when the clear runs.
        handle(
            &ctx,
            Request::CacheClear {
                scope: CacheScope::Game,
            },
        )
        .await
        .unwrap();
        assert_eq!(ctx.engine.summaries(keys[..2].to_vec()).await, [None, None]);
        follow::follow_engine(ctx.clone(), recv).await;
        follow::flush(&ctx).await;
        assert!(
            trend_node_events(&recorded)
                .iter()
                .flat_map(|(_, nodes)| nodes)
                .all(|node| node.stats.is_none() && node.loss.is_none())
        );
    }

    #[tokio::test]
    async fn private_trend_read_preserves_other_clients_pending_updates() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, recorded) = nine(dir.path()).await;
        let key = line_keys(&ctx).await[1];
        ctx.engine.import(vec![kept(key, 0.7, None)]).await;
        assert!(follow::stored(&ctx, key, trend_stats(0.7)));
        let Ok(Response::Trend { revision, nodes }) = handle(&ctx, Request::GameTrend).await else {
            panic!("expected trend")
        };
        assert_eq!(nodes[1].stats, Some(trend_stats(0.7)));
        follow::flush(&ctx).await;
        assert!(trend_node_events(&recorded).iter().any(|(at, nodes)| {
            *at == revision
                && nodes
                    .iter()
                    .any(|node| node.line_index == 1 && node.stats == Some(trend_stats(0.7)))
        }));
    }

    #[tokio::test]
    async fn trend_reason_distinguishes_navigation_from_resets() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, recorded) = nine(dir.path()).await;
        open(&ctx, "branches.sgf", b"(;SZ[9](;B[aa])(;B[bb]))")
            .await
            .unwrap();
        navigate(&ctx, NavTarget::Node(2)).await;
        handle(
            &ctx,
            Request::GameEdit {
                edit: SessionEdit::SetRules {
                    rules: Some(AnalysisRules::JapaneseKorean),
                },
            },
        )
        .await
        .unwrap();
        handle(
            &ctx,
            Request::CacheClear {
                scope: CacheScope::All,
            },
        )
        .await
        .unwrap();
        handle(
            &ctx,
            Request::GameNew {
                size: 9,
                expected_revision: None,
            },
        )
        .await
        .unwrap();
        let reasons: Vec<_> = recorded
            .0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|event| {
                let value = serde_json::to_value(event).unwrap();
                (value["type"] == "gameTrend").then(|| value["reason"].clone())
            })
            .collect();
        assert_eq!(
            reasons,
            ["reset", "reset", "lineChanged", "reset", "reset", "reset"]
        );
    }

    #[tokio::test]
    async fn edits_do_not_stop_the_job_but_rules_do() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, _) = nine(dir.path()).await;
        let id = started(&ctx).await;
        let original = line_keys(&ctx).await;
        for edit in [
            SessionEdit::DeleteFrom { node: 2 },
            SessionEdit::Play { mv: Move::Pass },
        ] {
            handle(&ctx, Request::GameEdit { edit }).await.unwrap();
            let follow = follow::lock(&ctx);
            assert_eq!(follow.flow.plan_id(), Some(id));
            assert_eq!(
                follow
                    .flow
                    .line()
                    .unwrap()
                    .iter()
                    .filter_map(|n| n.key)
                    .collect::<Vec<_>>(),
                original
            );
        }
        handle(
            &ctx,
            Request::GameEdit {
                edit: SessionEdit::SetRules {
                    rules: Some(AnalysisRules::JapaneseKorean),
                },
            },
        )
        .await
        .unwrap();
        assert!(!follow::lock(&ctx).flow.is_running());
    }

    #[tokio::test]
    async fn a_rules_change_wins_over_a_finishing_pass() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, recorded) = nine(dir.path()).await;
        let id = started(&ctx).await;
        let mut session = ctx.game.lock().await;
        session
            .edit(SessionEdit::SetRules {
                rules: Some(AnalysisRules::JapaneseKorean),
            })
            .unwrap();
        let mut finishing = Box::pin(follow::on_job(&ctx, status(id, JobRun::Done, 5, 5)));
        // Deliver the final status in the interval between applying the edit and stopping its job.
        let finished = tokio::time::timeout(std::time::Duration::from_millis(10), &mut finishing)
            .await
            .is_ok();
        follow::stop_job(&ctx).await;
        drop(session);
        if !finished {
            finishing.await;
        }
        let states: Vec<_> = progress_events(&recorded)
            .into_iter()
            .map(|progress| progress.state)
            .collect();
        assert_eq!(states, [JobState::Stopped]);
    }

    #[tokio::test]
    async fn long_line_service_open_keeps_trend_and_boards_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx_in(dir.path(), None);
        // A real 20 MiB record with a long selected line at the root and 500 variations.
        let mut sgf = String::from("(;SZ[19]");
        let comment = "x".repeat(2080);
        for _ in 0..5000 {
            for color in ["B", "W"] {
                sgf.push(';');
                sgf.push_str(color);
                sgf.push_str("[]C[");
                sgf.push_str(&comment);
                sgf.push(']');
            }
        }
        sgf.push_str(&"(;B[aa])".repeat(499));
        sgf.push_str("(;B[bb]C[");
        sgf.extend(std::iter::repeat_n(
            'y',
            crate::game::MAX_SGF_BYTES - sgf.len() - 3,
        ));
        sgf.push_str("]))");
        assert_eq!(sgf.len(), 20 * 1024 * 1024);
        let reply = open(&ctx, "long.sgf", sgf.as_bytes()).await.unwrap();
        assert!(matches!(reply, Response::Game { snapshot, .. } if snapshot.at_start));
        assert_eq!(follow::trend_length(&ctx), 10_002);
        assert!(ctx.game.lock().await.cached_states() <= 1 + 4096);
    }

    #[tokio::test]
    async fn job_start_without_an_engine_is_refused_and_leaves_no_job() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, _) = nine(dir.path()).await;
        let error = handle(
            &ctx,
            Request::JobStart {
                options: JobOptions::default(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::EngineNotConfigured);
        assert!(!ctx.follow.lock().unwrap().flow.is_running());
    }

    #[tokio::test]
    async fn job_start_runs_first_then_boost_then_done() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, recorded) = nine(dir.path()).await;
        let keys = line_keys(&ctx).await;
        ctx.engine
            .import(keys.iter().map(|&k| kept(k, 0.5, None)).collect())
            .await;
        let id = started(&ctx).await;
        // Another job's status changes nothing.
        follow::on_job(&ctx, status(id + 9, JobRun::Done, 5, 5)).await;
        assert!(ctx.follow.lock().unwrap().flow.is_running());
        follow::on_job(&ctx, status(id, JobRun::Done, 5, 5)).await;
        // No swing: no boost pass.
        let last = progress_events(&recorded).pop().unwrap();
        assert_eq!((last.state, last.done, last.total), (JobState::Done, 5, 5));
        assert!(!ctx.follow.lock().unwrap().flow.is_running());
    }

    #[tokio::test]
    async fn a_big_swing_plans_a_boost_pass() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, recorded) = nine(dir.path()).await;
        let keys = line_keys(&ctx).await;
        let winrates = [0.5, 0.5, 0.7, 0.7, 0.7];
        ctx.engine
            .import(
                keys.iter()
                    .zip(winrates)
                    .map(|(&k, w)| kept(k, w, None))
                    .collect(),
            )
            .await;
        let id = started(&ctx).await;
        follow::on_job(&ctx, status(id, JobRun::Done, 5, 5)).await;
        // The boost pass has nodes 1 and 2; the test engine cannot run it, so the job stops.
        let last = progress_events(&recorded).pop().unwrap();
        assert_eq!(
            (last.state, last.done, last.boost_total),
            (JobState::Stopped, 5, 2)
        );
        assert!(!ctx.follow.lock().unwrap().flow.is_running());
    }

    #[tokio::test]
    async fn each_stop_event_stops_the_job() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, recorded) = nine(dir.path()).await;
        let stoppers = [
            Request::JobStop,
            Request::GameNew {
                size: 9,
                expected_revision: None,
            },
            Request::GameOpen {
                expected_revision: None,
                at_end: false,
                name: "nine.sgf".into(),
                bytes: b64(NINE.as_bytes()),
            },
            Request::GameEdit {
                edit: SessionEdit::SetRules {
                    rules: Some(AnalysisRules::JapaneseKorean),
                },
            },
            Request::CacheClear {
                scope: CacheScope::Game,
            },
            Request::CacheClear {
                scope: CacheScope::All,
            },
        ];
        for request in stoppers {
            started(&ctx).await;
            let before = progress_events(&recorded).len();
            handle(&ctx, request.clone()).await.unwrap();
            assert!(!ctx.follow.lock().unwrap().flow.is_running(), "{request:?}");
            let events = progress_events(&recorded);
            assert_eq!(events.len(), before + 1, "{request:?}");
            assert_eq!(events.last().unwrap().state, JobState::Stopped);
        }
        // Clearing the current position keeps the job.
        started(&ctx).await;
        handle(
            &ctx,
            Request::CacheClear {
                scope: CacheScope::Position,
            },
        )
        .await
        .unwrap();
        assert!(ctx.follow.lock().unwrap().flow.is_running());
        // The engine stopping it (its files changed).
        let id = started(&ctx).await;
        follow::on_job(&ctx, status(id, JobRun::Stopped, 2, 5)).await;
        assert!(!ctx.follow.lock().unwrap().flow.is_running());
        assert_eq!(
            progress_events(&recorded).last().unwrap().state,
            JobState::Stopped
        );
    }

    #[tokio::test]
    async fn trend_nodes_carry_losses_and_the_revision() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, recorded) = nine(dir.path()).await;
        let Ok(Response::Trend { revision, nodes }) = handle(&ctx, Request::GameTrend).await else {
            panic!()
        };
        assert!(nodes.iter().all(|n| n.loss.is_none()));
        let keys = line_keys(&ctx).await;
        assert!(follow::stored(&ctx, keys[1], trend_stats(0.5)));
        assert!(follow::stored(&ctx, keys[2], trend_stats(0.62)));
        assert!(!follow::stored(&ctx, PositionKey(7), trend_stats(0.5)));
        follow::flush(&ctx).await;
        let pushed = trend_node_events(&recorded);
        assert_eq!(pushed.len(), 1);
        let (at, nodes) = &pushed[0];
        assert_eq!(*at, revision);
        assert_eq!(
            nodes.iter().map(|n| n.line_index).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(nodes[1].stats, Some(trend_stats(0.62)));
        // White's G3 let Black's win rate rise 12 points.
        assert!((nodes[1].loss.unwrap().winrate - 12.0).abs() < 1e-9);
        assert_eq!(nodes[0].loss, None, "the position before has no result");
        assert_eq!(nodes[2].loss, None, "the position after has no result");
        // Nothing new, nothing pushed.
        follow::flush(&ctx).await;
        assert_eq!(trend_node_events(&recorded).len(), 1);
    }

    #[tokio::test]
    async fn stored_results_reach_the_trend_without_a_refetch() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ctx, recorded) = nine(dir.path()).await;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let position = ctx.game.lock().await.position().unwrap();
        ctx.engine = Engine::spawn(
            None,
            position,
            aji_engine::EngineOptions::default(),
            forward_engine_events(ctx.events.clone(), tx),
        );
        tokio::spawn(follow::follow_engine(ctx.clone(), rx));
        let Ok(Response::Trend { revision, .. }) = handle(&ctx, Request::GameTrend).await else {
            panic!()
        };
        let keys = line_keys(&ctx).await;
        ctx.engine.import(vec![kept(keys[3], 0.4, None)]).await;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while trend_node_events(&recorded).is_empty() {
            assert!(std::time::Instant::now() < deadline, "no trendNodes");
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let (at, nodes) = trend_node_events(&recorded).remove(0);
        assert_eq!(at, revision);
        assert_eq!(nodes[0].line_index, 3);
        assert_eq!(nodes[0].stats.map(|s| s.winrate), Some(0.4));
    }

    #[tokio::test]
    async fn game_score_estimate_and_final() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, _) = nine(dir.path()).await;
        handle(
            &ctx,
            Request::GameNavigate {
                to: NavTarget::Last,
            },
        )
        .await
        .unwrap();
        let estimate = Request::GameScore {
            mode: ScoreMode::Estimate,
        };
        let error = handle(&ctx, estimate.clone()).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::ScoreUnavailable);
        // Black owns the whole board: White's two stones are dead.
        let key = *line_keys(&ctx).await.last().unwrap();
        ctx.engine
            .import(vec![kept(key, 0.9, Some(vec![100; 81]))])
            .await;
        let Ok(Response::Score(view)) = handle(&ctx, estimate).await else {
            panic!()
        };
        assert_eq!(view.suggested_dead.len(), 2);
        assert_eq!(view.score.black.total, 81.0);
        // Final with both White stones marked dead: the board is Black's.
        let Ok(Response::Score(view)) = handle(
            &ctx,
            Request::GameScore {
                mode: ScoreMode::Final {
                    dead: vec![Point { x: 6, y: 2 }, Point { x: 6, y: 6 }],
                },
            },
        )
        .await
        else {
            panic!()
        };
        assert_eq!(view.score.white.stones, 0);
        assert_eq!(view.score.black.dead, 2);
        assert_eq!(view.score.black.total, 81.0);
        assert_eq!(view.suggested_dead.len(), 2);
        assert!(!view.score.open_by_ownership);
        // With White's stones left alive the board's one region touches both colours: the
        // position's ownership gives it to Black, and the score says the game was open.
        let Ok(Response::Score(view)) = handle(
            &ctx,
            Request::GameScore {
                mode: ScoreMode::Final { dead: Vec::new() },
            },
        )
        .await
        else {
            panic!()
        };
        assert_eq!(view.score.white.stones, 2);
        assert_eq!(view.score.black.stones + view.score.black.territory, 79);
        assert!(view.score.open_by_ownership);
    }

    #[tokio::test]
    async fn clear_game_clears_every_node() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, recorded) = nine(dir.path()).await;
        open(&ctx, "branches.sgf", b"(;SZ[9](;B[bb])(;B[dd]))")
            .await
            .unwrap();
        let mut keys = line_keys(&ctx).await;
        keys.push(
            navigate(&ctx, NavTarget::Node(2))
                .await
                .position_key
                .unwrap(),
        );
        navigate(&ctx, NavTarget::MainLine).await;
        let elsewhere = PositionKey(0x1234);
        let mut rows: Vec<Row> = keys.iter().map(|&k| kept(k, 0.5, None)).collect();
        rows.push(kept(elsewhere, 0.5, None));
        ctx.engine.import(rows).await;
        handle(
            &ctx,
            Request::CacheClear {
                scope: CacheScope::Game,
            },
        )
        .await
        .unwrap();
        let mut asked = keys.clone();
        asked.push(elsewhere);
        let left = ctx.engine.summaries(asked).await;
        assert!(left[..keys.len()].iter().all(Option::is_none));
        assert!(left[keys.len()].is_some());
        let events = recorded.0.lock().unwrap();
        assert!(matches!(events.last(), Some(AppEvent::CacheStatus { .. })));
        assert!(events.iter().any(
            |e| matches!(e, AppEvent::GameTrend { nodes, .. } if nodes.iter().all(|n| n.stats.is_none()))
        ));
    }

    #[tokio::test]
    async fn cache_stats_without_a_store_is_an_empty_memory_cache() {
        let Ok(Response::CacheStats(stats)) = handle(&ctx(), Request::CacheStats).await else {
            panic!()
        };
        assert!(!stats.persistent);
    }

    // ------------------------------------------------------------ P2 M2: LizzieYzy analysis

    const LIZZIE: &[u8] = include_bytes!("../../crates/aji-core/tests/fixtures/sgf/lizzie.sgf");

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[tokio::test]
    async fn opening_the_lizzie_fixture_imports_its_rows_as_black_view() {
        let ctx = ctx();
        open(&ctx, "lizzie.sgf", LIZZIE).await.unwrap();
        let Ok(Response::Trend { nodes, .. }) = handle(&ctx, Request::GameTrend).await else {
            panic!()
        };
        let stats: Vec<_> = nodes.iter().map(|n| n.stats).collect();
        // Root (LZOP, Black to move): 100 − 48.6 is Black's 51.4%; the lead is Black's.
        let root = stats[0].unwrap();
        assert!(close(root.winrate, 0.514) && close(root.score_lead, 0.4));
        assert_eq!(root.visits, 850);
        // After B Q16 White is to move: White's 48.7% is Black's 51.3%; White's −0.5 is +0.5.
        let one = stats[1].unwrap();
        assert!(close(one.winrate, 0.513) && close(one.score_lead, 0.5));
        assert_eq!(one.visits, 1300);
        let two = stats[2].unwrap();
        assert!(close(two.winrate, 0.516) && two.visits == 13_000);
        assert_eq!(stats[3], None, "a node without analysis");
        assert_eq!(stats[4].unwrap().visits, 12_500_000);

        let keys = line_keys(&ctx).await;
        let updates = ctx.engine.updates(keys.clone()).await;
        let root = updates[0].as_ref().unwrap();
        assert_eq!(root.candidates[0].mv, Move::Play(Point { x: 15, y: 3 }));
        assert!(close(root.candidates[0].winrate, 0.514));
        assert_eq!(root.candidates[0].pv.len(), 3);
        let one = updates[1].as_ref().unwrap();
        assert_eq!(one.candidates[0].mv, Move::Play(Point { x: 3, y: 15 }));
        assert!(close(one.candidates[0].winrate, 0.513));
        assert!(close(one.candidates[0].score_lead, 0.5));
        // Black is to move after W D16, so the ownership is Black's as written.
        let own = updates[2].as_ref().unwrap().ownership.as_ref().unwrap();
        assert_eq!(own.len(), 361);
        assert_eq!(own[0], aji_engine::quantise_ownership(0.9));
        assert_eq!(own[3 * 19 + 3], aji_engine::quantise_ownership(-0.95));
    }

    #[tokio::test]
    async fn analyse_on_open_starts_a_job_with_the_saved_options() {
        let dir = tempfile::tempdir().unwrap();
        let mut ctx = ctx_in(dir.path(), None);
        // KataGo is missing, but the engine has files, so it takes the job.
        let position = ctx.game.lock().await.position().unwrap();
        ctx.engine = Engine::spawn(
            Some(EngineFiles {
                katago: dir.path().join("no-katago"),
                model: dir.path().join("no-model"),
                config: dir.path().join("no-config"),
                working_dir: dir.path().to_path_buf(),
                path_prepend: Vec::new(),
            }),
            position,
            aji_engine::EngineOptions::default(),
            |_| {},
        );
        let options = JobOptions {
            scope: crate::job::JobScope::AllBranches,
            side: crate::job::JobSide::Black,
            visits: 200,
            ..JobOptions::default()
        };
        open(&ctx, "nine.sgf", NINE.as_bytes()).await.unwrap();
        assert!(
            !ctx.follow.lock().unwrap().flow.is_running(),
            "off by default"
        );
        let settings = UiSettings {
            analyse_on_open: true,
            job_options: options,
            ..UiSettings::default()
        };
        handle(&ctx, Request::SettingsSet { settings })
            .await
            .unwrap();
        open(&ctx, "nine.sgf", NINE.as_bytes()).await.unwrap();
        assert_eq!(follow::lock(&ctx).flow.options(), Some(options));
        open(&ctx, "branches.sgf", b"(;SZ[9](;B[aa])(;B[bb]))")
            .await
            .unwrap();
        let ids: Vec<_> = follow::lock(&ctx)
            .flow
            .line()
            .unwrap()
            .iter()
            .map(|node| node.node)
            .collect();
        assert_eq!(ids, [0, 1, 2]);
        ctx.engine.shutdown().await;
    }

    /// `NINE` with a kept result at every node.
    async fn nine_analysed(dir: &Path) -> (AppContext, Vec<PositionKey>) {
        let (ctx, _) = nine(dir).await;
        let keys = line_keys(&ctx).await;
        let rows = keys
            .iter()
            .enumerate()
            .map(|(i, &k)| {
                let mut row = kept(k, 0.4 + 0.05 * i as f64, Some(vec![-64; 81]));
                row.update.score_lead = -1.5 + i as f64;
                row.update.candidates = vec![aji_engine::Candidate {
                    mv: Move::Play(Point { x: 4, y: 4 }),
                    order: 0,
                    visits: 400,
                    winrate: 0.45,
                    score_lead: -0.5,
                    prior: 0.25,
                    pv: vec![Move::Play(Point { x: 4, y: 4 }), Move::Pass],
                }];
                row
            })
            .collect();
        ctx.engine.import(rows).await;
        (ctx, keys)
    }

    async fn export_text(ctx: &AppContext) -> String {
        let Ok(Response::GameExport {
            text: Some(text), ..
        }) = handle(
            ctx,
            Request::GameExport {
                options: Default::default(),
            },
        )
        .await
        else {
            panic!()
        };
        text
    }

    async fn save_analysis(ctx: &AppContext, on: bool) {
        let settings = UiSettings {
            save_analysis: on,
            ..UiSettings::default()
        };
        handle(ctx, Request::SettingsSet { settings })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn export_writes_lz_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, _) = nine_analysed(dir.path()).await;
        let text = export_text(&ctx).await;
        assert!(!text.contains("LZ"), "{text}");
        save_analysis(&ctx, true).await;
        let text = export_text(&ctx).await;
        assert_eq!(text.matches("LZOP[KataGo ").count(), 1, "{text}");
        assert_eq!(text.matches("LZ[KataGo ").count(), 4, "{text}");
        assert!(text.contains(" ownership "), "{text}");
    }

    #[tokio::test]
    async fn export_then_open_round_trips_the_analysis() {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, keys) = nine_analysed(dir.path()).await;
        save_analysis(&ctx, true).await;
        let text = export_text(&ctx).await;
        let before = ctx.engine.updates(keys.clone()).await;

        let again = ctx_in(&dir.path().join("again"), None);
        open(&again, "nine.sgf", text.as_bytes()).await.unwrap();
        let after = again.engine.updates(keys).await;
        for (b, a) in before.iter().zip(&after) {
            let (b, a) = (b.as_ref().unwrap(), a.as_ref().unwrap());
            assert!(
                (a.winrate - b.winrate).abs() < 1e-3,
                "{} {}",
                a.winrate,
                b.winrate
            );
            assert!((a.score_lead - b.score_lead).abs() < 0.05);
            assert_eq!(a.root_visits, b.root_visits);
            assert_eq!(a.candidates.len(), 1);
            assert_eq!(a.candidates[0].mv, b.candidates[0].mv);
            assert_eq!(a.candidates[0].pv, b.candidates[0].pv);
            assert!((a.candidates[0].winrate - b.candidates[0].winrate).abs() < 1e-4);
            assert!((a.candidates[0].prior - b.candidates[0].prior).abs() < 1e-4);
            let (ao, bo) = (a.ownership.as_ref().unwrap(), b.ownership.as_ref().unwrap());
            assert!(ao.iter().zip(bo).all(|(x, y)| (x - y).abs() <= 1));
        }
    }

    // ------------------------------------------------------------ P2 M4: profiles and console

    /// A record with two sets of one engine, the first current, saved under `dir`'s data
    /// folder.
    fn two_profiles(dir: &Path) -> InstallRoot {
        let root = InstallRoot::new(dir.join("data"));
        let mut installed = installed_with_an_active_set(&root);
        installed.networks.insert(
            "other".into(),
            InstalledNetwork {
                file: "other.bin.gz".into(),
                name: "other".into(),
                imported: false,
            },
        );
        installed.put_set(EngineSet {
            network: "other".into(),
            config: "configs/eng/other.cfg".into(),
            ..installed.sets[0].clone()
        });
        save_installed(&root.record_file(), &installed).unwrap();
        root
    }

    fn code_and_detail(result: Result<Response, ProtocolError>) -> (ErrorCode, Option<String>) {
        let error = result.unwrap_err();
        (error.code, error.detail)
    }

    #[tokio::test]
    async fn switching_profiles_resets_the_trend() {
        let dir = tempfile::tempdir().unwrap();
        let root = two_profiles(dir.path());
        let mut ctx = ctx_in(dir.path(), None);
        let recorded = Arc::new(Recorded::default());
        ctx.events = recorded.clone();
        let Ok(Response::EngineProfiles {
            profiles,
            dev_override,
        }) = handle(&ctx, Request::EngineProfiles).await
        else {
            panic!("no profile list");
        };
        assert!(!dev_override);
        assert_eq!(
            profiles
                .iter()
                .map(|p| (p.id.as_str(), p.current))
                .collect::<Vec<_>>(),
            [("eng/net", true), ("eng/other", false)]
        );

        assert_eq!(
            handle(
                &ctx,
                Request::EngineProfileSwitch {
                    id: "eng/other".into()
                }
            )
            .await,
            Ok(Response::Ok)
        );
        assert_eq!(
            load_installed(&root.record_file()).current_key(),
            Some(ProfileKey::Set {
                engine: "eng".into(),
                network: "other".into()
            })
        );
        let events = recorded.0.lock().unwrap().clone();
        assert!(
            events.iter().any(|e| matches!(
                e,
                AppEvent::GameTrend {
                    reason: TrendChange::Reset,
                    ..
                }
            )),
            "{events:?}"
        );
        assert_eq!(
            code_and_detail(handle(&ctx, Request::EngineProfileSwitch { id: "nope".into() }).await)
                .0,
            ErrorCode::EngineNoSuchProfile
        );
        assert_eq!(
            code_and_detail(
                handle(
                    &ctx,
                    Request::EngineProfileRemove {
                        id: "eng/other".into()
                    }
                )
                .await
            )
            .0,
            ErrorCode::EngineProfileCurrent
        );
        assert_eq!(
            handle(
                &ctx,
                Request::EngineProfileRename {
                    id: "eng/net".into(),
                    name: "主力".into()
                }
            )
            .await,
            Ok(Response::Ok)
        );
    }

    #[tokio::test]
    async fn switching_to_the_current_profile_does_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let root = two_profiles(dir.path());
        let mut ctx = ctx_in(dir.path(), None);
        let recorded = Arc::new(Recorded::default());
        ctx.events = recorded.clone();
        let before = std::fs::read(root.record_file()).unwrap();
        assert_eq!(
            handle(
                &ctx,
                Request::EngineProfileSwitch {
                    id: "eng/net".into()
                }
            )
            .await,
            Ok(Response::Ok)
        );
        assert_eq!(std::fs::read(root.record_file()).unwrap(), before);
        let events = recorded.0.lock().unwrap().clone();
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, AppEvent::GameTrend { .. })),
            "{events:?}"
        );
    }

    #[tokio::test]
    async fn the_dev_engine_locks_the_profiles() {
        let dir = tempfile::tempdir().unwrap();
        two_profiles(dir.path());
        let ctx = ctx_in(dir.path(), None);
        std::fs::create_dir_all(ctx.settings_path.parent().unwrap()).unwrap();
        std::fs::write(
            &ctx.settings_path,
            serde_json::json!({
                "devEngine": {
                    "katago": dir.path().join("k").to_string_lossy(),
                    "model": dir.path().join("m.bin.gz").to_string_lossy(),
                    "config": dir.path().join("a.cfg").to_string_lossy(),
                }
            })
            .to_string(),
        )
        .unwrap();
        let Ok(Response::EngineProfiles { dev_override, .. }) =
            handle(&ctx, Request::EngineProfiles).await
        else {
            panic!("no profile list");
        };
        assert!(dev_override);
        assert_eq!(
            code_and_detail(
                handle(
                    &ctx,
                    Request::EngineProfileSwitch {
                        id: "eng/other".into()
                    }
                )
                .await
            )
            .0,
            ErrorCode::EngineDevOverride
        );
    }

    #[tokio::test]
    async fn an_own_profile_refusal_names_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx_in(dir.path(), None);
        let missing = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        assert_eq!(
            code_and_detail(
                handle(
                    &ctx,
                    Request::EngineProfileAddOwn {
                        katago: missing("katago"),
                        model: missing("m.bin.gz"),
                        config: missing("a.cfg"),
                        name: None,
                    }
                )
                .await
            ),
            (ErrorCode::EngineOwnFile, Some("katago:missing".into()))
        );
    }

    #[tokio::test]
    async fn pick_file_answers_with_a_path_or_none() {
        let picked = PathBuf::from("/opt/homebrew/bin/katago");
        let picking = ctx_in(Path::new("no-such-aji-folder"), Some(picked.clone()));
        assert_eq!(
            handle(
                &picking,
                Request::SetupPickFile {
                    purpose: PickPurpose::Katago
                }
            )
            .await,
            Ok(Response::SetupPickFile {
                path: Some(picked.to_string_lossy().into_owned())
            })
        );
        assert_eq!(
            handle(
                &ctx(),
                Request::SetupPickFile {
                    purpose: PickPurpose::Config
                }
            )
            .await,
            Ok(Response::SetupPickFile { path: None })
        );
    }

    #[test]
    fn startup_runs_the_current_profile() {
        let base = std::env::temp_dir().join("aji-startup-own");
        let root = InstallRoot::new(base.join("data"));
        let mut installed = installed_with_an_active_set(&root);
        let own = OwnProfile {
            id: "own-1".into(),
            name: "brew".into(),
            katago: base.join("katago"),
            model: base.join("own").join("m.bin.gz"),
            config: base.join("own").join("a.cfg"),
        };
        installed.own.push(own.clone());
        installed.set_current(ProfileKey::Own { id: "own-1".into() });
        assert_eq!(
            startup_files(&Settings::default(), &installed, &root),
            Some(own_files(&own.katago, &own.model, &own.config))
        );
        assert_eq!(
            running_engine(&Settings::default(), &installed),
            Some(RunningEngine {
                backend: None,
                network_name: "m.bin.gz".into(),
                profile: Some("brew".into()),
            })
        );
    }

    #[tokio::test]
    async fn console_queries_and_refusals_cross_the_protocol() {
        let ctx = ctx();
        assert_eq!(
            handle(&ctx, Request::EngineConsoleOpen { open: true }).await,
            Ok(Response::Ok)
        );
        ctx.engine
            .console()
            .push(aji_engine::ConsoleKind::Stderr, "hello".into());
        let Ok(Response::EngineConsoleLines { lines }) =
            handle(&ctx, Request::EngineConsoleLines { after: 0 }).await
        else {
            panic!("no lines");
        };
        assert_eq!(lines.last().unwrap().text, "hello");
        assert_eq!(
            code_and_detail(
                handle(
                    &ctx,
                    Request::EngineConsoleSend {
                        query: r#"{"action":"terminate_all"}"#.into()
                    }
                )
                .await
            ),
            (ErrorCode::EngineConsoleRefused, Some("terminateAll".into()))
        );
        assert_eq!(
            code_and_detail(
                handle(
                    &ctx,
                    Request::EngineConsoleSend {
                        query: r#"{"action":"query_version"}"#.into()
                    }
                )
                .await
            )
            .0,
            ErrorCode::EngineNotRunning
        );
    }
}
