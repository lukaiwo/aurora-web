// SPDX-License-Identifier: MIT OR Apache-2.0

/**
 * Link helpers for domestic download sources: 迅雷 thunder:// links, magnet/ed2k/ftp,
 * direct media URLs, and 百度网盘 / 夸克网盘 share links (recognised + opened, never fetched
 * by the server: those services only allow downloads through their own clients/pages).
 */

export type NetdiskProvider = 'baidu' | 'quark';

export interface NetdiskLink {
  provider: NetdiskProvider;
  /** Display name of the service. */
  name: string;
  /** The share URL found in the text (without surrounding punctuation). */
  url: string;
  /** Extraction code, when the link or the pasted text includes one. */
  code: string | null;
}

export type LinkKind = 'netdisk' | 'thunder' | 'magnet' | 'ed2k' | 'ftp' | 'http' | 'text';

const URL_STOP = /[)\]}>"'，。；：、\s]+$/u;

function trimUrl(url: string): string {
  return url.replace(URL_STOP, '');
}

/** Recognises a 百度网盘 or 夸克网盘 share link (and optional extraction code) in shared text. */
export function parseNetdiskLink(text: string): NetdiskLink | null {
  const value = text.trim();
  if (value === '') {
    return null;
  }
  const patterns: {
    provider: NetdiskProvider;
    name: string;
    pattern: RegExp;
  }[] = [
    {
      provider: 'baidu',
      name: '百度网盘',
      pattern: /https?:\/\/(?:pan|yun)\.baidu\.com\/(?:s\/[0-9A-Za-z_-]+|share\/init\?[^\s，。；：、)\]}]+)/i,
    },
    {
      provider: 'quark',
      name: '夸克网盘',
      pattern: /https?:\/\/pan\.quark\.cn\/s\/[0-9A-Za-z_-]+/i,
    },
  ];
  for (const entry of patterns) {
    const match = entry.pattern.exec(value);
    if (!match) {
      continue;
    }
    const url = trimUrl(match[0]);
    let code: string | null = null;
    try {
      const params = new URL(url).searchParams;
      const fromQuery = params.get('pwd') ?? params.get('password') ?? params.get('code');
      if (fromQuery !== null && /^[0-9A-Za-z]{4}$/.test(fromQuery)) {
        code = fromQuery;
      }
    } catch {
      // Not a parseable URL: fall through to the text code below.
    }
    if (code === null) {
      const codeMatch = /(?:提取码|访问码|提取密码|密码|pwd|code)\s*[:：=]?\s*([0-9A-Za-z]{4})(?![0-9A-Za-z])/i.exec(
        value,
      );
      if (codeMatch?.[1] !== undefined) {
        code = codeMatch[1];
      }
    }
    return { provider: entry.provider, name: entry.name, url, code };
  }
  return null;
}

const MEDIA_EXTENSIONS = new Set([
  'mp4',
  'mkv',
  'avi',
  'mov',
  'flv',
  'wmv',
  'webm',
  'm4v',
  'ts',
  'm2ts',
  'mpg',
  'mpeg',
  'rmvb',
  'rm',
  '3gp',
  'vob',
  'mp3',
  'flac',
  'wav',
  'aac',
  'ogg',
  'm4a',
  'wma',
  'opus',
  'ape',
  'zip',
  'rar',
  '7z',
  'tar',
  'gz',
  'iso',
  'apk',
]);

/** Whether an http(s) URL points straight at a media/archive file rather than a .torrent page. */
export function isDirectFileUrl(text: string): boolean {
  try {
    const url = new URL(text);
    if (url.protocol !== 'http:' && url.protocol !== 'https:') {
      return false;
    }
    const name = decodeURIComponent(url.pathname.split('/').pop() ?? '').toLowerCase();
    const dot = name.lastIndexOf('.');
    return dot > 0 && MEDIA_EXTENSIONS.has(name.slice(dot + 1));
  } catch {
    return false;
  }
}

/** Classifies what the user pasted into a link box. */
export function linkKind(text: string): LinkKind {
  const value = text.trim();
  if (value === '') {
    return 'text';
  }
  if (parseNetdiskLink(value) !== null) {
    return 'netdisk';
  }
  const lower = value.toLowerCase();
  if (lower.startsWith('thunder://')) {
    return 'thunder';
  }
  if (lower.startsWith('magnet:')) {
    return 'magnet';
  }
  if (lower.startsWith('ed2k://')) {
    return 'ed2k';
  }
  if (lower.startsWith('ftp://')) {
    return 'ftp';
  }
  if (lower.startsWith('http://') || lower.startsWith('https://')) {
    return 'http';
  }
  return 'text';
}

/**
 * Whether a link pasted into the main search/Open box should go to the direct downloader:
 * 迅雷 links, ed2k (so the gateway can explain it is unsupported), ftp, or an http(s) URL to
 * a media file. A plain http(s) URL without a media extension still means "a .torrent file",
 * and magnet links keep opening through the torrent engine as before.
 */
export function isDirectDownloadLink(text: string): boolean {
  const kind = linkKind(text);
  if (kind === 'thunder' || kind === 'ed2k' || kind === 'ftp') {
    return true;
  }
  return kind === 'http' && isDirectFileUrl(text.trim());
}

/** Copies text even on plain-HTTP LAN pages, where navigator.clipboard is unavailable. */
export async function copyText(text: string): Promise<boolean> {
  try {
    if (window.isSecureContext && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall through to the textarea selection copy.
  }
  const area = document.createElement('textarea');
  area.value = text;
  area.setAttribute('readonly', '');
  area.style.position = 'fixed';
  area.style.top = '-1000px';
  area.style.opacity = '0';
  document.body.appendChild(area);
  area.select();
  let ok = false;
  try {
    ok = document.execCommand('copy');
  } catch {
    ok = false;
  }
  area.remove();
  return ok;
}
