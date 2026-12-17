pub mod follow;
pub mod fox_sync;
pub mod game;
pub mod history;
mod ipc;
pub mod job;
pub mod lizzie;
pub mod platform;
pub mod protocol;
pub mod service;
pub mod settings;
pub mod source_follow;
#[cfg(test)]
mod test_support;
pub mod window;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use aji_core::Position;
use aji_engine::{Engine, EngineEvent, EngineFiles, EngineOptions, Store, identity_for};
use aji_manager::Setup;
use aji_manager::install::{
    DownloadSource, InstallOptions, InstallRoot, Installed, Installer, InstallerParts, JobSnapshot,
    SystemFreeSpace, load_installed,
};
use aji_manager::manifest::{
    BUNDLED, ClientOptions, MANIFEST_BASES, ManifestStore, Platform, http_client, trusted_keys,
};
use tauri::{Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::{mpsc, watch};

use game::GameSession;
pub use ipc::{EVENT_CHANNEL, TauriEventSink};
use platform::DesktopFiles;
use platform::menu::MenuLanguage;
use protocol::{AppEvent, OsKind, PickPurpose};
use service::{AppContext, EventSink, FilePicker};
use settings::{LanguagePreference, Settings};

/// How long exit waits for an install job and KataGo to stop before giving up on them.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

/// The download client's limit for opening a connection. It sets no limit on a whole request:
/// the downloader catches stalls itself, and any fixed limit would cut a large download.
const DOWNLOAD_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Registers the `rpc` command. Generic over the runtime so tests can use Tauri's mock runtime;
/// they `.manage` their own [`AppContext`].
pub fn configure<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder
        .manage(QuitApproved::default())
        .invoke_handler(tauri::generate_handler![
            ipc::rpc,
            platform::files_pick_open,
            platform::files_open_path,
            platform::files_reread,
            platform::files_open_recent,
            platform::files_remember,
            platform::files_recent,
            platform::files_clear_recent,
            platform::files_save,
            platform::confirm_discard,
            app_quit,
            platform::files_save_as,
            platform::files_save_image,
            platform::files_copy_image,
            platform::menu_set_language,
        ])
}

#[derive(Default)]
struct QuitApproved(AtomicBool);

#[tauri::command]
async fn app_quit<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    approved: tauri::State<'_, QuitApproved>,
    ctx: tauri::State<'_, AppContext>,
    expected_revision: u64,
) -> Result<(), protocol::ProtocolError> {
    let session = ctx.game.lock().await;
    service::check_revision(&session, Some(expected_revision))?;
    approved.0.store(true, Ordering::Release);
    app.exit(0);
    Ok(())
}

