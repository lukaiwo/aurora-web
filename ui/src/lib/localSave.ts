// SPDX-License-Identifier: MIT OR Apache-2.0

/**
 * Browser-local save helpers: stream a same-origin response straight into a folder the user
 * picked with the File System Access API (Chrome / Edge desktop over HTTPS), remembering the
 * folder handle in IndexedDB. Falls back to a normal browser download elsewhere.
 */

export interface LocalWritable {
  write(chunk: Uint8Array): Promise<void>;
  close(): Promise<void>;
  abort(reason?: unknown): Promise<void>;
}

export interface LocalFileHandle {
  name: string;
  createWritable(options?: { keepExistingData?: boolean }): Promise<LocalWritable>;
}

export interface LocalDirHandle {
  name: string;
  getFileHandle(name: string, options?: { create?: boolean }): Promise<LocalFileHandle>;
  queryPermission?(
    descriptor: { mode: 'read' | 'readwrite' },
  ): Promise<'granted' | 'prompt' | 'denied'>;
  requestPermission?(
    descriptor: { mode: 'read' | 'readwrite' },
  ): Promise<'granted' | 'prompt' | 'denied'>;
}

interface DirectoryPickerWindow extends Window {
  showDirectoryPicker?: (options?: { mode?: 'read' | 'readwrite' }) => Promise<LocalDirHandle>;
}

type WeakPermissionState = 'granted' | 'prompt' | 'denied';

const DB_NAME = 'aurora-local-save';
const STORE_NAME = 'handles';
const DIR_KEY = 'save-directory';

export function supportsDirectoryPicker(): boolean {
  if (typeof window === 'undefined' || window.isSecureContext !== true) return false;
  return typeof (window as DirectoryPickerWindow).showDirectoryPicker === 'function';
}

function openDatabase(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DB_NAME, 1);
    request.onupgradeneeded = () => {
      if (!request.result.objectStoreNames.contains(STORE_NAME)) {
        request.result.createObjectStore(STORE_NAME);
      }
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error('无法打开本地存储'));
  });
}

async function withStore<T>(
  mode: IDBTransactionMode,
  action: (store: IDBObjectStore) => IDBRequest<T>,
): Promise<T> {
  const db = await openDatabase();
  try {
    return await new Promise<T>((resolve, reject) => {
      const tx = db.transaction(STORE_NAME, mode);
      const request = action(tx.objectStore(STORE_NAME));
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error ?? new Error('本地存储操作失败'));
    });
  } finally {
    db.close();
  }
}

async function loadSavedDirectory(): Promise<LocalDirHandle | null> {
  if (typeof indexedDB === 'undefined') {
    return null;
  }
  try {
    const value = await withStore<unknown>('readonly', (store) => store.get(DIR_KEY));
    return value !== null && typeof value === 'object' ? (value as LocalDirHandle) : null;
  } catch {
    return null;
  }
}

async function saveDirectoryHandle(handle: LocalDirHandle): Promise<void> {
  if (typeof indexedDB === 'undefined') {
    return;
  }
  try {
    await withStore('readwrite', (store) => store.put(handle, DIR_KEY));
  } catch {
    // Best-effort persistence: the handle still works for the current session.
  }
}

async function permissionOf(handle: LocalDirHandle): Promise<WeakPermissionState> {
  if (!handle.queryPermission) {
    return 'granted';
  }
  try {
    return await handle.queryPermission({ mode: 'readwrite' });
  } catch {
    return 'denied';
  }
}

/** Returns the remembered folder when the browser already granted write access. */
export async function getGrantedDirectory(): Promise<LocalDirHandle | null> {
  const saved = await loadSavedDirectory();
  if (!saved) {
    return null;
  }
  return (await permissionOf(saved)) === 'granted' ? saved : null;
}

/**
 * Returns the remembered folder (asking for permission if needed) or opens the folder picker.
 * Call from a click handler so the browser allows the gesture. Returns null when cancelled.
 */
export async function chooseLocalDirectory(): Promise<LocalDirHandle | null> {
  const saved = await loadSavedDirectory();
  if (saved) {
    const state = await permissionOf(saved);
    if (state === 'granted') {
      return saved;
    }
    if (state === 'prompt' && saved.requestPermission) {
      try {
        if ((await saved.requestPermission({ mode: 'readwrite' })) === 'granted') {
          return saved;
        }
      } catch {
        // Fall through to the picker.
      }
    }
  }
  const picker = (window as DirectoryPickerWindow).showDirectoryPicker;
  if (!picker) {
    return null;
  }
  try {
    const picked = await picker.call(window, { mode: 'readwrite' });
    await saveDirectoryHandle(picked);
    return picked;
  } catch (reason) {
    if (reason instanceof DOMException && reason.name === 'AbortError') {
      return null;
    }
    throw reason;
  }
}

