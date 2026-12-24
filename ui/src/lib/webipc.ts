// SPDX-License-Identifier: MIT OR Apache-2.0

/**
 * The browser replacement for `@tauri-apps/api/core` and `@tauri-apps/api/event`.
 *
 * It keeps the same call shapes the rest of the UI already uses (`invoke`, `listen`, and a
 * `Channel` with an `onmessage` callback) so the IPC wrappers in `ipc.ts`, `follow.ts`, and
 * `library.ts` only change their import path:
 *
 * - `invoke(command, args?)` → `POST /api/ipc/{command}` with JSON arguments (or the raw bytes
 *   for `add_torrent_file` / `parse_subtitles`). A non-2xx response carrying `{kind, message}`
 *   rejects with that same object, which `isIpcError`/`errorMessage` already understand.
 * - `listen(event, handler)` and `Channel` both read from one shared `EventSource` connected to
 *   `/api/events` (Server-Sent Events). The browser reconnects on its own and the server replays
 *   missed events from `Last-Event-ID`.
 * - A `Channel<T>` gets a fresh id; `invoke` with channel arguments adds `__channel: <id>` so
 *   the Rust side publishes its `Channel::send` messages under that id. Only messages for the
 *   channel id carried in the call reach that channel's `onmessage`.
 */

/** Base URL of the API: same origin in production, or the proxy target in `vite dev`. */
const API_BASE: string =
  (import.meta.env.VITE_API_BASE as string | undefined)?.replace(/\/+$/, '') ?? '';

/** An event as delivered over Server-Sent Events. */
interface BusFrame {
  kind: 'event' | 'channel';
  name?: string;
  channel?: string;
  payload: unknown;
}

/** A listener's target: the backend event name, or a `#channel:<id>` key for Channel messages. */
type Listener = (payload: unknown) => void;

const listeners = new Map<string, Set<Listener>>();
let source: EventSource | null = null;
let connecting = false;
/** Resolves once the shared EventSource has opened (or after a short grace period). */
let opened: Promise<void> | null = null;
let markOpened: (() => void) | null = null;

function keyForEvent(name: string): string {
  return `event:${name}`;
}

function keyForChannel(id: string): string {
  return `channel:${id}`;
}

function addListener(key: string, listener: Listener): () => void {
  let set = listeners.get(key);
  if (set === undefined) {
    set = new Set();
    listeners.set(key, set);
  }
  set.add(listener);
  connect();
  return () => {
    set.delete(listener);
    if (set.size === 0) {
      listeners.delete(key);
    }
  };
}

function dispatch(frame: BusFrame): void {
  if (frame.kind === 'channel') {
    const set = frame.channel === undefined ? undefined : listeners.get(keyForChannel(frame.channel));
    if (set !== undefined) {
      for (const listener of [...set]) {
        listener(frame.payload);
      }
    }
    return;
  }
  const name = frame.name;
  if (name === undefined) {
    return;
  }
  const set = listeners.get(keyForEvent(name));
  if (set !== undefined) {
    for (const listener of [...set]) {
      listener(frame.payload);
    }
  }
}

function connect(): void {
  if (source !== null || connecting || listeners.size === 0 || typeof EventSource === 'undefined') {
    return;
  }
  connecting = true;
  opened = new Promise<void>((resolve) => {
    markOpened = resolve;
  });
  const events = new EventSource(`${API_BASE}/api/events`, { withCredentials: true });
  source = events;
  events.addEventListener('event', (event: MessageEvent<string>) => {
    const parsed = JSON.parse(event.data) as { name: string; payload: unknown };
    dispatch({ kind: 'event', name: parsed.name, payload: parsed.payload });
  });
  events.addEventListener('channel', (event: MessageEvent<string>) => {
    const parsed = JSON.parse(event.data) as { channel: string; payload: unknown };
    dispatch({ kind: 'channel', channel: parsed.channel, payload: parsed.payload });
  });
  events.onopen = () => {
    connecting = false;
    markOpened?.();
    markOpened = null;
  };
  events.onerror = () => {
    connecting = false;
  };
  // No more listeners: let the browser stop reconnecting.
  if (listeners.size === 0) {
    events.close();
    source = null;
    markOpened?.();
    markOpened = null;
  }
}

