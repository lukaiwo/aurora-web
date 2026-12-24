<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
<script lang="ts">
  /*
   * The Open page: add a torrent from a magnet link, an http(s) link to a .torrent file, or a
   * .torrent file, and get back to any torrent opened this session.
   */
  import { onMount } from 'svelte';
  import type { TorrentSummary } from '../bindings/TorrentSummary';
  import { isPlayable, readTorrentFile } from '../files';
  import { formatBytes } from '../format';
  import { errorMessage } from '../ipc';
  import { looksLikeLink } from '../search';
  import NetdiskCard from './NetdiskCard.svelte';
  import { isDirectDownloadLink, parseNetdiskLink } from '../links';

  interface Props {
    isTorrentBusy: (source: string, infoHash?: string | null) => boolean;
    error: string | null;
    /** Torrents opened this session, most recent first. */
    torrents: readonly TorrentSummary[];
    onLink: (link: string) => void;
    /** Sends a thunder/http-direct/ed2k/ftp link to the direct downloader. */
    onDirect: (link: string) => void;
    onFile: (bytes: Uint8Array) => void;
    onShow: (torrent: TorrentSummary) => void;
  }

  let { isTorrentBusy, error, torrents, onLink, onDirect, onFile, onShow }: Props = $props();

  let link = $state('');
  const busy = $derived(isTorrentBusy(link.trim()));
  let linkInput: HTMLInputElement | undefined = $state();
  let fileInput: HTMLInputElement | undefined = $state();
  let localError = $state<string | null>(null);
  const netdisk = $derived(parseNetdiskLink(link));

  onMount(() => {
    linkInput?.focus();
  });

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    const trimmed = link.trim();
    if (trimmed === '' || busy) {
      return;
    }
    const disk = parseNetdiskLink(trimmed);
    if (disk !== null) {
      localError = null;
      window.open(disk.url, '_blank', 'noopener,noreferrer');
      return;
    }
    if (!looksLikeLink(trimmed)) {
      localError =
        'Paste a magnet / thunder / ed2k / http(s) / ftp link, or a 百度/夸克 share link.';
      return;
    }
    localError = null;
    if (isDirectDownloadLink(trimmed)) {
      onDirect(trimmed);
      return;
    }
    onLink(trimmed);
  }

  async function chosen(event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) {
      return;
    }
    try {
      const bytes = await readTorrentFile(file);
      localError = null;
      onFile(bytes);
    } catch (reason: unknown) {
      localError = errorMessage(reason);
    }
  }

  const videoCount = (t: TorrentSummary): number => t.files.filter(isPlayable).length;
</script>