fn fit_main_window(app: &tauri::App) {
    let Some(main) = app.get_webview_window("main") else {
        return;
    };
    let Ok(Some(monitor)) = main.current_monitor() else {
        return;
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area().size;
    let work = (
        f64::from(area.width) / scale,
        f64::from(area.height) / scale,
    );
    let (width, height) = window::fit_window((1440.0, 900.0), (1024.0, 640.0), work);
    let Ok(current) = main.inner_size().map(|s| s.to_logical::<f64>(scale)) else {
        return;
    };
    if (current.width, current.height) != (width, height) {
        let _ = main.set_size(tauri::LogicalSize::new(width, height));
        let _ = main.center();
    }
}

/// The variable that moves both folders under one root, so first-run setup can be seen without
/// touching the real ones (`docs/development.md`).
const DATA_ROOT_VARIABLE: &str = "AJI_DATA_ROOT";

/// The config folder and the local data folder: `<root>/config` and `<root>/data` when an
/// absolute override root is given, else the OS folders passed in.
pub fn data_dirs(
    override_root: Option<&Path>,
    config: PathBuf,
    data: PathBuf,
) -> (PathBuf, PathBuf) {
    match override_root.filter(|root| root.is_absolute()) {
        Some(root) => (root.join("config"), root.join("data")),
        None => (config, data),
    }
}

/// The config folder and the local data folder. Without the OS folders, a folder of this run's
/// own in the temp directory: nothing is kept between runs, and no other folder is touched.
fn app_dirs(app: &tauri::App) -> (PathBuf, PathBuf) {
    let config = app.path().app_config_dir().unwrap_or_else(|error| {
        eprintln!("aji: settings are not kept between runs: {error}");
        std::env::temp_dir().join(format!("aji-config-{}", std::process::id()))
    });
    let data = app.path().app_local_data_dir().unwrap_or_else(|error| {
        eprintln!("aji: installs and the manifest cache are not kept between runs: {error}");
        std::env::temp_dir().join(format!("aji-data-{}", std::process::id()))
    });
    let root = std::env::var_os(DATA_ROOT_VARIABLE).map(PathBuf::from);
    match &root {
        Some(root) if root.is_absolute() => {
            eprintln!(
                "aji: {DATA_ROOT_VARIABLE} puts settings and installs under {}",
                root.display()
            );
        }
        Some(root) => eprintln!(
            "aji: ignoring {DATA_ROOT_VARIABLE}: {} is not an absolute path",
            root.display()
        ),
        None => {}
    }
    data_dirs(root.as_deref(), config, data)
}

/// The settings, or the defaults when they cannot be read.
fn load_settings(path: &Path) -> Settings {
    settings::load_settings(path).unwrap_or_else(|error| {
        eprintln!("aji: using the default settings: {error}");
        Settings::default()
    })
}

/// The stored download source, or `Direct` when it is not a valid one.
fn download_source(settings: &Settings) -> DownloadSource {
    match settings.download_source.validate() {
        Ok(()) => settings.download_source.clone(),
        Err(error) => {
            eprintln!("aji: downloading directly: {error}");
            DownloadSource::Direct
        }
    }
}

/// Which engine starts: logged, since it decides what the user sees first.
fn engine_files(
    settings: &Settings,
    installed: &Installed,
    root: &InstallRoot,
) -> Option<EngineFiles> {
    let files = service::startup_files(settings, installed, root);
    match (&settings.dev_engine, installed.current_key(), &files) {
        (Some(_), _, _) => eprintln!("aji: starting the development engine"),
        (None, Some(current), Some(_)) => {
            eprintln!("aji: starting the engine profile {}", current.id())
        }
        (None, Some(current), None) => eprintln!(
            "aji: starting without an engine: the profile {} is incomplete",
            current.id()
        ),
        (None, None, _) => eprintln!("aji: starting without an engine: none is installed"),
    }
    files
}

/// Starts the engine on the results store in `data_dir`. The store's rows are keyed by the
/// engine's identity, which takes a moment to hash, so the engine learns it afterwards. The
/// receiver is for [`follow::follow_engine`].
fn start_engine(
    files: Option<EngineFiles>,
    position: Position,
    visit_limit: Option<u32>,
    sink: Arc<dyn EventSink>,
    data_dir: &Path,
    cache_cap_mb: u32,
) -> (Engine, mpsc::UnboundedReceiver<EngineEvent>) {
    let (follow, followed) = mpsc::unbounded_channel();
    let cap = u64::from(cache_cap_mb.max(1)) * 1024 * 1024;
    let store = Store::open(data_dir.join("analysis.sqlite"), cap);
    let engine = tauri::async_runtime::block_on(async {
        Engine::spawn_with_store(
            files.clone(),
            None,
            position,
            EngineOptions {
                visit_limit,
                ..EngineOptions::default()
            },
            Some(store),
            service::forward_engine_events(sink, follow),
        )
    });
    if let Some(files) = files {
        let engine = engine.clone();
        tauri::async_runtime::spawn(async move {
            engine.set_identity(identity_for(&files).await).await;
        });
    }
    (engine, followed)
}

/// The installer, with a download client of its own: the manifest client's whole-request limit
/// would cut every large download. Its progress goes out as `setupProgress` events.
fn start_installer(
    version: &str,
    root: InstallRoot,
    setup: Arc<Setup>,
    engine: Engine,
    source: watch::Receiver<DownloadSource>,
    sink: Arc<dyn EventSink>,
) -> Result<Arc<Installer>, String> {
    let options = ClientOptions {
        timeout: None,
        connect_timeout: DOWNLOAD_CONNECT_TIMEOUT,
    };
    let client = http_client(&format!("Aji/{version}"), options).map_err(|e| e.to_string())?;
    let parts = InstallerParts {
        root,
        setup,
        engine,
        client,
        source,
        space: Arc::new(SystemFreeSpace),
        options: InstallOptions::default(),
        platform: Platform::this(),
    };
    let on_progress = move |job: JobSnapshot| sink.emit(AppEvent::SetupProgress { job });
    // Jobs run on the runtime current when the installer is made: Tauri's.
    Ok(tauri::async_runtime::block_on(async {
        Installer::new(parts, on_progress)
    }))
}

/// The native file dialog, for importing a network and for own-files profiles.
struct DialogPicker(tauri::AppHandle);

impl DialogPicker {
    /// A file, filtered to `extension` when given.
    fn pick(&self, extension: Option<&str>) -> Option<PathBuf> {
        let mut dialog = self.0.dialog().file();
        if let Some(extension) = extension {
            // "KataGo" names the filter: a product name, the same in every language.
            dialog = dialog.add_filter("KataGo", &[extension]);
        }
        if let Some(main) = self.0.get_webview_window("main") {
            dialog = dialog.set_parent(&main);
        }
        match dialog.blocking_pick_file()?.into_path() {
            Ok(path) => Some(path),
            Err(error) => {
                eprintln!("aji: the chosen file is not a file path: {error}");
                None
            }
        }
    }
}

impl FilePicker for DialogPicker {
    fn pick_network(&self) -> Option<PathBuf> {
        self.pick(Some("gz"))
    }

    fn pick_file(&self, purpose: PickPurpose) -> Option<PathBuf> {
        self.pick(match purpose {
            PickPurpose::Katago => None,
            PickPurpose::Model => Some("gz"),
            PickPurpose::Config => Some("cfg"),
        })
    }
}

/// Opens the manifest store and refreshes it in the background. The refresh is never awaited: the
/// bundled or cached copy answers setup requests until a newer one arrives.
fn start_setup(version: &str, cache_dir: PathBuf) -> Arc<Setup> {
    let setup = Arc::new(Setup::new(ManifestStore::open(
        BUNDLED,
        cache_dir,
        trusted_keys(),
    )));
    let refreshing = Arc::clone(&setup);
    let client = http_client(&format!("Aji/{version}"), ClientOptions::default());
    tauri::async_runtime::spawn(async move {
        let refreshed = match client {
            Ok(client) => refreshing.manifest().refresh(&client, MANIFEST_BASES).await,
            Err(e) => Err(e),
        };
        // A failed fetch leaves the bundled or cached copy in use.
        if let Err(e) = refreshed {
            eprintln!("aji: manifest fetch failed: {e}");
        }
        let current = refreshing.manifest().current();
        eprintln!(
            "aji: manifest {:?} sequence {}",
            current.source, current.manifest.sequence
        );
        for (source, rejection) in &current.rejected {
            eprintln!("aji: manifest {source:?} rejected: {rejection:?}");
        }
    });
    setup
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    let version = context.package_info().version.to_string();
    let app = configure(tauri::Builder::default())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .on_menu_event(|app, event| platform::forward_menu_events(app, event.id().as_ref()))
        .setup(move |app| {
            fit_main_window(app);
            let sink: Arc<dyn EventSink> = Arc::new(TauriEventSink(app.handle().clone()));
            let (config_dir, data_dir) = app_dirs(app);
            let settings_path = config_dir.join("settings.json");
            let settings = load_settings(&settings_path);
            // The interface reports the language it resolved; until then an explicit choice,
            // else English.
            let language = match settings.ui.language {
                LanguagePreference::ZhCn => MenuLanguage::ZhCn,
                _ => MenuLanguage::En,
            };
            let files_platform = DesktopFiles::new(&config_dir, language);
            files_platform.rebuild_menu(app.handle(), &files_platform.recent_entries());
            app.manage(files_platform);
            let root = InstallRoot::new(data_dir.clone());
            let installed = load_installed(&root.record_file());
            let files = engine_files(&settings, &installed, &root);
            // The session starts as an empty 19x19 game, and the engine on its position.
            let game = GameSession::new(19, settings.ui.default_rules).expect("19 is supported");
            let position = game.position().expect("an empty board is legal");
            let (engine, followed) = start_engine(
                files,
                position,
                settings.ui.visit_limit,
                Arc::clone(&sink),
                &data_dir,
                settings.ui.cache_cap_mb,
            );
            let setup = start_setup(&version, data_dir.join("manifest"));
            // The live sources: a short timeout, since a list is small and a game is fetched on
            // the user's action.
            let live = aji_live::yike::YikeSource::new(
                http_client(
                    &format!("Aji/{version}"),
                    ClientOptions {
                        timeout: Some(Duration::from_secs(10)),
                        connect_timeout: Duration::from_secs(10),
                    },
                )
                .map_err(|e| e.to_string())?,
            );
            let source = watch::Sender::new(download_source(&settings));
            let installer = start_installer(
                &version,
                root,
                Arc::clone(&setup),
                engine.clone(),
                source.subscribe(),
                Arc::clone(&sink),
            )?;
            let ctx = AppContext {
                version,
                os: OsKind::current(),
                arch: std::env::consts::ARCH.to_string(),
                engine,
                setup,
                installer,
                settings_path,
                files: Arc::new(DialogPicker(app.handle().clone())),
                source,
                events: sink,
                game: Arc::new(tokio::sync::Mutex::new(game)),
                follow: Arc::default(),
                live,
                source_follow: Arc::default(),
            };
            tauri::async_runtime::spawn(follow::follow_engine(ctx.clone(), followed));
            let console_sink = Arc::clone(&ctx.events);
            ctx.engine.console().subscribe(move |lines| {
                console_sink.emit(AppEvent::EngineConsoleLines { lines });
            });
            app.manage(ctx);
            Ok(())
        })
        .build(context)
        .expect("error while building tauri application");
    app.run(|app, event| {
        let approved = app.state::<QuitApproved>().0.load(Ordering::Acquire);
        match event {
            RunEvent::WindowEvent {
                label,
                event: WindowEvent::CloseRequested { api, .. },
                ..
            } if label == "main" && !approved => {
                api.prevent_close();
                let _ = app.emit("app-quit-requested", ());
            }
            RunEvent::ExitRequested { api, .. } if !approved => {
                api.prevent_exit();
                let _ = app.emit("app-quit-requested", ());
            }
            RunEvent::Exit => {
                if let Some(ctx) = app.try_state::<AppContext>() {
                    source_follow::stop(&ctx, source_follow::StopReason::Quit);
                    shut_down(Arc::clone(&ctx.installer), ctx.engine.clone());
                }
            }
            _ => {}
        }
    });
}

/// Cancels the install job, waits for it to end, then stops KataGo: a cancelled job may
/// restart the engine it stopped, so the engine stops last. An unkillable KataGo must not keep
/// the app from exiting, so all of it gives up after [`SHUTDOWN_TIMEOUT`]. Called from the
/// event loop, outside the async runtime.
fn shut_down(installer: Arc<Installer>, engine: Engine) {
    installer.cancel();
    // The timeout is made inside `block_on`: its timer needs the runtime.
    let _ = tauri::async_runtime::block_on(async move {
        tokio::time::timeout(SHUTDOWN_TIMEOUT, async move {
            installer.finished().await;
            engine.shutdown().await
        })
        .await
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_support::{apple_m5, installer, setup, unconfigured};

    #[test]
    fn the_data_root_override_moves_both_folders() {
        let (config, data) = (PathBuf::from("/os/config"), PathBuf::from("/os/data"));
        let root = if cfg!(windows) {
            "C:\\scratch"
        } else {
            "/scratch"
        };
        let root = Path::new(root);
        assert_eq!(
            data_dirs(Some(root), config.clone(), data.clone()),
            (root.join("config"), root.join("data"))
        );
        assert_eq!(
            data_dirs(None, config.clone(), data.clone()),
            (config.clone(), data.clone())
        );
        assert_eq!(
            data_dirs(Some(Path::new("relative")), config.clone(), data.clone()),
            (config, data)
        );
    }

    /// Quitting runs on the event loop's thread, outside the runtime. It panicked there ("no
    /// reactor running"), so the job and KataGo were never stopped.
    #[test]
    fn shutting_down_from_outside_the_runtime_does_not_panic() {
        let (installer, engine) = tauri::async_runtime::block_on(async {
            let engine = unconfigured();
            let source = watch::Sender::new(DownloadSource::Direct);
            let installer = installer(
                Path::new("no-such-aji-folder"),
                setup(apple_m5()),
                engine.clone(),
                source.subscribe(),
            );
            (installer, engine)
        });
        shut_down(installer, engine.clone());
        assert_eq!(engine.state(), aji_engine::EngineState::NotConfigured);
    }
}
