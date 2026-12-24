// SPDX-License-Identifier: MIT OR Apache-2.0

//! Serves the built Svelte UI (the files `npm run build` puts in `ui/dist`).
//!
//! The desktop app embedded the same bundle in the Tauri binary; here it is read from disk so
//! the container image can carry it separately and an upgrade is a file swap plus a restart.

use std::path::{Component, Path, PathBuf};

use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::body::Body;
use std::sync::Arc;

use super::WebState;

/// The content type for a file name's extension.
fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("wasm") => "application/wasm",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Maps a URL path to a file under `root`, refusing traversal and absolute components.
fn resolve(root: &Path, url_path: &str) -> Option<PathBuf> {
    let trimmed = url_path.trim_start_matches('/');
    let mut path = root.to_path_buf();
    for component in Path::new(trimmed).components() {
        match component {
            Component::Normal(part) => path.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(path)
}

/// The SPA entry point (`index.html`), read once per request; small enough not to cache.
async fn serve_index(dir: &Path) -> Response {
    let index = dir.join("index.html");
    match tokio::fs::read(&index).await {
        Ok(bytes) => {
            let mut response = Response::new(Body::from(bytes));
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-cache"),
            );
            response
        }
        Err(error) => {
            tracing::warn!(%error, path = %index.display(), "could not read index.html");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "The web UI has not been built. Run `npm run build` in ui/ and put the output in TORRENTPLAYER_WEB_DIR.",
            )
                .into_response()
        }
    }
}

/// Fallback handler for every path the API routes did not claim: a built asset, or the SPA's
/// `index.html` for client-side routes.
pub(crate) async fn static_handler(State(state): State<Arc<WebState>>, uri: Uri) -> Response {
    let Some(dir) = state.ui_dir.as_deref() else {
        return (StatusCode::NOT_FOUND, "The web UI is not available on this server.").into_response();
    };
    let path = uri.path();
    if path == "/" || path.is_empty() {
        return serve_index(dir).await;
    }
    let Some(candidate) = resolve(dir, path) else {
        return (StatusCode::BAD_REQUEST, "invalid path").into_response();
    };
    match tokio::fs::read(&candidate).await {
        Ok(bytes) => {
            // Hashed Vite assets never change; everything else revalidates.
            let immutable = path.starts_with("/assets/");
            let cache = if immutable {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            };
            let mut response = Response::new(Body::from(bytes));
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_str(content_type(&candidate))
                    .unwrap_or(HeaderValue::from_static("application/octet-stream")),
            );
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
            response
        }
        Err(_) if !path.contains('.') || path.ends_with(".html") => serve_index(dir).await,
        Err(_) => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}