<section class="open" aria-labelledby="open-heading">
  <div class="panel">
    <header class="intro">
      <img src="/aurora.svg" alt="" width="48" height="48" />
      <div>
        <h2 id="open-heading" tabindex="-1">Open anything</h2>
        <p>粘贴 magnet、thunder、http(s)、ftp 或网盘分享链接，也可以直接选择 .torrent 文件。</p>
      </div>
    </header>

    <form onsubmit={submit}>
      <label class="sr-only" for="open-link">Magnet link or link to a .torrent file</label>
      <input
        id="open-link"
        bind:this={linkInput}
        type="text"
        bind:value={link}
        placeholder="magnet:?xt=… · thunder://… · https://…/file.torrent"
        autocomplete="off"
        spellcheck="false"
      />
      <button type="submit" class="primary" disabled={busy || link.trim() === ''}>Open</button>
    </form>

    {#if netdisk !== null}
      <NetdiskCard link={netdisk} />
    {/if}

    <div class="file">
      <button type="button" class="secondary" onclick={() => fileInput?.click()}>
        Choose a .torrent file…
      </button>
      <span class="hint">or drop one anywhere on this window</span>
      <input
        bind:this={fileInput}
        type="file"
        accept=".torrent,application/x-bittorrent"
        hidden
        onchange={(event: Event) => void chosen(event)}
      />
    </div>

    <p class="status" aria-live="polite">
      {#if busy}
        Fetching torrent details…
      {:else if localError ?? error}
        <span role="alert">{localError ?? error}</span>
      {/if}
    </p>
  </div>

  {#if torrents.length > 0}
    <h3>Opened this session</h3>
    <ul>
      {#each torrents as torrent (torrent.id)}
        <li>
          <button
            type="button"
            class="torrent"
            onclick={() => {
              onShow(torrent);
            }}
          >
            <span class="name">{torrent.name}</span>
            <span class="meta">
              {formatBytes(torrent.totalLength)} · {videoCount(torrent)} video{videoCount(
                torrent,
              ) === 1
                ? ''
                : 's'}
            </span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .open {
    min-height: 100%;
    box-sizing: border-box;
    padding: 2.6rem clamp(1rem, 5vw, 4rem) 3rem;
  }

  .panel {
    max-width: 62rem;
    margin: 0 auto;
    padding: clamp(1.3rem, 3vw, 2.1rem);
    box-sizing: border-box;
    border: 1px solid transparent;
    border-radius: 2rem;
    background:
      linear-gradient(160deg, rgb(30 50 92 / 52%), rgb(8 15 34 / 64%) 55%, rgb(16 26 54 / 54%)) padding-box,
      linear-gradient(140deg, rgb(255 255 255 / 26%), rgb(94 234 212 / 28%) 28%, rgb(255 255 255 / 5%) 56%, rgb(167 139 250 / 30%))
        border-box;
    box-shadow:
      0 32px 80px -28px rgb(1 4 14 / 80%),
      inset 0 1px 0 rgb(255 255 255 / 9%);
    backdrop-filter: blur(28px) saturate(155%);
  }

  .intro {
    display: flex;
    align-items: center;
    gap: 1rem;
    margin-bottom: 1.5rem;
  }

  .intro img {
    flex: none;
    width: 3.1rem;
    height: 3.1rem;
    border-radius: 1rem;
    filter: drop-shadow(0 10px 22px rgb(56 189 248 / 45%));
  }

  h2 {
    margin: 0;
    font-family: var(--font-display);
    font-size: clamp(1.7rem, 3.6vw, 2.5rem);
    font-weight: 700;
    letter-spacing: -0.03em;
  }

  h2:focus {
    outline: none;
  }

  .intro p {
    margin: 0.35rem 0 0;
    color: var(--text-muted);
    font-size: 0.88rem;
    line-height: 1.5;
  }

  h3 {
    max-width: 62rem;
    margin: 2rem auto 0.6rem;
    color: var(--text-faint);
    font-size: 0.72rem;
    font-weight: 700;
    letter-spacing: 0.14em;
    text-transform: uppercase;
  }

  form {
    display: flex;
    gap: 0.35rem;
    padding: 0.42rem;
    box-sizing: border-box;
    border: 1px solid transparent;
    border-radius: 1.5rem;
    background:
      linear-gradient(160deg, rgb(20 36 70 / 78%), rgb(6 12 28 / 82%)) padding-box,
      linear-gradient(135deg, rgb(255 255 255 / 26%), rgb(94 234 212 / 38%) 30%, rgb(255 255 255 / 6%) 58%, rgb(167 139 250 / 38%))
        border-box;
    box-shadow:
      0 22px 54px -22px rgb(1 4 14 / 80%),
      inset 0 1px 0 rgb(255 255 255 / 8%);
    transition:
      box-shadow 0.2s ease;
  }

  form:focus-within {
    box-shadow:
      0 22px 54px -22px rgb(1 4 14 / 80%),
      0 0 0 5px rgb(94 234 212 / 14%),
      0 0 46px -12px rgb(56 189 248 / 38%),
      inset 0 1px 0 rgb(255 255 255 / 10%);
  }

  input[type='text'] {
    flex: 1;
    min-width: 0;
    padding: 0.8rem 1rem;
    border: 1px solid transparent;
    border-radius: 1.15rem;
    background: transparent;
    color: var(--text);
    font: inherit;
  }

  input[type='text']::placeholder {
    color: rgb(159 178 214 / 68%);
  }

  input[type='text']:focus {
    outline: none;
  }

  button {
    border: none;
    font: inherit;
    cursor: pointer;
  }

  button:disabled {
    cursor: default;
    opacity: 0.45;
  }

  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }

  .primary {
    padding: 0.8rem 1.5rem;
    border-radius: 1.15rem;
    background: linear-gradient(135deg, #99f6e4 0%, #5eead4 30%, #38bdf8 72%, #818cf8 115%);
    color: #03161c;
    font-weight: 700;
    box-shadow:
      0 12px 30px -6px rgb(56 189 248 / 55%),
      inset 0 1px 0 rgb(255 255 255 / 48%);
  }

  .primary:hover:not(:disabled) {
    filter: brightness(1.07);
  }

  .secondary {
    padding: 0.62rem 1.1rem;
    border: 1px solid rgb(255 255 255 / 13%);
    border-radius: 999px;
    background: rgb(255 255 255 / 5%);
    color: var(--text);
    backdrop-filter: blur(12px);
    transition:
      border-color 0.16s ease,
      background 0.16s ease;
  }

  .secondary:hover:not(:disabled) {
    border-color: rgb(94 234 212 / 42%);
    background: rgb(94 234 212 / 10%);
  }

  .file {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    margin-top: 1.1rem;
  }

  .hint {
    color: var(--text-muted);
    font-size: 0.85rem;
  }

  .status {
    min-height: 1.4em;
    margin: 0.7rem 0 0;
    color: var(--text-muted);
    font-size: 0.86rem;
  }

  .status [role='alert'] {
    color: #fda4af;
  }

  ul {
    display: grid;
    gap: 0.55rem;
    max-width: 62rem;
    margin: 0 auto;
    padding: 0;
    list-style: none;
  }

  .torrent {
    display: grid;
    gap: 0.2rem;
    width: 100%;
    padding: 0.85rem 1.1rem;
    box-sizing: border-box;
    border: 1px solid transparent;
    border-radius: 1.15rem;
    background:
      linear-gradient(155deg, rgb(32 52 94 / 46%), rgb(9 16 36 / 56%)) padding-box,
      linear-gradient(140deg, rgb(255 255 255 / 20%), rgb(94 234 212 / 18%) 40%, rgb(167 139 250 / 20%))
        border-box;
    color: var(--text);
    text-align: left;
    backdrop-filter: blur(20px) saturate(145%);
    box-shadow: 0 16px 38px -20px rgb(1 4 14 / 70%), inset 0 1px 0 rgb(255 255 255 / 7%);
    transition:
      transform 0.18s ease,
      box-shadow 0.18s ease;
  }

  .torrent:hover {
    transform: translateY(-1px);
    box-shadow:
      0 22px 44px -20px rgb(1 4 14 / 80%),
      0 0 26px -12px rgb(56 189 248 / 50%),
      inset 0 1px 0 rgb(255 255 255 / 10%);
  }

  .name {
    overflow: hidden;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    color: var(--text-muted);
    font-size: 0.8125rem;
    font-variant-numeric: tabular-nums;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
