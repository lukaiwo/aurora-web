// SPDX-License-Identifier: MIT OR Apache-2.0

//! Aurora's web application shell.
//!
//! The original desktop app was a Tauri shell around the same backend crates. This build keeps
//! the modules and their IPC commands, replaces the Tauri API with the local `tauri` shim
//! (`mod tauri`), and serves the Svelte UI plus a JSON/SSE API from `mod web` (axum). Business
//! logic still lives in the `torrentplayer-*` crates.
//!
//! Every IPC command validates its arguments on the Rust side; the browser is never trusted.
//! The full IPC contract is documented in `docs/ipc.md`.

#![deny(unsafe_code)]

mod audio;
mod cache;
mod commands;
mod convert;
mod core;
mod details;
mod downloads;
mod error;
mod latest;
mod library;
mod media;
mod migrate;
mod network;
mod pieces;
mod prefetch;
mod preload;
mod preview;
mod queue;
mod search;
mod settings;
mod subtitles;
mod tauri;
mod thumbnails;
mod web;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context as _;
use torrentplayer_settings::LogLevel;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::prelude::*;

pub use commands::AppInfo;
pub use error::{ErrorKind, IpcError};

/// Environment variable naming a folder that holds a separate profile (settings, queue, and
/// downloads) instead of the usual per-user folders, for tests and portable installs. The
/// webview's own data follows `WEBVIEW2_USER_DATA_FOLDER` on Windows.
pub const PROFILE_ENV_VAR: &str = "TORRENTPLAYER_PROFILE_DIR";

/// Where the app keeps its files.
struct Folders {
    /// Settings.
    config: PathBuf,
    /// The queue, the library, and the DHT routing tables.
    data: PathBuf,
    /// App-local data (the webview's, and downloads before they moved to `downloads`).
    local_data: PathBuf,
    /// The default download folder: `Aurora` under the profile (or user) home.
    downloads: PathBuf,
}

impl Folders {
    /// The profile folders: the subfolders of [`PROFILE_ENV_VAR`] when it names an absolute path
    /// (tests and portable installs), otherwise `TORRENTPLAYER_PROFILE_DIR`'s usual layout under
    /// the user's home (`~/.torrentplayer-web`) so a container can mount one volume for all of it.
    fn resolve() -> anyhow::Result<Self> {
        if let Some(root) = std::env::var_os(PROFILE_ENV_VAR).map(PathBuf::from) {
            if root.is_absolute() {
                tracing::info!("using the profile folder from {PROFILE_ENV_VAR}");
                let folders = Self::from_root(&root);
                std::fs::create_dir_all(&folders.config).context("creating the profile folder")?;
                std::fs::create_dir_all(&folders.data).context("creating the data folder")?;
                std::fs::create_dir_all(&folders.local_data).context("creating the local folder")?;
                return Ok(folders);
            }
            tracing::warn!("ignoring {PROFILE_ENV_VAR}: not an absolute path");
        }
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .context("could not find the home folder (set TORRENTPLAYER_PROFILE_DIR)")?;
        let root = home.join(".torrentplayer-web");
        tracing::warn!(
            "{} is not set; using the profile folder {}",
            PROFILE_ENV_VAR,
            root.display()
        );
        let folders = Self::from_root(&root);
        std::fs::create_dir_all(&folders.config).context("creating the profile folder")?;
        std::fs::create_dir_all(&folders.data).context("creating the data folder")?;
        std::fs::create_dir_all(&folders.local_data).context("creating the local folder")?;
        Ok(folders)
    }

    fn from_root(root: &Path) -> Self {
        Self {
            config: root.join("config"),
            data: root.join("data"),
            local_data: root.join("local"),
            downloads: root.join("local").join("downloads"),
        }
    }
}

/// The Web server's entry point: builds the same state the Tauri setup did, then serves the UI
/// and API until the process exits.
///
/// # Errors
///
/// Returns an error if the profile folders cannot be created or the listener cannot bind.
pub fn run() -> anyhow::Result<()> {
    let log = init_tracing();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        "starting Aurora (web)"
    );
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("could not build the Tokio runtime")?;
    runtime.block_on(async move {
        setup(log).await;
        tokio::spawn(async {
            if wait_for_signal().await {
                tracing::info!("shutdown signal received; saving progress and stopping the engine");
                shut_down().await;
                std::process::exit(0);
            }
        });
        let addr = web::addr_from_env();
        web::serve(addr, web::ui_dir_from_env(), web::token_from_env())
            .await
            .map_err(|error| anyhow::anyhow!(error))
    })
}

