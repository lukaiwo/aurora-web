<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
<script lang="ts">
  /*
   * Direct downloads: 迅雷 thunder:// links, magnet, http(s)/ftp direct links downloaded by the
   * gateway's aria2 process, plus 百度网盘 / 夸克 share-link recognition. The list polls the
   * gateway once a second while this page is visible.
   */
  import { onMount } from 'svelte';
  import Icon from './Icon.svelte';
  import NetdiskCard from './NetdiskCard.svelte';
  import { errorMessage } from '../ipc';
  import { formatBytes } from '../format';
  import {
    addDirectDownload,
    directKindLabel,
    directProgress,
    directStatusLabel,
    listDirectDownloads,
    pauseDirectDownload,
    removeDirectDownload,
    resumeDirectDownload,
    type DirectList,
    type DirectTask,
  } from '../direct';
  import { copyText, linkKind, parseNetdiskLink, type LinkKind } from '../links';
  import type { IconName } from '../icons';

  let listing = $state.raw<DirectList | null>(null);
  let loaded = $state(false);
  let loadError = $state<string | null>(null);
  let input = $state('');
  /** Selected gateway target folder; empty means the default folder. */
  let targetDir = $state('');
  let adding = $state(false);
  let actionError = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let pending = $state<string | null>(null);
  let copiedId = $state<string | null>(null);
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;

  const netdisk = $derived(parseNetdiskLink(input));
  const inputKind: LinkKind = $derived(netdisk !== null ? 'netdisk' : linkKind(input));
  const allowedDirs = $derived(listing?.allowedDirs ?? []);
  const extraDirs = $derived(
    allowedDirs.filter((dir) => dir !== (listing?.baseDir ?? '')),
  );

  $effect(() => {
    if (targetDir !== '' && !allowedDirs.includes(targetDir)) {
      targetDir = '';
    }
  });

  onMount(() => {
    let stopped = false;
    async function refresh(initial: boolean): Promise<void> {
      try {
        const next = await listDirectDownloads();
        if (stopped) {
          return;
        }
        listing = next;
        loadError = null;
      } catch (reason) {
        if (!stopped && (initial || listing === null)) {
          loadError = errorMessage(reason);
        }
      } finally {
        if (!stopped) {
          loaded = true;
        }
      }
    }
    void refresh(true);
    const timer = setInterval(() => void refresh(false), 1000);
    return () => {
      stopped = true;
      clearInterval(timer);
      clearTimeout(copiedTimer);
      clearTimeout(noticeTimer);
    };
  });

  function flash(text: string): void {
    notice = text;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => {
      notice = null;
    }, 2400);
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const text = input.trim();
    if (text === '' || adding || netdisk !== null) {
      return;
    }
    if (inputKind === 'text') {
      actionError = '请输入下载链接：thunder://、magnet:、http(s)://、ftp://，或百度/夸克网盘分享链接。';
      return;
    }
    adding = true;
    actionError = null;
    try {
      const task = await addDirectDownload(text, targetDir || undefined);
      input = '';
      flash(task.duplicate ? `已在下载列表中：${task.title}` : `已添加下载：${task.title}`);
      listing = await listDirectDownloads();
    } catch (reason) {
      actionError = errorMessage(reason);
    } finally {
      adding = false;
    }
  }

  async function act(
    taskId: string,
    action: (id: string) => Promise<void>,
    doneMessage?: string,
  ): Promise<void> {
    if (pending !== null) {
      return;
    }
    pending = taskId;
    actionError = null;
    try {
      await action(taskId);
      if (doneMessage !== undefined) {
        flash(doneMessage);
      }
      listing = await listDirectDownloads();
    } catch (reason) {
      actionError = errorMessage(reason);
    } finally {
      pending = null;
    }
  }

  async function copySource(task: DirectTask): Promise<void> {
    const ok = await copyText(task.resolved);
    if (!ok) {
      return;
    }
    copiedId = task.id;
    clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => {
      if (copiedId === task.id) {
        copiedId = null;
      }
    }, 1800);
  }

  function progressPercent(task: DirectTask): number | null {
    const value = directProgress(task);
    return value === null ? null : Math.round(value * 100);
  }

  function sizeText(task: DirectTask): string {
    if (task.totalLength > 0) {
      return `${formatBytes(task.completedLength)} / ${formatBytes(task.totalLength)}`;
    }
    if (task.completedLength > 0) {
      return formatBytes(task.completedLength);
    }
    return task.status === 'complete' ? '已完成' : '等待获取大小…';
  }

  function taskIcon(task: DirectTask): IconName {
    if (task.status === 'complete') {
      return 'check';
    }
    if (task.status === 'error') {
      return 'warning-circle';
    }
    if (task.protocol === 'magnet') {
      return 'link-simple';
    }
    return 'download-simple';
  }

  function fileSummary(task: DirectTask): string {
    const names = task.files.slice(0, 3).map((file) => file.name);
    const label = names.join(' · ');
    if (task.files.length > 3) {
      return `${label} 等 ${String(task.files.length)} 个文件`;
    }
    return label;
  }
