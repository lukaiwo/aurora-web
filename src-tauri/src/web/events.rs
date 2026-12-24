// SPDX-License-Identifier: MIT OR Apache-2.0

//! Server-Sent Events: the browser-facing replacement for Tauri's `listen` and `Channel`.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Uri, header};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream::{self, StreamExt as _};
use serde_json::json;

use super::WebState;
use crate::tauri::{Event, bus};

/// How often an idle connection gets a comment frame so proxies keep it open.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// `GET /api/events`: streams every event published on the bus.
///
/// Wire format (each frame id is the event's sequence number):
/// - `event: event` with `data: {"name":"<event name>","payload":<json>}`;
/// - `event: channel` with `data: {"channel":"<id>","payload":<json>}`.
///
/// A reconnect may carry `Last-Event-ID` (set by the browser) or `?since=<seq>`; events newer
/// than that are replayed before live ones. The subscription is taken before the replay read so
/// nothing falls between the two.
pub(crate) async fn events(
    State(_state): State<Arc<WebState>>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let bus = bus();
    let receiver = bus.subscribe();
    let since = last_event_id(&headers, uri.query());
    let replay = since.map(|seq| bus.since(seq)).unwrap_or_default();

    let live = stream::unfold(receiver, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(event) => return Some((Ok::<_, Infallible>(frame(&event)), rx)),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    let history = stream::iter(replay.into_iter().map(|event| Ok::<_, Infallible>(frame(&event))));
    let stream = history.chain(live);

    let mut response = Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(KEEP_ALIVE).text("keep-alive"))
        .into_response();
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}

/// Formats one bus event as an SSE frame.
fn frame(event: &Event) -> SseEvent {
    let payload = match event.kind {
        "channel" => json!({ "channel": event.channel, "payload": event.payload }),
        _ => json!({ "name": event.name, "payload": event.payload }),
    };
    let name = if event.kind == "channel" {
        "channel"
    } else {
        "event"
    };
    // `serde_json::to_string` cannot fail for a `Value`; fall back to empty JSON defensively.
    let data = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_owned());
    SseEvent::default()
        .id(event.seq.to_string())
        .event(name)
        .data(data)
}

/// The sequence number a reconnecting client saw last, from `Last-Event-ID` or `?since=`.
fn last_event_id(headers: &HeaderMap, query: Option<&str>) -> Option<u64> {
    if let Some(seq) = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        return Some(seq);
    }
    query.and_then(|q| {
        q.split('&')
            .filter_map(|kv| kv.strip_prefix("since="))
            .find_map(|v| v.parse::<u64>().ok())
    })
}
