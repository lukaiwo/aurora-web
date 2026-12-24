// SPDX-License-Identifier: MIT OR Apache-2.0

//! A stand-in for the parts of the Tauri v2 API that the original desktop shell used.
//!
//! The web build keeps the original command/state code almost unchanged: every business module
//! imports `crate::tauri::{State, AppHandle, Channel, ...}` instead of the Tauri crate, and the
//! axum server in `crate::web` dispatches to the command functions, forwards `AppHandle::emit`
//! to Server-Sent Events, and binds `Channel<T>` sends to JSON events on the SSE stream.

use std::any::{Any, TypeId};
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use serde::Serialize;
use serde_json::Value;
use tokio::sync::broadcast;

/// Mirrors `tauri::async_runtime` so existing `tauri::async_runtime::{spawn, ...}` code works.
pub mod async_runtime {
    pub use std::future::Future;
    pub use tokio::task::{JoinHandle, spawn, spawn_blocking};

    /// Runs `future` to completion from synchronous code that is already inside the Tokio
    /// runtime (the same contract as Tauri's `async_runtime::block_on`).
    pub fn block_on<F: Future>(future: F) -> F::Output {
        tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(future))
    }
}

/// One event pushed to connected browsers.
#[derive(Debug, Clone, Serialize)]
pub struct Event {
    /// `"event"` for `AppHandle::emit`, `"channel"` for `Channel<T>::send`.
    pub kind: &'static str,
    /// Event name (`settings-changed`, `network-status`, ...).
    pub name: String,
    /// Channel id for `"channel"` events; empty for `"event"`.
    pub channel: String,
    /// JSON payload.
    pub payload: Value,
    /// Monotonic sequence number, for `Last-Event-ID` replay on reconnect.
    pub seq: u64,
}

/// The shared event bus: browsers subscribe over SSE, producers publish here.
#[derive(Debug)]
pub struct EventBus {
    tx: broadcast::Sender<Event>,
    seq: AtomicU64,
    recent: Mutex<VecDeque<Event>>,
    capacity: usize,
}

impl EventBus {
    /// Creates a bus that keeps the last `capacity` events for reconnect replay.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(64);
        let (tx, _) = broadcast::channel(capacity);
        Self {
            tx,
            seq: AtomicU64::new(1),
            recent: Mutex::new(VecDeque::with_capacity(capacity.min(4096))),
            capacity: capacity.min(16_384),
        }
    }

    /// Publishes an event; a send with no subscribers is kept in the replay buffer.
    pub fn publish(&self, kind: &'static str, name: &str, channel: &str, payload: Value) {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        let event = Event {
            kind,
            name: name.to_owned(),
            channel: channel.to_owned(),
            payload,
            seq,
        };
        {
            let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
            while recent.len() >= self.capacity {
                recent.pop_front();
            }
            recent.push_back(event.clone());
        }
        let _ = self.tx.send(event);
    }

    /// Subscribes to live events. Subscribe before taking [`EventBus::since`] so no event is
    /// missed or delivered twice across the gap.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.tx.subscribe()
    }

    /// Events newer than `seq`, for a browser reconnecting with `Last-Event-ID`.
    #[must_use]
    pub fn since(&self, seq: u64) -> Vec<Event> {
        let recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        recent
            .iter()
            .filter(|event| event.seq > seq)
            .cloned()
            .collect()
    }

    /// The newest sequence number published so far.
    #[must_use]
    pub fn latest_seq(&self) -> u64 {
        self.seq.load(Ordering::Relaxed).saturating_sub(1)
    }
}

static BUS: std::sync::OnceLock<Arc<EventBus>> = std::sync::OnceLock::new();

/// The process-wide event bus.
#[must_use]
pub fn bus() -> Arc<EventBus> {
    Arc::clone(BUS.get_or_init(|| Arc::new(EventBus::new(4096))))
}

/// Global managed-state registry: maps a type to its leaked instance.
///
/// `State<'_, T>` looks the value up by type id, so the command signatures keep their upstream
/// `State<'_, AppState>` spelling while the Web server owns the state values.
#[derive(Default)]
struct Registry {
    values: RwLock<HashMap<TypeId, &'static (dyn Any + Send + Sync)>>,
}

impl Registry {
    fn insert<T: Send + Sync + 'static>(&self, value: T) {
        let leaked: &'static (dyn Any + Send + Sync) = Box::leak(Box::new(value));
        let mut guard = self.values.write().unwrap_or_else(PoisonError::into_inner);
        guard.insert(TypeId::of::<T>(), leaked);
    }

    fn get<T: Send + Sync + 'static>(&self) -> Option<&'static T> {
        let guard = self.values.read().unwrap_or_else(PoisonError::into_inner);
        guard
            .get(&TypeId::of::<T>())
            .and_then(|any| any.downcast_ref::<T>())
    }

    fn clear(&self) {
        self.values
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

static REGISTRY: std::sync::OnceLock<Registry> = std::sync::OnceLock::new();

fn registry() -> &'static Registry {
    REGISTRY.get_or_init(Registry::default)
}

/// Registers one state value, like `app.manage(value)` did under Tauri.
pub fn manage<T: Send + Sync + 'static>(value: T) {
    registry().insert(value);
}

/// Removes all registered state (tests). Leaked values stay alive, so references handed out
/// earlier remain valid.
pub fn clear_managed() {
    registry().clear();
}