export function sanitizeFilename(name: string, fallback = 'download.bin'): string {
  const base = name.split(/[\\/]/).pop() ?? '';
  // eslint-disable-next-line no-control-regex
  const cleaned = base.replace(/[\u0000-\u001f<>:"|?*]/g, '_').trim().replace(/[. ]+$/g, '');
  if (cleaned === '' || cleaned === '.' || cleaned === '..') {
    return fallback;
  }
  return cleaned.slice(0, 180);
}

export function filenameFromUrl(url: string, fallback = 'download.bin'): string {
  try {
    const parsed = new URL(url, window.location.origin);
    const last = parsed.pathname.split('/').filter(Boolean).pop() ?? '';
    return sanitizeFilename(decodeURIComponent(last), fallback);
  } catch {
    return fallback;
  }
}

async function availableFilename(directory: LocalDirHandle, name: string): Promise<string> {
  const tryName = async (candidate: string): Promise<string | null> => {
    try {
      await directory.getFileHandle(candidate);
      return null;
    } catch {
      return candidate;
    }
  };
  const direct = await tryName(name);
  if (direct !== null) {
    return direct;
  }
  const dot = name.lastIndexOf('.');
  const stem = dot > 0 ? name.slice(0, dot) : name;
  const extension = dot > 0 ? name.slice(dot) : '';
  for (let index = 1; index < 1000; index += 1) {
    const candidate = await tryName(`${stem} (${String(index)})${extension}`);
    if (candidate !== null) {
      return candidate;
    }
  }
  return `${stem}-${String(Date.now())}${extension}`;
}

export async function responseErrorText(response: Response): Promise<string> {
  try {
    const data: unknown = await response.json();
    if (data !== null && typeof data === 'object' && 'error' in data) {
      const message = (data as { error: unknown }).error;
      if (typeof message === 'string' && message !== '') {
        return message;
      }
    }
  } catch {
    // Not JSON: use the generic message below.
  }
  return `下载失败（HTTP ${String(response.status)}）`;
}

export interface SavedFile {
  name: string;
  bytes: number;
}

function throwIfAborted(signal?: AbortSignal): void {
  if (signal !== undefined && signal.aborted) {
    throw new DOMException('Aborted', 'AbortError');
  }
}

/**
 * Streams a fetch Response into `directory`, reporting bytes written. Aborting `signal` cancels
 * the transfer and discards the partial file.
 */
export async function saveResponseToDirectory(
  directory: LocalDirHandle,
  name: string,
  response: Response,
  onProgress?: (received: number, total: number | null) => void,
  signal?: AbortSignal,
): Promise<SavedFile> {
  const finalName = await availableFilename(directory, sanitizeFilename(name));
  const fileHandle = await directory.getFileHandle(finalName, { create: true });
  const writable = await fileHandle.createWritable();
  const lengthHeader = response.headers.get('Content-Length');
  const total = lengthHeader !== null && /^\d+$/.test(lengthHeader) ? Number(lengthHeader) : null;
  let received = 0;
  try {
    if (response.body === null) {
      const buffer = new Uint8Array(await response.arrayBuffer());
      throwIfAborted(signal);
      await writable.write(buffer);
      received = buffer.byteLength;
      onProgress?.(received, total);
    } else {
      const reader = response.body.getReader();
      try {
        for (;;) {
          throwIfAborted(signal);
          const chunk = await reader.read();
          if (chunk.done) {
            break;
          }
          if (chunk.value.byteLength > 0) {
            await writable.write(chunk.value);
            received += chunk.value.byteLength;
            onProgress?.(received, total);
          }
        }
      } finally {
        reader.releaseLock();
      }
    }
    throwIfAborted(signal);
    await writable.close();
  } catch (reason) {
    try {
      await writable.abort();
    } catch {
      // Ignore abort cleanup errors.
    }
    throw reason;
  }
  return { name: finalName, bytes: received };
}

/** Starts an ordinary browser download (uses the browser's default folder / "ask where to save"). */
export function triggerBrowserDownload(href: string, filename?: string): void {
  const anchor = document.createElement('a');
  anchor.href = href;
  anchor.rel = 'noopener';
  if (filename) {
    anchor.download = filename;
  }
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
}

export function isAbortError(reason: unknown): boolean {
  return (
    (reason instanceof DOMException && reason.name === 'AbortError') ||
    (reason !== null &&
      typeof reason === 'object' &&
      'name' in reason &&
      (reason as { name: unknown }).name === 'AbortError')
  );
}
