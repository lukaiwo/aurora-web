// SPDX-License-Identifier: MIT OR Apache-2.0

//! The web server that replaces the Tauri desktop shell.
//!
//! One axum listener serves:
//! - `POST /api/ipc/{command}`: JSON arguments in, JSON result out; errors serialize as
//!   `{kind, message}` with an HTTP status (validation 400, not found 404, timeout 504,
//!   fallback 500). Raw-body commands (`add_torrent_file`, `parse_subtitles`) take
//!   `application/octet-stream` bytes instead of JSON.
//! - `GET /api/events`: Server-Sent Events. `event: event`, `data: {"name","payload"}` for
//!   `AppHandle::emit`; `event: channel`, `data: {"channel","payload"}` for `Channel<T>::send`.
//!   `Last-Event-ID` replays what the browser missed while disconnected.
//! - `GET /stream/*`: reverse proxy to the loopback `StreamServer` (player, previews, converted
//!   audio), preserving `Range` and streaming the body without buffering. The stream server
//!   authenticates every request with its own random session token (`t=`), so this path adds no
//!   extra token check.
//! - everything else: the built Svelte UI from `TORRENTPLAYER_WEB_DIR` (or `./ui/dist`).
//!
//! Security: the IPC surface is as powerful as the desktop app's, so the server is meant for a
//! LAN or a reverse proxy. `TORRENTPLAYER_WEB_TOKEN` (when set) requires
//! `Authorization: Bearer <token>` or `?token=<token>` on `/api/*`. A `Host`/`Origin` check
//! rejects DNS-rebinding style requests from other sites.

mod commands;
mod events;
mod proxy;
mod secrets;
mod ui;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::Value;

use crate::error::{ErrorKind, IpcError};

pub use commands::dispatch;

/// The web build's secret store: a `0600` file in the profile's config folder, because a
/// container has no OS credential store.
#[must_use]
pub(crate) fn secret_store(config_dir: std::path::PathBuf) -> secrets::FileSecretStore {
    secrets::FileSecretStore::new(config_dir)
}

/// Where the loopback stream server listens, once the core has started.
static STREAM_ADDR: Mutex<Option<SocketAddr>> = Mutex::new(None);

/// Records the stream server's address for the `/stream/*` proxy (called by `Core::start`).
pub(crate) fn set_stream_addr(addr: SocketAddr) {
    *STREAM_ADDR.lock().unwrap_or_else(PoisonError::into_inner) = Some(addr);
}