/// Registers every managed state and starts the background subsystems, mirroring the Tauri
/// `setup` hook. Any failure to create the profile or start the network manager is reported and
/// the process exits: the server would be useless without its state.
async fn setup(log: Option<settings::LogApplier>) {
    let folders = match Folders::resolve() {
        Ok(folders) => folders,
        Err(error) => {
            tracing::error!(%error, "could not prepare the profile folders");
            std::process::exit(1);
        }
    };
    // Settings live in the config folder; downloads default to the profile's downloads folder.
    let earlier_default = folders.local_data.join("downloads");
    let left_behind = migrate::settings_left_behind(&folders.config);
    let secrets = Arc::new(crate::web::secret_store(folders.config.clone()));
    let mut settings = settings::SettingsState::load_with_store(
        folders.config.clone(),
        folders.downloads.clone(),
        log,
        secrets,
    );
    if let Err(error) = left_behind {
        tracing::warn!(%error, "could not carry over the settings from before the rename");
        settings.hold_unreadable(
            "Your settings from before the rename to Aurora could not be carried over, \
             so Aurora is not connecting. Choose a connection in Settings → Network & VPN."
                .to_owned(),
        );
    }
    if let Some(chosen) = settings.current().storage.download_dir
        && let Some(moved) = migrate::relocated(
            std::path::Path::new(&chosen),
            &[&folders.config, &folders.data, &folders.local_data],
        )
    {
        settings.move_download_dir(&moved);
    }
    if settings.current().storage.download_dir.is_none()
        && earlier_default != folders.downloads
        && earlier_default.is_dir()
    {
        migrate::downloads(&earlier_default, &folders.downloads);
    }
    if settings.current().storage.download_dir.is_none() {
        let renamed = folders.downloads.with_file_name(migrate::OLD_DOWNLOADS_NAME);
        if renamed != folders.downloads && renamed.is_dir() {
            migrate::downloads(&renamed, &folders.downloads);
        }
    }
    let download_dir = settings
        .current()
        .storage
        .download_dir
        .map_or_else(|| folders.downloads.clone(), PathBuf::from);
    let old_swarm = download_dir.join(migrate::OLD_SWARM_DIR);
    if old_swarm.is_dir() {
        migrate::migrate(&old_swarm, &download_dir.join(cache::CACHE_DIRS[0]));
    }
    let library = library::LibraryState::new(folders.data.clone());
    let queue = queue::QueueState::new(folders.data.clone());
    let loaded_queue = queue.load();
    settings.run_startup_maintenance((!loaded_queue.degraded).then_some(&loaded_queue.queue));
    let saved_queue = loaded_queue.queue;
    // The network manager starts before anything can connect, and then follows the network
    // settings, so no traffic ever leaves outside the selected mode.
    let network = match network::start(&settings.current(), settings.secrets().as_ref()) {
        Ok(network) => network,
        Err(error) => {
            tracing::error!(%error, "could not start the network manager");
            std::process::exit(1);
        }
    };
    network::follow(
        &tauri::AppHandle::new(),
        &network,
        settings.subscribe(),
        settings.secrets(),
    );
    let mut engine_config = settings.engine_config();
    engine_config.dht_state_dir = Some(folders.data.join("dht"));
    tauri::manage(core::AppState::new(engine_config, network.clone()));
    tauri::manage(settings);
    tauri::manage(search::SearchState::new(network.clone()));
    tauri::manage(network::NetworkState::new(network));
    network::watch_public_ip(&tauri::AppHandle::new());
    tauri::manage(preload::PreloadState::default());
    tauri::manage(prefetch::PrefetchState::default());
    tauri::manage(thumbnails::ThumbnailState::default());
    tauri::manage(downloads::DownloadsState::new(saved_queue));
    tauri::manage(library);
    tauri::manage(queue);
    tauri::manage(preview::PreviewState::default());
    tauri::manage(media::MediaToolsState::default());
    downloads::start(&tauri::AppHandle::new());
    tracing::info!(profile = %folders.config.display(), "backend state ready");
}

/// Stops the stream engine and saves the final playback progress when the process is asked to
/// exit (SIGINT/SIGTERM), with the same 2 s budget as the desktop build's shutdown.
pub async fn shut_down() {
    let Some(core) = tauri::AppHandle::new()
        .try_state::<core::AppState>()
        .and_then(|state| state.started().cloned())
    else {
        return;
    };
    let library = tauri::AppHandle::new()
        .try_state::<library::LibraryState>()
        .map(|state| state.inner().clone());
    let progress_core = std::sync::Arc::clone(&core);
    let progress = async move {
        if let Some(library) = library {
            let core = progress_core;
            let saved = tokio::task::spawn_blocking(move || {
                let progress: Vec<_> = core
                    .streams
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .values()
                    .filter_map(|stream| {
                        stream.progress.position_secs.map(|position| {
                            (
                                stream.media.clone(),
                                position,
                                stream.progress.duration_secs,
                                library.revision(),
                            )
                        })
                    })
                    .collect();
                for (media, position, duration, revision) in progress {
                    library.record_sync(&media, position, duration, revision);
                }
            })
            .await;
            if let Err(error) = saved {
                tracing::warn!(%error, "playback progress shutdown worker failed");
            }
        }
    };
    let shutdown = async move {
        tokio::join!(progress, core.engine.shutdown());
    };
    match tokio::time::timeout(Duration::from_secs(2), shutdown).await {
        Ok(()) => tracing::info!("stream engine stopped"),
        Err(_) => tracing::warn!("shutdown cleanup did not stop in time; exiting anyway"),
    }
}

/// Waits for Ctrl-C or SIGTERM (containers stop with SIGTERM). Returns `false` only if no
/// signal handler could be installed, in which case the process just runs until killed.
async fn wait_for_signal() -> bool {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = match signal(SignalKind::terminate()) {
            Ok(signal) => signal,
            Err(error) => {
                tracing::warn!(%error, "could not listen for SIGTERM");
                return tokio::signal::ctrl_c().await.is_ok();
            }
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => true,
            _ = term.recv() => true,
        }
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await.is_ok()
    }
}

/// Configures `tracing` output. `RUST_LOG` sets the level if present; otherwise the log level
/// setting does, through the returned applier (default `info` until settings load).
fn init_tracing() -> Option<settings::LogApplier> {
    // `try_init` fails only if a subscriber is already set, which is harmless.
    if let Ok(filter) = EnvFilter::try_from_default_env() {
        let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
        return None;
    }
    let (filter, handle) = tracing_subscriber::reload::Layer::new(EnvFilter::new("info"));
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .try_init();
    Some(Box::new(move |level: LogLevel| {
        if let Err(error) = handle.reload(EnvFilter::new(level.directive())) {
            tracing::warn!(%error, "could not change the log level");
        }
    }))
}
