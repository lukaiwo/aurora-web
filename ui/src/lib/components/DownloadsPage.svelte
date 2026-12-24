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
    directFileUrl,
    directKindLabel,
    directProgress,
    directProxyUrl,
    directStatusLabel,
    listDirectDownloads,
    pauseDirectDownload,
    removeDirectDownload,
    resolveDirectLinks,
    resumeDirectDownload,
    type DirectList,
    type DirectTask,
  } from '../direct';
  import {
    chooseLocalDirectory,
    filenameFromUrl,
    getGrantedDirectory,
    isAbortError,
    responseErrorText,
    sanitizeFilename,
    saveResponseToDirectory,
    supportsDirectoryPicker,
    triggerBrowserDownload,
    type LocalDirHandle,
  } from '../localSave';
  import { copyText, linkKind, parseNetdiskLink, type LinkKind } from '../links';
  import type { IconName } from '../icons';

  type SaveMode = 'server' | 'local';

  interface LocalJob {
    id: number;
    name: string;
    status: 'downloading' | 'done' | 'error' | 'cancelled';
    received: number;
    total: number | null;
    error?: string;
  }

  let listing = $state.raw<DirectList | null>(null);
  let loaded = $state(false);
  let loadError = $state<string | null>(null);
  let input = $state('');
  /** Selected gateway target folder; empty means the default folder. */
  let targetDir = $state('');
  /** Where a new download is saved: the server gateway or the user's own computer. */
  let mode = $state<SaveMode>('server');
  let pickerSupported = $state(false);
  let localDir = $state.raw<LocalDirHandle | null>(null);
  let pickingDir = $state(false);
  let localError = $state<string | null>(null);
  let localBusy = $state(false);
  let localJobs = $state.raw<LocalJob[]>([]);
  let localController: AbortController | null = null;
  let jobSeq = 0;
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
    pickerSupported = supportsDirectoryPicker();
    if (pickerSupported) {
      void getGrantedDirectory()
        .then((dir) => {
          if (!stopped && dir !== null) {
            localDir = dir;
          }
        })
        .catch(() => undefined);
    }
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

  function setMode(next: SaveMode): void {
    mode = next;
    actionError = null;
    localError = null;
  }

  async function pickLocalDirectory(): Promise<LocalDirHandle | null> {
    if (!pickerSupported || pickingDir) {
      return null;
    }
    pickingDir = true;
    localError = null;
    try {
      const dir = await chooseLocalDirectory();
      if (dir !== null) {
        localDir = dir;
      }
      return dir;
    } catch (reason) {
      localError = `无法选择本机目录：${errorMessage(reason)}`;
      return null;
    } finally {
      pickingDir = false;
    }
  }

  async function ensureLocalDirectory(): Promise<LocalDirHandle | null> {
    if (!pickerSupported) {
      return null;
    }
    if (localDir !== null) {
      return localDir;
    }
    return pickLocalDirectory();
  }

  function createJob(name: string): LocalJob {
    jobSeq += 1;
    const job: LocalJob = {
      id: jobSeq,
      name,
      status: 'downloading',
      received: 0,
      total: null,
    };
    localJobs = [...localJobs.slice(-7), job];
    return job;
  }

  function updateJob(id: number, patch: Partial<LocalJob>): void {
    localJobs = localJobs.map((job) => (job.id === id ? { ...job, ...patch } : job));
  }

  function clearLocalJobs(): void {
    localJobs = [];
  }

  function cancelLocalTransfer(): void {
    localController?.abort();
  }

  async function saveUrlToDirectory(
    url: string,
    fileName: string,
    directory: LocalDirHandle,
    job: LocalJob,
    controller: AbortController,
  ): Promise<void> {
    const response = await fetch(url, { signal: controller.signal });
    if (!response.ok) {
      throw new Error(await responseErrorText(response));
    }
    const saved = await saveResponseToDirectory(
      directory,
      fileName,
      response,
      (received, total) => {
        updateJob(job.id, { received, total });
      },
      controller.signal,
    );
    updateJob(job.id, {
      status: 'done',
      name: saved.name,
      received: saved.bytes,
      total: saved.bytes,
    });
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (mode === 'local') {
      await submitLocal();
      return;
    }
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

  async function submitLocal(): Promise<void> {
    const text = input.trim();
    if (text === '' || localBusy || netdisk !== null) {
      return;
    }
    if (inputKind === 'text') {
      localError = '请输入下载链接：http(s)://、ftp:// 或 thunder://。';
      return;
    }
    const directory = pickerSupported ? await ensureLocalDirectory() : null;
    if (pickerSupported && directory === null) {
      if (localError === null) {
        localError = '请先选择本机保存目录。';
      }
      return;
    }
    localBusy = true;
    localError = null;
    actionError = null;
    const failures: string[] = [];
    let savedCount = 0;
    try {
      const resolved = await resolveDirectLinks(text);
      if (resolved.items.length === 0) {
        localError =
          resolved.errors[0]?.error ??
          (resolved.netdisk.length > 0
            ? '百度/夸克网盘链接只识别分享信息，请打开网盘页面保存。'
            : '未识别到可下载的链接。');
        return;
      }
      let stopped = false;
      for (const item of resolved.items) {
        if (stopped) {
          break;
        }
        if (!/^https?:\/\//i.test(item.resolved) && !/^ftp:\/\//i.test(item.resolved)) {
          failures.push(
            `${item.title || item.resolved}：浏览器无法直接下载 ${item.protocol} 链接，请先“下载到服务器”再点任务上的“保存到本机”`,
          );
          continue;
        }
        const fallback = sanitizeFilename(item.title || 'download.bin');
        const name = filenameFromUrl(item.resolved, fallback);
        const job = createJob(name);
        const controller = new AbortController();
        localController = controller;
        try {
          if (directory !== null) {
            await saveUrlToDirectory(
              directProxyUrl(item.resolved, name),
              name,
              directory,
              job,
              controller,
            );
          } else {
            triggerBrowserDownload(directProxyUrl(item.resolved, name), name);
            updateJob(job.id, { status: 'done' });
          }
          savedCount += 1;
        } catch (reason) {
          if (isAbortError(reason) || controller.signal.aborted) {
            updateJob(job.id, { status: 'cancelled' });
            stopped = true;
          } else {
            const message = errorMessage(reason);
            updateJob(job.id, { status: 'error', error: message });
            failures.push(`${job.name}：${message}`);
          }
        } finally {
          localController = null;
        }
      }
      for (const item of resolved.errors) {
        failures.push(`${item.link}：${item.error}`);
      }
      if (resolved.netdisk.length > 0) {
        failures.push('百度/夸克网盘链接只识别分享信息，不直接下载。');
      }
      if (failures.length > 0) {
        localError = failures.slice(0, 3).join('；');
      }
      if (savedCount > 0) {
        input = '';
        flash(
          directory !== null
            ? `已保存 ${String(savedCount)} 个文件到本机：${directory.name}`
            : `已交给浏览器下载 ${String(savedCount)} 个文件`,
        );
      }
    } catch (reason) {
      localError = errorMessage(reason);
    } finally {
      localBusy = false;
      localController = null;
    }
  }

  async function saveTaskLocal(task: DirectTask): Promise<void> {
    if (task.files.length === 0 || localBusy) {
      return;
    }
    let directory: LocalDirHandle | null = null;
    if (pickerSupported) {
      directory = await ensureLocalDirectory();
      if (directory === null) {
        if (localError === null) {
          localError = '请先选择本机保存目录。';
        }
        return;
      }
    }
    if (directory === null) {
      task.files.forEach((file, index) => {
        setTimeout(
          () => triggerBrowserDownload(directFileUrl(task.id, index), file.name),
          index * 300,
        );
      });
      flash(`已交给浏览器下载 ${String(task.files.length)} 个文件`);
      return;
    }
    localBusy = true;
    localError = null;
    actionError = null;
    const failures: string[] = [];
    let saved = 0;
    try {
      for (let index = 0; index < task.files.length; index += 1) {
        const file = task.files[index];
        if (!file) {
          continue;
        }
        const name = sanitizeFilename(file.name || filenameFromUrl(task.resolved, 'download.bin'));
        const job = createJob(name);
        const controller = new AbortController();
        localController = controller;
        try {
          await saveUrlToDirectory(
            directFileUrl(task.id, index),
            name,
            directory,
            job,
            controller,
          );
          saved += 1;
        } catch (reason) {
          if (isAbortError(reason) || controller.signal.aborted) {
            updateJob(job.id, { status: 'cancelled' });
            break;
          }
          const message = errorMessage(reason);
          updateJob(job.id, { status: 'error', error: message });
          failures.push(`${job.name}：${message}`);
        } finally {
          localController = null;
        }
      }
      if (saved > 0) {
        flash(`已保存 ${String(saved)} 个文件到本机：${directory.name}`);
      }
      if (failures.length > 0) {
        localError = failures.slice(0, 3).join('；');
      }
    } finally {
      localBusy = false;
      localController = null;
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

  <div class="save-mode" role="tablist" aria-label="保存位置">
    <button
      type="button"
      role="tab"
      class:active={mode === 'server'}
      aria-selected={mode === 'server'}
      onclick={() => setMode('server')}
    >
      <Icon name="download-simple" size="0.95rem" />
      下载到服务器
    </button>
    <button
      type="button"
      role="tab"
      class:active={mode === 'local'}
      aria-selected={mode === 'local'}
      onclick={() => setMode('local')}
    >
      <Icon name="folder-open" size="0.95rem" />
      保存到本机
    </button>
  </div>

  {#if mode === 'local'}
    <div class="local-bar">
      {#if !pickerSupported}
        <span class="local-hint">
          <Icon name="warning-circle" size="0.95rem" />
          当前连接无法选择任意目录（需 HTTPS + Chrome/Edge 桌面版），将交给浏览器默认下载；可在浏览器设置中开启“每次下载前询问保存位置”。
        </span>
      {:else if localDir !== null}
        <span class="local-dir">
          <Icon name="folder-open" size="1rem" />
          保存到本机文件夹：<strong title={localDir.name}>{localDir.name}</strong>
        </span>
        <button
          type="button"
          class="pill-btn ghost"
          onclick={() => void pickLocalDirectory()}
          disabled={pickingDir || localBusy}
        >
          {pickingDir ? '选择中…' : '更换目录'}
        </button>
      {:else}
        <span class="local-hint">
          <Icon name="folder-plus" size="0.95rem" />
          选择一个本机文件夹，下载内容会直接流式保存到该目录，不占服务器磁盘。
        </span>
        <button
          type="button"
          class="pill-btn"
          onclick={() => void pickLocalDirectory()}
          disabled={pickingDir || localBusy}
        >
          <Icon name="folder-open" size="0.9rem" />
          {pickingDir ? '选择中…' : '选择本机目录'}
        </button>
      {/if}
    </div>
  {/if}

  <form class="add-form" onsubmit={submit}>
    <span class="lead" aria-hidden="true">
      <Icon name={mode === 'local' ? 'folder-open' : 'download-simple'} size="1.25rem" />
    </span>
    <input
      type="text"
      bind:value={input}
      placeholder={mode === 'local'
        ? '粘贴 http(s)://、ftp:// 或 thunder:// 直链，直接保存到本机'
        : '粘贴 thunder://、magnet:、http(s)://、ftp:// 或 百度/夸克 分享链接'}
      aria-label="直链下载或网盘分享链接"
      autocomplete="off"
      spellcheck="false"
    />
    {#if mode === 'server' && extraDirs.length > 0}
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
    <button
      type="submit"
      disabled={input.trim() === '' || netdisk !== null || (mode === 'local' ? localBusy : adding)}
    >
      <Icon name={mode === 'local' ? 'folder-open' : 'arrow-down'} size="1rem" />
      {mode === 'local'
        ? localBusy
          ? '保存中…'
          : '保存到本机'
        : adding
          ? '添加中…'
          : netdisk !== null
            ? '网盘链接'
            : '下载'}
    </button>
  </form>

  {#if mode === 'local'}
    <p class="supported">
      浏览器直接保存 <code>http(s)://</code> / <code>ftp://</code> / <code>thunder://</code> 直链到本机；
      磁力 / 种子请先“下载到服务器”，完成后点任务上的“保存到本机”。
    </p>
  {:else}
    <p class="supported">
      支持：迅雷 <code>thunder://</code> · 磁力 <code>magnet:</code> · HTTP/FTP 直链 · 百度网盘 /
      夸克网盘链接识别
      <span class="muted">（ed2k 暂不支持）</span>
    </p>
  {/if}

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

  {#if localError !== null}
    <p class="alert" role="alert">
      <Icon name="warning-circle" size="0.95rem" />
      {localError}
    </p>
  {/if}

  {#if localJobs.length > 0}
    <ul class="local-jobs" aria-label="本机保存进度">
      {#each localJobs as job (job.id)}
        {@const pct = job.total !== null && job.total > 0 ? Math.min(100, Math.round((job.received / job.total) * 100)) : null}
        <li class="local-job {job.status}">
          <div class="job-head">
            <span class="job-name" title={job.name}>{job.name}</span>
            <span class="job-status">
              {job.status === 'downloading'
                ? '正在保存到本机…'
                : job.status === 'done'
                  ? '已保存'
                  : job.status === 'cancelled'
                    ? '已取消'
                    : '失败'}
            </span>
            {#if job.status === 'downloading'}
              <button
                type="button"
                class="icon-btn danger"
                title="取消保存"
                aria-label={`取消 ${job.name}`}
                onclick={cancelLocalTransfer}
              >
                <Icon name="x" size="0.85rem" />
              </button>
            {/if}
          </div>
          {#if job.status === 'downloading'}
            <div class="progress" class:indeterminate={pct === null}>
              <span style="width: {pct === null ? 30 : pct}%"></span>
            </div>
            <span class="job-size">
              {job.total !== null
                ? `${formatBytes(job.received)} / ${formatBytes(job.total)}${pct !== null ? ` · ${String(pct)}%` : ''}`
                : formatBytes(job.received)}
            </span>
          {:else if job.status === 'error' && job.error}
            <p class="task-error" role="alert">
              <Icon name="warning-circle" size="0.9rem" />
              {job.error}
            </p>
          {/if}
        </li>
      {/each}
      {#if !localBusy}
        <li class="jobs-foot">
          <button type="button" class="link-btn" onclick={clearLocalJobs}>清空记录</button>
        </li>
      {/if}
    </ul>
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
                <span class="foot-actions">
                  {#if task.status === 'complete' && task.files.length > 0}
                    <button
                      type="button"
                      class="link-btn save-local"
                      title="保存到本机（使用已选目录或浏览器下载）"
                      disabled={localBusy}
                      onclick={() => void saveTaskLocal(task)}
                    >
                      <Icon name="download-simple" size="0.82rem" />
                      {task.files.length > 1 ? `保存到本机（${String(task.files.length)} 个）` : '保存到本机'}
                    </button>
                  {/if}
                  <button type="button" class="link-btn" onclick={() => void copySource(task)}>
                    <Icon name={copiedId === task.id ? 'check' : 'copy'} size="0.82rem" />
                    {copiedId === task.id ? '已复制' : '复制源链接'}
                  </button>
                </span>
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

  .save-mode {
    display: inline-flex;
    align-self: start;
    gap: 0.25rem;
    width: fit-content;
    max-width: 100%;
    padding: 0.28rem;
    border: 1px solid rgb(255 255 255 / 10%);
    border-radius: 999px;
    background: rgb(9 17 36 / 62%);
    backdrop-filter: blur(18px) saturate(140%);
  }

  .save-mode button {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.5rem 0.95rem;
    border: none;
    border-radius: 999px;
    background: transparent;
    color: var(--text-muted);
    font: inherit;
    font-size: 0.82rem;
    font-weight: 600;
    cursor: pointer;
    transition:
      color 0.18s ease,
      background 0.18s ease;
  }

  .save-mode button:hover {
    color: var(--text);
  }

  .save-mode button.active {
    background: linear-gradient(135deg, rgb(94 234 212 / 26%), rgb(56 189 248 / 22%));
    color: #ccfbf1;
    box-shadow: inset 0 0 0 1px rgb(153 246 228 / 32%);
  }

  .local-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem 0.8rem;
    width: min(58rem, 100%);
    box-sizing: border-box;
    padding: 0.65rem 0.9rem;
    border: 1px solid rgb(255 255 255 / 10%);
    border-radius: 1.1rem;
    background: linear-gradient(150deg, rgb(26 44 82 / 42%), rgb(8 15 34 / 55%));
    color: var(--text-muted);
    font-size: 0.8rem;
  }

  .local-hint,
  .local-dir {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    min-width: 0;
    line-height: 1.5;
  }

  .local-dir strong {
    overflow: hidden;
    max-width: 18rem;
    color: #ccfbf1;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pill-btn {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 0.35rem;
    padding: 0.5rem 0.95rem;
    border: none;
    border-radius: 999px;
    background: linear-gradient(135deg, #99f6e4, #38bdf8);
    color: #03161c;
    font: inherit;
    font-size: 0.8rem;
    font-weight: 700;
    cursor: pointer;
    box-shadow: 0 8px 22px -8px rgb(56 189 248 / 55%);
  }

  .pill-btn.ghost {
    border: 1px solid rgb(153 246 228 / 28%);
    background: rgb(94 234 212 / 10%);
    color: #ccfbf1;
    box-shadow: none;
  }

  .pill-btn:disabled {
    cursor: default;
    opacity: 0.5;
  }

  .local-jobs {
    display: grid;
    gap: 0.45rem;
    width: min(58rem, 100%);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .local-job {
    display: grid;
    gap: 0.35rem;
    padding: 0.65rem 0.85rem;
    border: 1px solid rgb(226 232 240 / 10%);
    border-radius: 0.95rem;
    background: rgb(13 21 38 / 48%);
    backdrop-filter: blur(18px) saturate(140%);
  }

  .local-job.done {
    border-color: rgb(94 234 212 / 24%);
  }

  .local-job.error {
    border-color: rgb(251 113 133 / 26%);
  }

  .job-head {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    min-width: 0;
  }

  .job-name {
    overflow: hidden;
    flex: 1;
    color: var(--text);
    font-size: 0.82rem;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .job-status {
    flex: none;
    color: var(--text-muted);
    font-size: 0.72rem;
  }

  .local-job.done .job-status {
    color: #99f6e4;
  }

  .local-job.error .job-status {
    color: #fda4af;
  }

  .job-size {
    color: var(--text-muted);
    font-size: 0.72rem;
    font-variant-numeric: tabular-nums;
  }

  .jobs-foot {
    display: flex;
    justify-content: flex-end;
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

  .foot-actions {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 0.75rem;
    margin-left: auto;
  }

  .link-btn {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    padding: 0;
    border: none;
    background: none;
    color: var(--text-muted);
    font: inherit;
    font-size: 0.74rem;
    cursor: pointer;
  }

  .link-btn:disabled {
    cursor: default;
    opacity: 0.45;
  }

  .link-btn.save-local {
    color: #99f6e4;
  }

  .link-btn:hover:not(:disabled) {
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