/// The stream server's address, if it has started.
#[must_use]
pub(crate) fn stream_addr() -> Option<SocketAddr> {
    *STREAM_ADDR.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Shared state of the HTTP layer.
pub(crate) struct WebState {
    /// Bearer token required on the API when `TORRENTPLAYER_WEB_TOKEN` is set.
    pub(crate) token: Option<Arc<str>>,
    /// Directory with the built UI, when one was found at start-up.
    pub(crate) ui_dir: Option<Arc<std::path::PathBuf>>,
}

/// Why the web server could not start.
#[derive(Debug, thiserror::Error)]
pub enum WebError {
    /// Binding the listener failed.
    #[error("could not bind the web listener on {addr}: {source}")]
    Bind {
        /// Address that was tried.
        addr: SocketAddr,
        /// The OS error.
        #[source]
        source: std::io::Error,
    },
}

/// Maps an [`IpcError`] to an HTTP status and JSON body.
pub(crate) fn error_response(error: IpcError) -> Response {
    let status = match error.kind {
        ErrorKind::InvalidArgument | ErrorKind::SourceRefused | ErrorKind::UnsafeTorrent => {
            StatusCode::BAD_REQUEST
        }
        ErrorKind::NotFound => StatusCode::NOT_FOUND,
        ErrorKind::MetadataTimeout => StatusCode::GATEWAY_TIMEOUT,
        ErrorKind::Cancelled => StatusCode::BAD_REQUEST,
        ErrorKind::SearchUnavailable | ErrorKind::NetworkUnavailable | ErrorKind::KillSwitch => {
            StatusCode::BAD_GATEWAY
        }
        ErrorKind::Engine | ErrorKind::AudioConversion | ErrorKind::Internal => {
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    (status, Json(error)).into_response()
}

/// Runs the HTTP server until the process exits.
///
/// # Errors
///
/// Returns [`WebError::Bind`] when the address is taken.
pub async fn serve(
    addr: SocketAddr,
    ui_dir: Option<std::path::PathBuf>,
    token: Option<String>,
) -> Result<(), WebError> {
    let ui_dir = ui_dir.filter(|dir| dir.is_dir()).map(Arc::new);
    if let Some(dir) = &ui_dir {
        tracing::info!(dir = %dir.display(), "serving the built UI");
    } else {
        tracing::warn!(
            "no built UI folder found (set TORRENTPLAYER_WEB_DIR or run `npm run build` in ui/); \
             only /api and /stream are served"
        );
    }
    if token.is_none() {
        tracing::warn!(
            "TORRENTPLAYER_WEB_TOKEN is not set: anyone who can reach this port can use the API. \
             Put it behind a trusted LAN or a reverse proxy with authentication."
        );
    }
    let state = Arc::new(WebState {
        token: token.map(Arc::from),
        ui_dir,
    });

    let router = Router::new()
        .route("/api/ipc/{command}", post(api_ipc))
        .route("/api/events", get(events::events))
        .route(
            "/stream/{*path}",
            get(proxy::proxy_stream).head(proxy::proxy_stream),
        )
        .fallback(ui::static_handler)
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(Arc::clone(&state), guard))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|source| WebError::Bind { addr, source })?;
    tracing::info!(%addr, "web server listening");
    axum::serve(listener, router)
        .await
        .map_err(|source| WebError::Bind { addr, source })
}

/// Parses `TORRENTPLAYER_WEB_TOKEN`; an empty value means "no token".
#[must_use]
pub fn token_from_env() -> Option<String> {
    std::env::var("TORRENTPLAYER_WEB_TOKEN")
        .ok()
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
}

/// The bind address from `TORRENTPLAYER_WEB_ADDR` (default `0.0.0.0:8787`).
#[must_use]
pub fn addr_from_env() -> SocketAddr {
    std::env::var("TORRENTPLAYER_WEB_ADDR")
        .ok()
        .and_then(|a| a.parse().ok())
        .unwrap_or_else(|| SocketAddr::from(([0, 0, 0, 0], 8787)))
}

/// The UI directory from `TORRENTPLAYER_WEB_DIR`, or `./ui/dist` if it exists.
#[must_use]
pub fn ui_dir_from_env() -> Option<std::path::PathBuf> {
    if let Ok(dir) = std::env::var("TORRENTPLAYER_WEB_DIR")
        && !dir.trim().is_empty()
    {
        return Some(std::path::PathBuf::from(dir));
    }
    let local = std::path::PathBuf::from("ui/dist");
    local.is_dir().then_some(local)
}

/// Host names accepted as origins besides the request's own `Host` header.
fn extra_allowed_hosts() -> Vec<String> {
    std::env::var("TORRENTPLAYER_ALLOWED_HOSTS")
        .map(|extra| {
            extra
                .split(',')
                .map(str::trim)
                .filter(|h| !h.is_empty())
                .map(|h| h.to_ascii_lowercase())
                .collect()
        })
        .unwrap_or_default()
}

/// The guard middleware: rejects other origins' requests and enforces the optional token.
async fn guard(
    State(state): State<Arc<WebState>>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let path = request.uri().path();
    if !path.starts_with("/api/") {
        return next.run(request).await;
    }
    let headers = request.headers();
    if is_forbidden_cross_origin(headers) {
        return (StatusCode::FORBIDDEN, "cross-origin request refused").into_response();
    }
    if let Some(expected) = &state.token
        && !token_matches(headers, request.uri().query(), expected)
    {
        let mut response = (StatusCode::UNAUTHORIZED, "missing or wrong API token").into_response();
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        return response;
    }
    next.run(request).await
}

/// Whether the request comes from a different site that is not in `TORRENTPLAYER_ALLOWED_HOSTS`.
/// A request without an `Origin` header (same-origin GET, curl, native player) passes. This
/// blocks a malicious website from driving the local API through the user's browser (DNS
/// rebinding and plain cross-site `fetch`), like the desktop app's IPC boundary did.
fn is_forbidden_cross_origin(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    if origin == "null" {
        return true;
    }
    let Some(host) = origin
        .split_once("://")
        .and_then(|(_, rest)| rest.split('/').next())
        .map(str::to_ascii_lowercase)
    else {
        return true;
    };
    // A same-origin request's Origin equals the Host header the browser sent.
    let same_host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|h| h.eq_ignore_ascii_case(&host));
    !(same_host || extra_allowed_hosts().contains(&host))
}

fn token_matches(headers: &HeaderMap, query: Option<&str>, expected: &str) -> bool {
    if let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        && constant_time_eq(value.as_bytes(), expected.as_bytes())
    {
        return true;
    }
    query.is_some_and(|q| {
        q.split('&')
            .filter_map(|kv| kv.strip_prefix("token="))
            .any(|t| constant_time_eq(t.as_bytes(), expected.as_bytes()))
    })
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0_u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The channel id a call-with-channel command sends as its `__channel` field.
fn channel_id(args: &Value) -> Option<String> {
    args.get("__channel")
        .and_then(Value::as_str)
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
}

/// `POST /api/ipc/{command}`: JSON arguments in (or a raw body for byte commands), JSON out.
async fn api_ipc(
    Path(command): Path<String>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let raw = content_type.starts_with("application/octet-stream");
    let args: Value = if raw || body.is_empty() {
        Value::Null
    } else {
        match serde_json::from_slice(&body) {
            Ok(value) => value,
            Err(error) => {
                return error_response(IpcError::invalid(format!(
                    "Invalid JSON arguments: {error}"
                )));
            }
        }
    };
    let bytes = if raw { body.to_vec() } else { Vec::new() };
    match dispatch(&command, args, bytes).await {
        Ok(value) => Json(value).into_response(),
        Err(error) => error_response(error),
    }
}