</script>

<section class="downloads" aria-labelledby="downloads-heading">
  <header>
    <div class="heading">
      <span class="head-icon" aria-hidden="true"><Icon name="download-simple" size="1.4rem" weight="fill" /></span>
      <div>
        <h2 id="downloads-heading" tabindex="-1">Downloads</h2>
        <p>迅雷链接、磁力、HTTP/FTP 直链下载；百度网盘 / 夸克分享链接识别。</p>
      </div>
    </div>
    {#if listing}
      <span class="count"><strong>{listing.tasks.length}</strong> 个任务</span>
    {/if}
  </header>

  <form class="add-form" onsubmit={submit}>
    <span class="lead" aria-hidden="true">
      <Icon name="download-simple" size="1.25rem" />
    </span>
    <input
      type="text"
      bind:value={input}
      placeholder="粘贴 thunder://、magnet:、http(s)://、ftp:// 或 百度/夸克 分享链接"
      aria-label="直链下载或网盘分享链接"
      autocomplete="off"
      spellcheck="false"
    />
    {#if extraDirs.length > 0}
      <select
        class="dir-select"
        bind:value={targetDir}
        aria-label="保存目录"
        title={targetDir === '' ? `默认目录：${listing?.baseDir ?? ''}` : `保存到：${targetDir}`}
      >
        <option value="">默认目录</option>
        {#each extraDirs as dir (dir)}
          <option value={dir}>{dir}</option>
        {/each}
      </select>
    {/if}
    <button type="submit" disabled={adding || input.trim() === '' || netdisk !== null}>
      <Icon name="arrow-down" size="1rem" />
      {adding ? '添加中…' : netdisk !== null ? '网盘链接' : '下载'}
    </button>
  </form>

  <p class="supported">
    支持：迅雷 <code>thunder://</code> · 磁力 <code>magnet:</code> · HTTP/FTP 直链 · 百度网盘 /
    夸克网盘链接识别
    <span class="muted">（ed2k 暂不支持）</span>
  </p>

  {#if netdisk !== null}
    <NetdiskCard link={netdisk} />
  {/if}

  {#if notice !== null}
    <p class="notice" role="status">
      <Icon name="check" size="0.95rem" />
      {notice}
    </p>
  {/if}

  {#if actionError !== null}
    <p class="alert" role="alert">
      <Icon name="warning-circle" size="0.95rem" />
      {actionError}
    </p>
  {/if}

  {#if loaded && loadError !== null && listing === null}
    <div class="empty error">
      <Icon name="warning-circle" size="2rem" />
      <p>无法加载下载列表：{loadError}</p>
      <p class="small">请确认服务已包含下载网关（/api/direct）。</p>
    </div>
  {:else if !loaded}
    <div class="empty">
      <Icon name="circle-notch" size="2rem" />
      <p>正在连接下载网关…</p>
    </div>
  {:else if listing !== null}
    {#if !listing.aria2Ready}
      <p class="alert" role="alert">
        <Icon name="warning-circle" size="0.95rem" />
        下载引擎未就绪：{listing.aria2Error ?? 'aria2c 未启动'}
      </p>
    {/if}

    <div class="storage">
      <span><Icon name="folder-simple" size="0.9rem" /> 保存目录</span>
      <code>{listing.baseDir}</code>
    </div>

    {#if listing.tasks.length === 0}
      <div class="empty">
        <Icon name="download-simple" size="2.4rem" class="empty-icon" />
        <p>还没有直链下载任务</p>
        <p class="small">在上方粘贴迅雷链接、magnet、HTTP/FTP 直链，或百度网盘 / 夸克分享链接。</p>
      </div>
    {:else}
      <ul class="tasks">
        {#each listing.tasks as task (task.id)}
          {@const pct = progressPercent(task)}
          {@const running = task.status === 'active' || task.status === 'waiting'}
          <li class="task" class:done={task.status === 'complete'} class:failed={task.status === 'error'}>
            <div class="task-icon" class:complete={task.status === 'complete'} class:failed={task.status === 'error'}>
              <Icon name={taskIcon(task)} size="1.2rem" weight={task.status === 'complete' ? 'fill' : 'regular'} />
            </div>
            <div class="task-main">
              <div class="task-head">
                <div class="titles">
                  <h3 title={task.source}>{task.title}</h3>
                  <div class="meta">
                    <span class="chip kind">{directKindLabel(task)}</span>
                    <span class="status {task.status}">{directStatusLabel(task)}</span>
                    {#if task.status === 'active' && task.downloadSpeed > 0}
                      <span class="speed">↓ {formatBytes(task.downloadSpeed)}/s</span>
                    {/if}
                    <span class="size">{sizeText(task)}</span>
                    {#if task.status === 'active' && pct !== null}
                      <span class="pct">{pct}%</span>
                    {/if}
                  </div>
                </div>
                <div class="actions">
                  {#if running}
                    <button
                      type="button"
                      class="icon-btn"
                      title="暂停下载"
                      aria-label={`暂停 ${task.title}`}
                      disabled={pending === task.id}
                      onclick={() => void act(task.id, pauseDirectDownload)}
                    >
                      <Icon name="pause" size="0.95rem" weight="fill" />
                    </button>
                  {/if}
                  {#if task.status === 'paused'}
                    <button
                      type="button"
                      class="icon-btn"
                      title="继续下载"
                      aria-label={`继续 ${task.title}`}
                      disabled={pending === task.id}
                      onclick={() => void act(task.id, resumeDirectDownload)}
                    >
                      <Icon name="play" size="0.95rem" weight="fill" />
                    </button>
                  {/if}
                  <button
                    type="button"
                    class="icon-btn danger"
                    title="从列表移除（已下载文件保留在保存目录）"
                    aria-label={`移除 ${task.title}`}
                    disabled={pending === task.id}
                    onclick={() =>
                      void act(task.id, removeDirectDownload, '已从列表移除，已下载文件仍保留在保存目录')}
                  >
                    <Icon name="trash" size="0.95rem" />
                  </button>
                </div>
              </div>

              <div
                class="progress"
                class:indeterminate={pct === null && running}
                class:complete={task.status === 'complete'}
                class:failed={task.status === 'error'}
                role="progressbar"
                aria-label="下载进度"
                aria-valuemin="0"
                aria-valuemax="100"
                aria-valuenow={pct === null ? undefined : pct}
              >
                <span style="width: {pct === null ? 30 : pct}%"></span>
              </div>

              {#if task.error !== null && task.error !== ''}
                <p class="task-error" role="alert">
                  <Icon name="warning-circle" size="0.9rem" />
                  {task.error}
                </p>
              {/if}

              <div class="task-foot">
                <span class="path"><code>{task.dir}</code></span>
                {#if task.status === 'complete' && task.files.length > 0}
                  <span class="files" title={fileSummary(task)}>{fileSummary(task)}</span>
                {/if}
                <button type="button" class="link-btn" onclick={() => void copySource(task)}>
                  <Icon name={copiedId === task.id ? 'check' : 'copy'} size="0.82rem" />
                  {copiedId === task.id ? '已复制' : '复制源链接'}
                </button>
              </div>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<style>
  .downloads {
    display: grid;
    gap: 0.9rem;
    align-content: start;
    width: 100%;
    min-height: 100%;
    box-sizing: border-box;
    padding: 2.5rem clamp(1rem, 6vw, 5rem);
    background: transparent;
  }

  header {
    display: flex;
    align-items: end;
    justify-content: space-between;
    gap: 1rem;
    width: min(58rem, 100%);
    margin-bottom: 0.6rem;
  }

  h2 {
    margin: 0;
    font-family: var(--font-display);
    font-size: clamp(1.6rem, 3.5vw, 2.4rem);
    font-weight: 700;
    letter-spacing: -0.025em;
  }

  h2:focus {
    outline: none;
  }

  header p {
    margin: 0.35rem 0 0;
    color: var(--text-muted);
  }

  .count {
    color: var(--text-muted);
    font-size: 0.8rem;
    white-space: nowrap;
  }

  .add-form {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    width: min(58rem, 100%);
    padding: 0.4rem;
    box-sizing: border-box;
    border: 1px solid rgb(226 232 240 / 14%);
    border-radius: 1.5rem;
    background: rgb(13 21 38 / 58%);
    box-shadow:
      0 24px 64px rgb(2 6 23 / 45%),
      inset 0 1px 0 rgb(255 255 255 / 8%);
    backdrop-filter: blur(24px) saturate(150%);
  }

  .lead {
    display: grid;
    place-items: center;
    padding-left: 0.65rem;
    color: var(--accent);
  }

  .add-form input {
    flex: 1;
    min-width: 0;
    padding: 0.8rem 0.6rem;
    border: none;
    background: transparent;
    color: var(--text);
    font: inherit;
  }

  .add-form input::placeholder {
    color: rgb(147 164 196 / 72%);
  }

  .add-form input:focus {
    outline: none;
  }

  .add-form:focus-within {
    border-color: rgb(94 234 212 / 40%);
    box-shadow:
      0 0 0 3px rgb(94 234 212 / 12%),
      0 24px 64px rgb(2 6 23 / 45%);
  }

  .add-form button {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.75rem 1.25rem;
    border: none;
    border-radius: 1.15rem;
    background: linear-gradient(135deg, #5eead4, #38bdf8);
    color: #04131c;
    font: inherit;
    font-weight: 700;
    cursor: pointer;
    box-shadow: 0 10px 26px rgb(56 189 248 / 28%);
  }

  .add-form button:hover:not(:disabled) {
    filter: brightness(1.06);
  }

  .add-form button:disabled {
    cursor: default;
    opacity: 0.45;
  }

  .dir-select {
    flex: none;
    max-width: 13rem;
    padding: 0.6rem 0.75rem;
    border: 1px solid rgb(255 255 255 / 14%);
    border-radius: 1.05rem;
    background: rgb(9 17 36 / 78%);
    color: var(--text);
    font: inherit;
    font-size: 0.82rem;
    text-overflow: ellipsis;
    cursor: pointer;
  }

  .dir-select:focus-visible {
    outline: 2px solid rgb(94 234 212 / 60%);
    outline-offset: 1px;
  }

  @media (max-width: 720px) {
    .add-form {
      flex-wrap: wrap;
    }

    .dir-select {
      order: 3;
      width: calc(100% - 1rem);
      max-width: none;
      margin: 0 0.35rem 0.35rem;
    }
  }

  .supported {
    margin: -0.35rem 0 0.3rem;
    color: var(--text-muted);
    font-size: 0.78rem;
    line-height: 1.6;
  }

  .supported code {
    padding: 0.05rem 0.3rem;
    border-radius: 0.4rem;
    background: rgb(226 232 240 / 8%);
    color: #99f6e4;
    font-size: 0.74rem;
  }

  .muted {
    color: rgb(147 164 196 / 65%);
  }

  .notice,
  .alert {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    width: min(58rem, 100%);
    margin: 0;
    box-sizing: border-box;
    padding: 0.7rem 0.9rem;
    border-radius: 0.95rem;
    font-size: 0.84rem;
    backdrop-filter: blur(18px) saturate(140%);
  }

  .notice {
    border: 1px solid rgb(94 234 212 / 26%);
    background: rgb(13 34 38 / 55%);
    color: #99f6e4;
  }

  .alert {
    border: 1px solid rgb(251 113 133 / 28%);
    background: rgb(45 18 28 / 55%);
    color: #fecdd3;
  }

  .storage {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    color: var(--text-muted);
    font-size: 0.8rem;
  }

  .storage span {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
  }

  .storage code {
    padding: 0.18rem 0.5rem;
    border: 1px solid rgb(226 232 240 / 10%);
    border-radius: 0.55rem;
    background: rgb(8 15 32 / 55%);
    color: #cbd5f5;
    font-size: 0.76rem;
  }

  .empty {
    display: grid;
    justify-items: center;
    gap: 0.35rem;
    width: min(58rem, 100%);
    box-sizing: border-box;
    padding: 3rem 1.5rem;
    border: 1px dashed rgb(226 232 240 / 16%);
    border-radius: 1.2rem;
    background: rgb(13 21 38 / 42%);
    color: var(--text-muted);
    text-align: center;
    backdrop-filter: blur(18px) saturate(140%);
  }

  .empty :global(.empty-icon) {
    margin-bottom: 0.5rem;
    color: rgb(94 234 212 / 70%);
  }

  .empty p {
    margin: 0;
  }

  .empty .small {
    color: rgb(147 164 196 / 70%);
    font-size: 0.8rem;
  }

  .empty.error {
    border-color: rgb(251 113 133 / 28%);
    color: #fecdd3;
  }

  .tasks {
    display: grid;
    gap: 0.6rem;
    width: min(58rem, 100%);
    margin: 0.2rem 0 0;
    padding: 0;
    list-style: none;
  }

  .task {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 0.85rem;
    padding: 0.9rem 1rem;
    border: 1px solid rgb(226 232 240 / 10%);
    border-radius: 1.1rem;
    background: rgb(13 21 38 / 48%);
    backdrop-filter: blur(20px) saturate(145%);
    box-shadow: 0 14px 38px rgb(2 6 23 / 32%);
  }

  .task.done {
    border-color: rgb(94 234 212 / 24%);
  }

  .task.failed {
    border-color: rgb(251 113 133 / 26%);
  }

  .task-icon {
    display: grid;
    place-items: center;
    width: 2.3rem;
    height: 2.3rem;
    border-radius: 0.85rem;
    background: linear-gradient(150deg, rgb(94 234 212 / 16%), rgb(167 139 250 / 12%));
    color: #99f6e4;
    box-shadow: inset 0 0 0 1px rgb(94 234 212 / 18%);
  }

  .task-icon.complete {
    background: linear-gradient(150deg, rgb(94 234 212 / 30%), rgb(56 189 248 / 20%));
    color: #052e2b;
  }

  .task-icon.failed {
    background: rgb(251 113 133 / 16%);
    color: #fda4af;
    box-shadow: inset 0 0 0 1px rgb(251 113 133 / 24%);
  }

  .task-main {
    display: grid;
    gap: 0.45rem;
    min-width: 0;
  }

  .task-head {
    display: flex;
    align-items: start;
    justify-content: space-between;
    gap: 0.75rem;
  }

  .titles {
    min-width: 0;
  }

  h3 {
    overflow: hidden;
    margin: 0;
    font-size: 0.95rem;
    font-weight: 600;
    letter-spacing: -0.01em;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.45rem;
    margin-top: 0.3rem;
    color: var(--text-muted);
    font-size: 0.76rem;
    font-variant-numeric: tabular-nums;
  }

  .chip {
    padding: 0.08rem 0.45rem;
    border-radius: 999px;
    font-size: 0.68rem;
    font-weight: 600;
  }

  .chip.kind {
    background: rgb(167 139 250 / 16%);
    color: #ddd6fe;
  }

  .status {
    font-weight: 600;
  }

  .status.active {
    color: #5eead4;
  }

  .status.waiting {
    color: #7dd3fc;
  }

  .status.paused {
    color: #fde68a;
  }

  .status.complete {
    color: #99f6e4;
  }

  .status.error {
    color: #fda4af;
  }

  .speed {
    color: #99f6e4;
  }

  .pct {
    color: #cbd5f5;
  }

  .actions {
    display: flex;
    flex: none;
    gap: 0.35rem;
  }

  .icon-btn {
    display: grid;
    place-items: center;
    width: 2rem;
    height: 2rem;
    padding: 0;
    border: 1px solid rgb(226 232 240 / 12%);
    border-radius: 0.7rem;
    background: rgb(23 34 58 / 55%);
    color: var(--text);
    cursor: pointer;
    transition:
      border-color 0.16s ease,
      background 0.16s ease;
  }

  .icon-btn:hover:not(:disabled) {
    border-color: rgb(94 234 212 / 38%);
    background: rgb(30 45 75 / 68%);
  }

  .icon-btn.danger:hover:not(:disabled) {
    border-color: rgb(251 113 133 / 42%);
    background: rgb(60 22 34 / 65%);
    color: #fecdd3;
  }

  .icon-btn:disabled {
    cursor: default;
    opacity: 0.45;
  }

  .progress {
    position: relative;
    height: 0.38rem;
    overflow: hidden;
    border-radius: 999px;
    background: rgb(226 232 240 / 9%);
  }

  .progress span {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: linear-gradient(90deg, #5eead4, #38bdf8);
    box-shadow: 0 0 14px rgb(94 234 212 / 45%);
    transition: width 0.45s ease;
  }

  .progress.complete span {
    background: linear-gradient(90deg, #5eead4, #a7f3d0);
  }

  .progress.failed span {
    background: linear-gradient(90deg, #fb7185, #fda4af);
    box-shadow: none;
  }

  .progress.indeterminate span {
    animation: slide 1.4s ease-in-out infinite;
  }

  @keyframes slide {
    0%,
    100% {
      transform: translateX(-25%);
    }

    50% {
      transform: translateX(110%);
    }
  }

  .task-error {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    margin: 0;
    color: #fda4af;
    font-size: 0.78rem;
    line-height: 1.45;
  }

  .task-foot {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.45rem 0.75rem;
    color: rgb(147 164 196 / 78%);
    font-size: 0.74rem;
  }

  .path code {
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: 0.72rem;
  }

  .files {
    overflow: hidden;
    min-width: 0;
    max-width: 26rem;
    color: #cbd5f5;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .link-btn {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    margin-left: auto;
    padding: 0;
    border: none;
    background: none;
    color: var(--text-muted);
    font: inherit;
    font-size: 0.74rem;
    cursor: pointer;
  }

  .link-btn:hover {
    color: #99f6e4;
  }

  @media (prefers-reduced-motion: reduce) {
    .progress.indeterminate span {
      animation: none;
    }
  }

  /* Aurora glass pass */
  .downloads {
    gap: 1rem;
    padding-top: 2.8rem;
  }

  .heading {
    display: flex;
    align-items: center;
    gap: 0.9rem;
  }

  .head-icon {
    display: grid;
    flex: none;
    place-items: center;
    width: 2.9rem;
    height: 2.9rem;
    border-radius: 1rem;
    background: linear-gradient(140deg, #99f6e4, #38bdf8 58%, #818cf8);
    color: #03161c;
    box-shadow:
      0 12px 28px -8px rgb(56 189 248 / 65%),
      inset 0 1px 0 rgb(255 255 255 / 45%);
  }

  h2 {
    background: linear-gradient(100deg, #a7fff2, #7dd3fc 45%, #c4b5fd);
    background-clip: text;
    -webkit-background-clip: text;
    color: transparent;
    filter: drop-shadow(0 8px 26px rgb(56 189 248 / 28%));
  }

  .count {
    padding: 0.3rem 0.8rem;
    border: 1px solid rgb(255 255 255 / 12%);
    border-radius: 999px;
    background: rgb(255 255 255 / 5%);
    color: var(--text-muted);
  }

  .count strong {
    margin-right: 0.2rem;
    color: #b8fff4;
    font-size: 0.95rem;
    font-variant-numeric: tabular-nums;
  }

  .add-form {
    border: 1px solid transparent;
    border-radius: 1.65rem;
    background:
      linear-gradient(160deg, rgb(26 44 82 / 76%), rgb(8 15 34 / 82%)) padding-box,
      linear-gradient(135deg, rgb(255 255 255 / 30%), rgb(94 234 212 / 42%) 28%, rgb(255 255 255 / 6%) 56%, rgb(167 139 250 / 42%))
        border-box;
    box-shadow:
      0 28px 70px -26px rgb(1 4 14 / 85%),
      inset 0 1px 0 rgb(255 255 255 / 10%);
    transition: box-shadow 0.2s ease;
  }

  .add-form:focus-within {
    border-color: transparent;
    box-shadow:
      0 28px 70px -26px rgb(1 4 14 / 85%),
      0 0 0 5px rgb(94 234 212 / 14%),
      0 0 54px -14px rgb(56 189 248 / 40%),
      inset 0 1px 0 rgb(255 255 255 / 12%);
  }

  .add-form input {
    padding: 0.85rem 0.65rem;
  }

  .add-form button {
    padding: 0.8rem 1.35rem;
    border-radius: 1.3rem;
    background: linear-gradient(135deg, #99f6e4 0%, #5eead4 30%, #38bdf8 72%, #818cf8 115%);
    color: #03161c;
    box-shadow:
      0 12px 30px -6px rgb(56 189 248 / 55%),
      inset 0 1px 0 rgb(255 255 255 / 48%);
  }

  .supported code {
    padding: 0.08rem 0.42rem;
    border-radius: 999px;
    background: rgb(94 234 212 / 10%);
    color: #b8fff4;
  }

  .notice,
  .alert {
    border-radius: 1rem;
  }

  .storage code {
    border-color: rgb(255 255 255 / 10%);
    border-radius: 999px;
    background: rgb(6 12 28 / 55%);
    color: #cfe0ff;
  }

  .empty {
    border: 1px dashed rgb(153 246 228 / 20%);
    border-radius: 1.6rem;
    background:
      radial-gradient(ellipse 80% 70% at 50% 0%, rgb(94 234 212 / 9%), transparent 70%),
      rgb(10 18 40 / 44%);
    backdrop-filter: blur(22px) saturate(145%);
  }

  .task {
    padding: 1rem 1.1rem;
    border: 1px solid transparent;
    border-radius: 1.35rem;
    background:
      linear-gradient(155deg, rgb(32 52 94 / 46%), rgb(8 15 34 / 58%) 58%, rgb(15 25 52 / 48%)) padding-box,
      linear-gradient(140deg, rgb(255 255 255 / 20%), rgb(94 234 212 / 18%) 32%, rgb(255 255 255 / 4%) 58%, rgb(167 139 250 / 20%))
        border-box;
    box-shadow:
      0 20px 48px -22px rgb(1 4 14 / 80%),
      inset 0 1px 0 rgb(255 255 255 / 7%);
    backdrop-filter: blur(22px) saturate(150%);
    transition:
      transform 0.18s ease,
      box-shadow 0.18s ease;
  }

  .task:hover {
    transform: translateY(-1px);
    box-shadow:
      0 26px 54px -22px rgb(1 4 14 / 85%),
      0 0 30px -14px rgb(56 189 248 / 45%),
      inset 0 1px 0 rgb(255 255 255 / 10%);
  }

  .task.done,
  .task.failed {
    border-color: transparent;
  }

  .task.done {
    background:
      linear-gradient(155deg, rgb(24 62 78 / 50%), rgb(8 16 34 / 58%) 58%, rgb(14 40 56 / 46%)) padding-box,
      linear-gradient(135deg, rgb(153 246 228 / 50%), rgb(255 255 255 / 6%) 45%, rgb(56 189 248 / 36%)) border-box;
  }

  .task.failed {
    background:
      linear-gradient(155deg, rgb(60 28 46 / 46%), rgb(10 14 32 / 58%) 58%) padding-box,
      linear-gradient(135deg, rgb(251 113 133 / 45%), rgb(255 255 255 / 5%) 45%, rgb(251 113 133 / 22%)) border-box;
  }

  .task-icon {
    width: 2.5rem;
    height: 2.5rem;
    border-radius: 0.9rem;
    background: linear-gradient(145deg, rgb(94 234 212 / 24%), rgb(167 139 250 / 20%));
    color: #99f6e4;
    box-shadow: inset 0 0 0 1px rgb(153 246 228 / 24%);
  }

  .task-icon.complete {
    background: linear-gradient(140deg, #99f6e4, #38bdf8 70%, #818cf8);
    color: #03161c;
    box-shadow:
      0 8px 20px -6px rgb(56 189 248 / 55%),
      inset 0 1px 0 rgb(255 255 255 / 45%);
  }

  h3 {
    font-size: 0.98rem;
    font-weight: 600;
  }

  .chip.kind {
    background: rgb(167 139 250 / 16%);
    color: #ddd6fe;
    box-shadow: inset 0 0 0 1px rgb(196 181 253 / 22%);
  }

  .icon-btn {
    border-radius: 0.8rem;
    background: rgb(255 255 255 / 5%);
  }

  .progress {
    height: 0.42rem;
    background: rgb(255 255 255 / 8%);
  }

  .progress span {
    background: linear-gradient(90deg, #5eead4, #38bdf8 58%, #818cf8);
    box-shadow: 0 0 16px rgb(94 234 212 / 55%);
  }

  .progress.complete span {
    background: linear-gradient(90deg, #99f6e4, #5eead4 60%, #38bdf8);
  }

</style>
