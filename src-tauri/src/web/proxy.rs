// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reverse proxy from `/stream/{*path}` to the loopback `StreamServer`.
//!
//! The desktop app's webview read `http://127.0.0.1:PORT/s/N?t=...` directly; in the Web build
//! the page lives on another origin, so every stream is served under this same-origin path.
//! `Range` and `Content-Range` pass through untouched, the body streams without buffering, and
//! the loopback `Host` header the stream server insists on is reconstructed here. The session
//! token in the query still authenticates the request: this proxy grants no access of its own.

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use http_body_util::{BodyExt as _, Full};
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use std::sync::Arc;

use super::{WebState, stream_addr};

/// Headers the browser sent that the stream server does not need (hop-by-hop or origin-bound).
fn forward_request_headers(incoming: &HeaderMap, internal_host: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in incoming {
        // Replace Host with the loopback authority the stream server authenticates.
        if name == header::HOST
            || name == header::ACCEPT_ENCODING
            || name == header::CONNECTION
            || name == header::ORIGIN
            || name == header::REFERER
            || name == header::COOKIE
            || name == header::AUTHORIZATION
        {
            continue;
        }
        headers.append(name.clone(), value.clone());
    }
    if let Ok(host) = header::HeaderValue::from_str(internal_host) {
        headers.insert(header::HOST, host);
    }
    if let Some(range) = incoming.get(header::RANGE) {
        headers.insert(header::RANGE, range.clone());
    }
    headers
}

/// `GET`/`HEAD /stream/{*path}`: streams the loopback response through unchanged.
pub(crate) async fn proxy_stream(
    State(_state): State<Arc<WebState>>,
    request: Request<Body>,
) -> Response {
    let Some(addr) = stream_addr() else {
        return (StatusCode::SERVICE_UNAVAILABLE, "the stream server is not running").into_response();
    };
    let path = request.uri().path();
    let target_path = path.strip_prefix("/stream").unwrap_or(path);
    let query = request.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let internal_url = format!("http://{addr}{target_path}{query}");
    let Ok(uri) = internal_url.parse::<hyper::Uri>() else {
        return (StatusCode::BAD_REQUEST, "invalid stream URL").into_response();
    };

    let internal_host = addr.to_string();
    let headers = forward_request_headers(request.headers(), &internal_host);

    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();
    let method = request.method().clone();
    let mut outbound = Request::builder().method(method.clone()).uri(uri);
    if let Some(map) = outbound.headers_mut() {
        *map = headers;
    }
    let outbound = match outbound.body(Full::new(Bytes::new())) {
        Ok(req) => req,
        Err(error) => {
            tracing::warn!(%error, "could not build the stream proxy request");
            return (StatusCode::INTERNAL_SERVER_ERROR, "proxy error").into_response();
        }
    };
    let upstream = match client.request(outbound).await {
        Ok(response) => response,
        Err(error) => {
            tracing::debug!(%error, "stream proxy request failed");
            return (StatusCode::BAD_GATEWAY, "stream server unavailable").into_response();
        }
    };

    let status = upstream.status();
    let upstream_headers = upstream.headers().clone();
    // The stream body is a hyper body; wrap it so the response streams chunk by chunk instead
    // of buffering the whole file.
    let body = upstream.into_body().boxed();
    let mut builder = Response::builder().status(status);
    if let Some(map) = builder.headers_mut() {
        for (name, value) in &upstream_headers {
            if name == header::CONNECTION
                || name == header::TRANSFER_ENCODING
                || name == header::UPGRADE
                || name == header::CONTENT_LENGTH && method == axum::http::Method::HEAD
            {
                continue;
            }
            map.append(name.clone(), value.clone());
        }
    }
    match builder.body(Body::new(body)) {
        Ok(response) => response,
        Err(error) => {
            tracing::warn!(%error, "could not build the proxied stream response");
            (StatusCode::INTERNAL_SERVER_ERROR, "proxy error").into_response()
        }
    }
}