/** Resolves when the event stream is open, or after `timeoutMs` so a dead stream cannot block. */
function streamReady(timeoutMs = 1500): Promise<void> {
  const current = opened;
  if (current === null) {
    return Promise.resolve();
  }
  return Promise.race([
    current,
    new Promise<void>((resolve) => {
      setTimeout(resolve, timeoutMs);
    }),
  ]);
}

/** The token from `?token=` (or the saved one), so a protected API can be reached. */
function apiToken(): string | null {
  const fromQuery = new URLSearchParams(window.location.search).get('token');
  if (fromQuery !== null && fromQuery.length > 0) {
    sessionStorage.setItem('tp-web-token', fromQuery);
    return fromQuery;
  }
  return sessionStorage.getItem('tp-web-token');
}

function authHeaders(): Record<string, string> {
  const token = apiToken();
  return token === null ? {} : { Authorization: `Bearer ${token}` };
}

function isBytes(value: unknown): value is Uint8Array {
  return value instanceof Uint8Array;
}

/** Calls one backend command. Same shape as Tauri's `invoke`. */
export async function invoke<T>(command: string, args?: Record<string, unknown> | Uint8Array): Promise<T> {
  const url = `${API_BASE}/api/ipc/${encodeURIComponent(command)}`;
  const init: RequestInit = { method: 'POST', headers: { ...authHeaders() } };
  if (isBytes(args)) {
    init.headers = { ...init.headers, 'Content-Type': 'application/octet-stream' };
    init.body = args.slice();
  } else if (args !== undefined) {
    init.headers = { ...init.headers, 'Content-Type': 'application/json' };
    init.body = JSON.stringify(args);
  }
  const response = await fetch(url, init);
  if (!response.ok) {
    let body: unknown = null;
    try {
      body = await response.json();
    } catch {
      // Non-JSON error body: fall through with the status text.
    }
    if (
      typeof body === 'object' &&
      body !== null &&
      'kind' in body &&
      'message' in body &&
      typeof (body as { message: unknown }).message === 'string'
    ) {
      throw body;
    }
    throw new Error(`Request failed (HTTP ${String(response.status)}).`);
  }
  // Commands that return nothing send `null`/`204`; `undefined` matches Tauri's `invoke`.
  if (response.status === 204) {
    return undefined as T;
  }
  const text = await response.text();
  if (text.length === 0) {
    return undefined as T;
  }
  return JSON.parse(text) as T;
}

/** Subscribes to one backend event (Tauri's `listen`): returns a promise of the unlisten fn. */
export function listen<T>(event: string, handler: (event: { payload: T }) => void): Promise<() => void> {
  const unlisten = addListener(keyForEvent(event), (payload) => {
    handler({ payload: payload as T });
  });
  return Promise.resolve(unlisten);
}

/**
 * A typed message channel for commands with an `onReady`/`onProgress` callback (Tauri's
 * `Channel<T>`): the handler the command passes is `onmessage`, and the id is attached to the
 * call as `__channel`.
 */
export class Channel<T> {
  onmessage: (message: T) => void = () => undefined;
  readonly id: string;
  private readonly remove: () => void;
  private readonly ready: Promise<void>;

  constructor() {
    this.id = `c${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;
    this.remove = addListener(keyForChannel(this.id), (payload) => {
      this.onmessage(payload as T);
    });
    this.ready = streamReady();
  }

  /** Waits for the subscription to be live, so the Rust side can publish immediately. */
  async subscribed(): Promise<void> {
    await this.ready;
  }

  /** Closes the channel (after the command settles) so the listener set does not grow. */
  close(): void {
    this.remove();
  }
}

/** Opens a channel and returns it with the arguments object carrying `__channel`. */
export function channelArgs<T>(channel: Channel<T>, args: Record<string, unknown>): Record<string, unknown> {
  return { ...args, __channel: channel.id };
}

/**
 * True when the page is served by the web backend (the normal case). The desktop Tauri build
 * would set `window.__TAURI_INTERNALS__`; the Web UI never uses it.
 */
export function isWebBuild(): boolean {
  return typeof EventSource !== 'undefined';
}
