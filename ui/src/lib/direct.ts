// SPDX-License-Identifier: MIT OR Apache-2.0

/** Typed client for the gateway's `/api/direct/*` endpoints (aria2-backed downloads). */

export type DirectTaskStatus = 'waiting' | 'active' | 'paused' | 'complete' | 'error';

export interface DirectFile {
  path: string;
  name: string;
  length: number;
  completedLength: number;
}

export interface DirectTask {
  id: string;
  source: string;
  /** 迅雷 (`thunder`) or the protocol itself (`magnet`, `http`, `ftp`). */
  kind: string;
  protocol: string;
  /** The real URL after decoding a thunder:// link. */
  resolved: string;
  title: string;
  status: DirectTaskStatus;
  gid: string | null;
  totalLength: number;
  completedLength: number;
  downloadSpeed: number;
  connections: number;
  error: string | null;
  /** Folder inside the container where this task stores its files. */
  dir: string;
  files: DirectFile[];
  createdAt: number;
  duplicate?: boolean;
}

export interface DirectList {
  tasks: DirectTask[];
  baseDir: string;
  /** Writable target folders offered by the gateway (`AURORA_ALLOWED_DOWNLOAD_DIRS`). */
  allowedDirs: string[];
  aria2Ready: boolean;
  aria2Error: string | null;
}

export interface ResolvedDirectLink {
  link: string;
  source: string;
  kind: string;
  protocol: string;
  resolved: string;
  title: string;
}

export interface DirectResolveResult {
  items: ResolvedDirectLink[];
  netdisk: unknown[];
  errors: { link: string; error: string }[];
}

export class DirectApiError extends Error {
  readonly status: number;

  constructor(message: string, status: number) {
    super(message);
    this.name = 'DirectApiError';
    this.status = status;
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  let response: Response;
  try {
    response = await fetch(`/api/direct/${path}`, {
      headers: { 'Content-Type': 'application/json' },
      ...init,
    });
  } catch {
    throw new DirectApiError('无法连接下载网关（请确认服务已重启到包含网关的版本）。', 0);
  }
  let data: unknown = null;
  try {
    data = await response.json();
  } catch {
    data = null;
  }
  if (!response.ok) {
    const message =
      data !== null &&
      typeof data === 'object' &&
      'error' in data &&
      typeof (data as { error: unknown }).error === 'string'
        ? (data as { error: string }).error
        : `下载请求失败（HTTP ${String(response.status)}）。`;
    throw new DirectApiError(message, response.status);
  }
  return data as T;
}

export function listDirectDownloads(): Promise<DirectList> {
  return request<DirectList>('list');
}

export function addDirectDownload(link: string, dir?: string): Promise<DirectTask> {
  return request<{ task: DirectTask }>('add', {
    method: 'POST',
    body: JSON.stringify(dir ? { link, dir } : { link }),
  }).then((result) => result.task);
}

export function resolveDirectLinks(text: string): Promise<DirectResolveResult> {
  return request<DirectResolveResult>('resolve', {
    method: 'POST',
    body: JSON.stringify({ text }),
  });
}

/** Same-origin URL that streams a remote link through the gateway without storing it. */
export function directProxyUrl(url: string, name?: string): string {
  const query = name ? `url=${encodeURIComponent(url)}&name=${encodeURIComponent(name)}` : `url=${encodeURIComponent(url)}`;
  return `/api/direct/proxy?${query}`;
}

/** Same-origin URL that serves a finished gateway task file to the browser. */
export function directFileUrl(taskId: string, index = 0): string {
  return `/api/direct/file?id=${encodeURIComponent(taskId)}&index=${String(index)}`;
}

export function pauseDirectDownload(id: string): Promise<void> {
  return request<unknown>('pause', {
    method: 'POST',
    body: JSON.stringify({ id }),
  }).then(() => undefined);
}

export function resumeDirectDownload(id: string): Promise<void> {
  return request<unknown>('resume', {
    method: 'POST',
    body: JSON.stringify({ id }),
  }).then(() => undefined);
}

export function removeDirectDownload(id: string): Promise<void> {
  return request<unknown>('remove', {
    method: 'POST',
    body: JSON.stringify({ id }),
  }).then(() => undefined);
}

/** A human label for the task's source protocol. */
export function directKindLabel(task: Pick<DirectTask, 'kind'>): string {
  switch (task.kind) {
    case 'thunder':
      return '迅雷';
    case 'magnet':
      return '磁力';
    case 'ftp':
      return 'FTP';
    case 'http':
      return '直链';
    default:
      return task.kind.toUpperCase();
  }
}

/** A human status label. */
export function directStatusLabel(task: Pick<DirectTask, 'status'>): string {
  switch (task.status) {
    case 'waiting':
      return '排队中';
    case 'active':
      return '下载中';
    case 'paused':
      return '已暂停';
    case 'complete':
      return '已完成';
    case 'error':
      return '失败';
  }
}

/** Progress fraction in [0, 1], or null when the size is not known yet. */
export function directProgress(task: Pick<DirectTask, 'status' | 'totalLength' | 'completedLength'>): number | null {
  if (task.status === 'complete') {
    return 1;
  }
  if (task.totalLength <= 0) {
    return null;
  }
  return Math.min(1, Math.max(0, task.completedLength / task.totalLength));
}