/// Fails loudly (and never silently returns default data) when the server setup and the
/// dispatch table disagree about a managed type.
fn missing_state<T>() -> ! {
    tracing::error!(
        "state {} was not registered; did the web server miss it?",
        std::any::type_name::<T>()
    );
    std::process::abort()
}

/// A handle to managed state, looked up by type (Tauri's `State<'a, T>`).
pub struct State<'a, T: Send + Sync + 'static> {
    value: &'a T,
}

impl<'a, T: Send + Sync + 'static> State<'a, T> {
    /// Fetches the registered value.
    #[must_use]
    pub fn get() -> State<'static, T> {
        match registry().get::<T>() {
            Some(value) => State { value },
            None => missing_state::<T>(),
        }
    }

    /// Like [`State::get`], but `None` when the type was never registered.
    #[must_use]
    pub fn try_get() -> Option<State<'static, T>> {
        registry().get::<T>().map(|value| State { value })
    }

    /// The underlying shared reference (Tauri's `State::inner`).
    #[must_use]
    pub fn inner(&self) -> &'a T {
        self.value
    }
}

impl<T: Send + Sync + 'static> std::ops::Deref for State<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.value
    }
}

impl<T: Send + Sync + 'static> Clone for State<'_, T> {
    fn clone(&self) -> Self {
        Self { value: self.value }
    }
}

impl<T: Send + Sync + 'static> Copy for State<'_, T> {}

impl<T: Send + Sync + 'static> fmt::Debug for State<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("State")
            .field(&std::any::type_name::<T>())
            .finish()
    }
}

/// Fetches a registered state value by type (used by the Web server's dispatch table).
#[must_use]
pub fn state<T: Send + Sync + 'static>() -> State<'static, T> {
    State::get()
}

/// Marker mirroring Tauri's `Emitter` trait. `AppHandle` has inherent `emit`, `state`, and
/// `try_state` methods, so existing `use tauri::{AppHandle, Emitter as _, Manager as _}` imports
/// keep compiling unchanged.
pub trait Emitter: Send + Sync {}

/// Marker mirroring Tauri's `Manager` trait; `AppHandle` has inherent state lookups.
pub trait Manager: Send + Sync {}

/// An application handle (Tauri's `AppHandle`): emits events to every connected browser.
#[derive(Debug, Clone, Default)]
pub struct AppHandle {
    _private: (),
}

impl Emitter for AppHandle {}
impl Manager for AppHandle {}

impl AppHandle {
    /// Returns the handle.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Emits an event with `payload` to all subscribers.
    pub fn emit<S: Serialize>(&self, event: &str, payload: S) -> Result<(), EmitError> {
        let value = serde_json::to_value(payload).map_err(|e| EmitError(e.to_string()))?;
        bus().publish("event", event, "", value);
        Ok(())
    }

    /// Looks up managed state (Tauri's `Manager::state`), `None` if it was never registered.
    #[must_use]
    pub fn try_state<T: Send + Sync + 'static>(&self) -> Option<State<'static, T>> {
        State::try_get()
    }

    /// Looks up managed state, failing loudly if it is missing (Tauri's `Manager::state`).
    #[must_use]
    pub fn state<T: Send + Sync + 'static>(&self) -> State<'static, T> {
        State::get()
    }
}

/// Why an emit failed.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct EmitError(String);

/// A typed producer bound to one channel id on the SSE stream (Tauri's `Channel<T>`).
pub struct Channel<T> {
    id: String,
    _marker: std::marker::PhantomData<fn(T)>,
}

impl<T> fmt::Debug for Channel<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Channel").field("id", &self.id).finish()
    }
}

impl<T> Clone for Channel<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            _marker: std::marker::PhantomData,
        }
    }
}

impl<T: Serialize> Channel<T> {
    /// Creates a channel with a server-generated id (used by tests and Rust-only callers).
    #[must_use]
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: format!("ch{}", NEXT.fetch_add(1, Ordering::Relaxed)),
            _marker: std::marker::PhantomData,
        }
    }

    /// Creates a channel bound to the id the browser sent with the command call.
    #[must_use]
    pub fn with_id(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            _marker: std::marker::PhantomData,
        }
    }

    /// The channel's id, so the Web server can pass it from the request arguments.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Sends one message to the browser on this channel's SSE event.
    pub fn send(&self, message: T) -> Result<(), EmitError> {
        let value = serde_json::to_value(message).map_err(|e| EmitError(e.to_string()))?;
        bus().publish("channel", "", &self.id, value);
        Ok(())
    }
}

impl<T: Serialize> Default for Channel<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// The `tauri::ipc` module: the channel type is all the commands need from it.
pub mod ipc {
    pub use super::Channel;
}

/// Turns an internal loopback stream URL (`http://127.0.0.1:PORT/s/3?t=...`) into the
/// same-origin URL the browser opens through the Web server's proxy (`/stream/s/3?t=...`).
#[must_use]
pub fn public_stream_url(internal: &str) -> String {
    match url::Url::parse(internal) {
        Ok(parsed) => {
            let path = parsed.path();
            match parsed.query() {
                Some(query) => format!("/stream{path}?{query}"),
                None => format!("/stream{path}"),
            }
        }
        Err(_) => internal.to_owned(),
    }
}
