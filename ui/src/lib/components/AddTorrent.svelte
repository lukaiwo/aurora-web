<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
<script lang="ts">
  /*
   * The search page. It stays mounted while other views are shown, so a search, its results,
   * and the filters are exactly as they were when the user comes back. Each search is kept in
   * a small cache, so Back and Forward move between recent searches without searching again.
   */
  import { onMount, untrack } from 'svelte';
  import {
    cancelSearch,
    errorMessage,
    fetchThumbnails,
    isIpcError,
    prefetchTorrents,
    preloadStatus,
    previewFrame,
    searchTorrentsProgressive,
    type PreloadStatusDto,
    type PreviewFrameDto,
    type SearchResponseDto,
    type SearchResultDto,
  } from '../ipc';
  import { readTorrentFile } from '../files';
  import {
    DEFAULT_FILTERS,
    applyFilters,
    bestPickHidden,
    categoryChoices,
    categoryIds,
    facets,
    type SearchFilters,
  } from '../filters';
  import { evictSearches, normalizeQuery, rememberQuery } from '../recent';
  import {
    looksLikeLink,
    pendingSourcesLabel,
    framePossible,
    prefetchRequests,
    preloadActive,
    searchDelay,
    thumbnailRequests,
    withRecent,
    withRecentEntry,
  } from '../search';
  import Icon from './Icon.svelte';
  import NetdiskCard from './NetdiskCard.svelte';
  import SearchFiltersBar from './SearchFilters.svelte';
  import SearchResults from './SearchResults.svelte';
  import { isDirectDownloadLink, parseNetdiskLink } from '../links';
  import type { QueueEntryState } from '../queue';

  interface Props {
    isTorrentBusy: (source: string, infoHash?: string | null) => boolean;
    error: string | null;
    /** The search to show, from the navigation history; null shows the empty search page. */
    searchId: number | null;
    onLink: (link: string, infoHash?: string | null) => void;
    /** Sends a thunder/http-direct/ed2k/ftp link to the direct downloader. */
    onDirect: (link: string) => void;
    onFile: (bytes: Uint8Array) => void;
    /** Adds a search result and plays it at once: its preloaded file, if known. */
    onPlay?: (magnet: string, fileIndex: number | null, infoHash: string | null) => void;
    /** Adds a search result to the queue: its preloaded file, if known. */
    onQueue?: (result: SearchResultDto, fileIndex: number | null) => void;
    /** Whether a search result's selected video is already in the queue. */
    queuedState?: (result: SearchResultDto, fileIndex: number | null) => QueueEntryState | null;
    /** A new search started (`id`), or the results were cleared (null): a new history entry. */
    onSearch: (id: number | null) => void;
    /** Searches dropped from the cache, so history entries for them can be removed. */
    onForget: (ids: number[]) => void;
    /** Each change puts the cursor in the search box, with its text selected. */
    focusRequest?: number;
  }

  let {
    isTorrentBusy,
    error,
    searchId,
    onLink,
    onDirect,
    onFile,
    onPlay,
    onQueue,
    queuedState,
    onSearch,
    onForget,
    focusRequest = 0,
  }: Props = $props();

  interface Search {
    id: number;
    query: string;
    response: SearchResponseDto | null;
    progress: { completed: number; total: number } | null;
    searching: boolean;
    /** Stopped by the user: later progress is ignored. */
    stopped: boolean;
    error: string | null;
    /** Torznab category ids the search service was asked for (empty: every category). */
    categories: readonly number[];
  }

  let link = $state('');
  const busy = $derived(looksLikeLink(link.trim()) && isTorrentBusy(link.trim()));
  let fileInput: HTMLInputElement | undefined = $state();
  let queryInput: HTMLInputElement | undefined = $state();
  let localError = $state<string | null>(null);
  let searches = $state.raw<Search[]>([]);
  let recent = $state.raw<string[]>([]);
  let filters = $state<SearchFilters>({ ...DEFAULT_FILTERS });
  let preload = $state<PreloadStatusDto | null>(null);
  let preloadTimer: ReturnType<typeof setTimeout> | undefined;
  // Bumped when polling stops, so a check still waiting for its answer does not start a second
  // loop beside the new one.
  let preloadRun = 0;
  let nextId = 1;

  // How often the preload of the best pick is checked, and how many checks may pass after the
  // search ends before the backend reports it (it starts once the pick has held for 2 s, or
  // when the search finishes).
  const PRELOAD_POLL_MS = 700;
  const PRELOAD_START_CHECKS = 5;
  // Searches submitted within this long of the last one sent collapse into the last.
  const SEARCH_GAP_MS = 300;
  // The torrent details of the first results shown are fetched in the background, once the
  // list has held still for a moment, so that Play on any of them starts sooner.
  const PREFETCH_COUNT = 12;
  const PREFETCH_WAIT_MS = 1500;
  // Results (by key) remembered as prefetched (the backend keeps 64 torrents).
  const PREFETCH_REMEMBER = 64;
  let lastSentAt: number | null = null;
  let prefetched = $state.raw<ReadonlySet<string>>(new Set());
  // The info hash of each prefetched result, by key (download-only results learn theirs then).
  let prefetchedHashes = $state.raw<ReadonlyMap<string, string>>(new Map());
  let prefetchKey = '';
  // Thumbnails: a picture from inside each torrent (by key), asked for once its metadata is
  // known, and a frame of the preloaded best pick. Results tried (with or without a picture)
  // are not asked for again.
  const THUMBNAIL_COUNT = 12;
  const THUMBNAIL_WAIT_MS = 800;
  const THUMBNAIL_REMEMBER = 200;
  let thumbnails = $state.raw<ReadonlyMap<string, string>>(new Map());
  let thumbnailsTried: ReadonlySet<string> = new Set();
  let thumbnailKey = '';
  let frame = $state<PreviewFrameDto | null>(null);

  const active = $derived(searches.find((s) => s.id === searchId) ?? null);
  const searching = $derived(active?.searching ?? false);
  const all = $derived(active?.response?.results ?? []);
  const menuIds = $derived(categoryIds(filters.category));
  // A search made in the chosen category was narrowed by the service, whose category labels
  // vary (`TV/Anime`, `5040`); the category is filtered here only for other searches.
  const narrowed = $derived(
    active !== null && menuIds.length > 0 && sameIds(active.categories, menuIds),
  );
  const shown = $derived(applyFilters(all, narrowed ? { ...filters, category: null } : filters));
  const shownResponse = $derived(active?.response ? { ...active.response, results: shown } : null);
  const pickHidden = $derived(bestPickHidden(all, shown));
  // Searching by category: the menu in the search box narrows the results to one category.
  const categories = $derived(categoryChoices(facets(all).categories, filters.category));
  const hasResults = $derived(active !== null && (active.response !== null || active.searching));
  // The best pick so far: the backend preloads it once it has settled, often while the search
  // is still running, so its progress is shown from then on.
  const bestHash = $derived(active?.response?.results.find((r) => r.bestPick)?.infoHash ?? null);
  const pending = $derived(
    searching
      ? pendingSourcesLabel(active?.progress?.completed ?? 0, active?.progress?.total ?? 0)
      : null,
  );
  const netdisk = $derived(parseNetdiskLink(link));

  // Choosing another category searches again in it (or shows that search, if it is cached).
  let shownCategory: string | null = DEFAULT_FILTERS.category;
  $effect(() => {
    const category = filters.category;
    if (category === shownCategory) {
      return;
    }
    shownCategory = category;
    untrack(() => {
      if (active !== null && !sameIds(active.categories, categoryIds(category))) {
        searchAgain(active.query);
      }
    });
  });

  // Showing another search (Back, Forward, or a recent search) puts its words in the box.
  let shownId: number | null = null;
  $effect.pre(() => {
    if (searchId !== shownId) {
      shownId = searchId;
      const s = searches.find((x) => x.id === searchId);
      link = s?.query ?? '';
      localError = null;
    }
  });

  // Follows the best pick's preload; starts over when the search ends, since the final pick
  // may only be preloaded then.
  $effect(() => {
    const hash = bestHash;
    const running = searching;
    untrack(() => {
      if (preload?.infoHash !== hash) {
        preload = null;
      }
    });
    if (hash !== null) {
      void followPreload(hash, running, preloadRun);
    }
    return stopPreloadPolling;
  });

  $effect(() => {
    const requests = prefetchRequests(
      shown,
      PREFETCH_COUNT,
      untrack(() => prefetched),
    );
    const key = requests.map((r) => r.key).join(' ');
    if (key === '' || key === prefetchKey) {
      return;
    }
    // The backend replaces its previous request with this one.
    const timer = setTimeout(
      () => {
        prefetchKey = key;
        void prefetchTorrents(requests, (ready) => {
          prefetched = withRecent(prefetched, ready.key, PREFETCH_REMEMBER);
          prefetchedHashes = withRecentEntry(
            prefetchedHashes,
            ready.key,
            ready.infoHash,
            PREFETCH_REMEMBER,
          );
        }).catch(() => undefined);
      },
      searching ? PREFETCH_WAIT_MS : 0,
    );
    return () => {
      clearTimeout(timer);
    };
  });

  $effect(() => {
    const best = shown.find((r) => r.bestPick);
    const bestReady =
      best !== undefined &&
      preload !== null &&
      preload.infoHash === best.infoHash &&
      preload.phase !== 'resolving';
    const requests = thumbnailRequests(
      shown,
      THUMBNAIL_COUNT,
      prefetchedHashes,
      untrack(() => thumbnailsTried),
      bestReady,
    );
    const key = requests.map((r) => r.key).join(' ');
    if (key === '' || key === thumbnailKey) {
      return;
    }
    // The backend replaces its previous request; results it had not finished come back here.
    const timer = setTimeout(() => {
      thumbnailKey = key;
      void fetchThumbnails(requests, (thumbnail) => {
        thumbnailsTried = withRecent(thumbnailsTried, thumbnail.key, THUMBNAIL_REMEMBER);
        if (thumbnail.dataUrl !== null) {
          thumbnails = withRecentEntry(
            thumbnails,
            thumbnail.key,
            thumbnail.dataUrl,
            THUMBNAIL_REMEMBER,
          );
        }
      }).catch(() => undefined);
    }, THUMBNAIL_WAIT_MS);
    return () => {
      clearTimeout(timer);
    };
  });

  // A frame of the best pick, once its preload (the start of the video) is ready.
  $effect(() => {
    const best = shown.find((r) => r.bestPick);
    const ready =
      best !== undefined &&
      best.infoHash !== null &&
      framePossible(best.quality) &&
      preload?.infoHash === best.infoHash &&
      preload.phase === 'ready';
    if (!ready || untrack(() => frame?.infoHash) === best.infoHash) {
      return;
    }
    void previewFrame()
      .then((preview) => {
        if (preview !== null && preview.infoHash === best.infoHash) {
          frame = preview;
        }
      })
      .catch(() => undefined);
  });

  // Ready to type as soon as the app opens.
  onMount(() => {
    queryInput?.focus();
    return stopPreloadPolling;
  });

  $effect(() => {
    if (focusRequest > 0) {
      queryInput?.focus();
      queryInput?.select();
    }
  });

  function stopPreloadPolling(): void {
    preloadRun += 1;
    clearTimeout(preloadTimer);
    preloadTimer = undefined;
  }

  /**
   * Follows the backend's preload of the best pick until it finishes; while the search runs
   * (`running`), keeps checking until the preload starts.
   */
  async function followPreload(
    infoHash: string,
    running: boolean,
    run: number,
    checks = 0,
  ): Promise<void> {
    let status: PreloadStatusDto | null;
    try {
      status = await preloadStatus();
    } catch {
      return;
    }
    if (run !== preloadRun || bestHash !== infoHash) {
      return;
    }
    const ours = status !== null && status.infoHash === infoHash;
    preload = ours ? status : null;
    if (ours ? preloadActive(status) : running || checks < PRELOAD_START_CHECKS) {
      preloadTimer = setTimeout(() => {
        void followPreload(infoHash, running, run, checks + 1);
      }, PRELOAD_POLL_MS);
    }
  }

  function preloadedFile(result: SearchResultDto): number | null {
    return result.infoHash !== null && preload?.infoHash === result.infoHash
      ? preload.fileIndex
      : null;
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    const trimmed = link.trim();
    if (trimmed.length === 0 || busy) {
      return;
    }
    const disk = parseNetdiskLink(trimmed);
    if (disk !== null) {
      localError = null;
      window.open(disk.url, '_blank', 'noopener,noreferrer');
      return;
    }
    localError = null;
    if (isDirectDownloadLink(trimmed)) {
      onDirect(trimmed);
    } else if (looksLikeLink(trimmed)) {
      onLink(trimmed);
    } else {
      void search(trimmed);
    }
  }

  function update(id: number, change: Partial<Search>): void {
    searches = searches.map((s) => (s.id === id ? { ...s, ...change } : s));
  }

  function isLive(id: number): boolean {
    return searches.some((s) => s.id === id && !s.stopped);
  }

  async function search(words: string): Promise<void> {
    const query = normalizeQuery(words);
    const categories = categoryIds(filters.category);
    // The same words again while they are being searched: nothing to do.
    if (active?.searching && active.query === query && sameIds(active.categories, categories)) {
      return;
    }
    // One search runs at a time: the backend stops the previous one when this one starts.
    if (searches.some((s) => s.searching)) {
      searches = searches.map((s) => (s.searching ? { ...s, searching: false, stopped: true } : s));
    }
    const id = nextId++;
    recent = rememberQuery(recent, query);
    const { kept, dropped } = evictSearches(
      [
        ...searches,
        {
          id,
          query,
          response: null,
          progress: null,
          searching: true,
          stopped: false,
          error: null,
          categories,
        },
      ],
      id,
    );
    searches = kept;
    if (dropped.length > 0) {
      onForget(dropped);
    }
    onSearch(id);
    const wait = searchDelay(lastSentAt, performance.now(), SEARCH_GAP_MS);
    if (wait > 0) {
      await new Promise((resolve) => setTimeout(resolve, wait));
      if (!isLive(id)) {
        return;
      }
    }
    lastSentAt = performance.now();
    try {
      const response = await searchTorrentsProgressive(
        query,
        (progress) => {
          if (isLive(id)) {
            update(id, {
              response: progress.response,
              progress: { completed: progress.completed, total: progress.total },
            });
          }
        },
        categories,
      );
      if (isLive(id)) {
        update(id, { response, searching: false });
      }
    } catch (reason: unknown) {
      // A newer search, or Stop, cancels this one in the backend: its results so far stay.
      const cancelled = isIpcError(reason) && reason.kind === 'cancelled';
      if (cancelled) {
        update(id, { searching: false, stopped: true });
      } else if (isLive(id)) {
        update(id, { error: errorMessage(reason), searching: false });
      }
    }
  }

  /**
   * A recent search, or the same words in another category: shows cached results if that search
   * finished, otherwise searches again.
   */
  function searchAgain(query: string): void {
    const ids = categoryIds(filters.category);
    const cached = [...searches]
      .reverse()
      .find(
        (s) =>
          s.query.toLowerCase() === query.toLowerCase() &&
          sameIds(s.categories, ids) &&
          !s.searching &&
          s.error === null &&
          s.response !== null,
      );
    if (cached) {
      recent = rememberQuery(recent, query);
      onSearch(cached.id);
    } else {
      void search(query);
    }
  }

  function sameIds(a: readonly number[], b: readonly number[]): boolean {
    return a.length === b.length && a.every((id, i) => id === b[i]);
  }

  function stop(): void {
    if (active?.searching === true) {
      update(active.id, { searching: false, stopped: true });
      cancelSearch().catch(() => undefined);
    }
  }

  function clearSearch(): void {
    stop();
    localError = null;
    onSearch(null);
    queryInput?.focus();
  }

  async function readFile(file: File): Promise<void> {
    try {
      const bytes = await readTorrentFile(file);
      localError = null;
      onFile(bytes);
    } catch (reason: unknown) {
      localError = errorMessage(reason);
    }
  }

  function chosen(event: Event): void {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (file) {
      void readFile(file);
    }
  }
</script>

<section class="add" class:has-results={hasResults} aria-label="Search">
  {#if hasResults}
    <div class="mini-brand">
      <img src="/aurora.svg" alt="" width="32" height="32" />
      <h1>Aurora</h1>
    </div>
  {:else}
    <div class="hero">
      <span class="eyebrow"><Icon name="sparkle" size="0.78rem" weight="fill" /> 极光流媒体工作台</span>
      <div class="hero-mark">
        <span class="mark-glow" aria-hidden="true"></span>
        <img src="/aurora.svg" alt="" width="88" height="88" />
      </div>
      <h1>Aurora</h1>
      <p class="tagline">搜索、下载、播放，一站直达。</p>
      <p class="sub">Magnet · 迅雷 · 直链 · 网盘识别，都在一个输入框里。</p>
    </div>
  {/if}

  <form onsubmit={submit} role="search">
    <select
      class="category"
      class:set={filters.category !== null}
      bind:value={filters.category}
      aria-label="Category"
      title="Search in one category"
    >
      <option value={null}>All categories</option>
      {#each categories as choice (choice.value)}
        <option value={choice.value}>
          {choice.value}{all.length > 0 ? ` (${String(choice.count)})` : ''}
        </option>
      {/each}
    </select>
    <input
      bind:this={queryInput}
      type="text"
      bind:value={link}
      placeholder="Search, or paste a magnet / .torrent / thunder link"
      aria-label="Search, or paste a magnet, torrent, thunder or netdisk link"
      autocomplete="off"
      spellcheck="false"
      list={recent.length > 0 ? 'recent-searches' : undefined}
    />
    <button type="submit" disabled={busy || link.trim().length === 0}>
      {looksLikeLink(link) ? 'Open' : 'Search'}
    </button>
    <datalist id="recent-searches">
      {#each recent as query (query)}
        <option value={query}></option>
      {/each}
    </datalist>
  </form>

  {#if netdisk !== null}
    <NetdiskCard link={netdisk} />
  {/if}

  {#if !hasResults}
    <div class="or">
      <button type="button" class="secondary" onclick={() => fileInput?.click()}>
        Open .torrent file
      </button>
      <span class="hint">or drop one anywhere on this window</span>
    </div>
    <ul class="features" aria-label="What Aurora can do">
      <li>
        <span class="f-icon"><Icon name="magnifying-glass" size="1rem" /></span>
        <span><strong>磁力搜索</strong><small>聚合索引 · 按清晰度与做种筛选</small></span>
      </li>
      <li>
        <span class="f-icon"><Icon name="download-simple" size="1rem" /></span>
        <span><strong>迅雷 / 直链</strong><small>thunder 解码 · HTTP / FTP 多线程</small></span>
      </li>
      <li>
        <span class="f-icon"><Icon name="link-simple" size="1rem" /></span>
        <span><strong>网盘识别</strong><small>百度 / 夸克 · 提取码一键复制</small></span>
      </li>
      <li>
        <span class="f-icon"><Icon name="play" size="1rem" weight="fill" /></span>
        <span><strong>边下边播</strong><small>极速起播 · 随意拖动进度条</small></span>
      </li>
    </ul>
    {#if recent.length > 0}
      <div class="recent" role="group" aria-label="Recent searches">
        <span class="hint">Recent:</span>
        {#each recent as query (query)}
          <button
            type="button"
            class="chip"
            onclick={() => {
              searchAgain(query);
            }}>{query}</button
          >
        {/each}
      </div>
    {/if}
  {/if}
  <input
    bind:this={fileInput}
    type="file"
    accept=".torrent,application/x-bittorrent"
    hidden
    onchange={chosen}
  />

  <p class="status" aria-live="polite">
    {#if searching}
      <!-- How many sources are left is shown with the results, out of this live region. -->
      Searching public indexers…
      <button type="button" class="link" onclick={stop}>Stop</button>
    {:else if localError ?? error ?? active?.error}
      <span role="alert">{localError ?? error ?? active?.error}</span>
    {:else if busy}
      Fetching torrent details…
    {:else if active?.response}
      {#if active.stopped}Search stopped ·{/if}
      <button type="button" class="link" onclick={clearSearch}>Clear results</button>
    {/if}
  </p>

  {#if active?.response && all.length > 0}
    <SearchFiltersBar bind:filters results={all} shown={shown.length} bestPickHidden={pickHidden} />
  {/if}

  {#if shownResponse && (shown.length > 0 || all.length === 0)}
    <SearchResults
      response={shownResponse}
      {isTorrentBusy}
      {preload}
      searching={pending}
      {prefetched}
      {thumbnails}
      {frame}
      onAdd={onLink}
      onPlay={onPlay
        ? (result: SearchResultDto) => {
            onPlay(result.link, preloadedFile(result), result.infoHash);
          }
        : undefined}
      onQueue={onQueue
        ? (result: SearchResultDto) => {
            onQueue(result, preloadedFile(result));
          }
        : undefined}
      queuedState={queuedState
        ? (result: SearchResultDto) => queuedState(result, preloadedFile(result))
        : undefined}
    />
  {:else if shownResponse}
    <p class="none">
      None of the {all.length} results match these filters.
      <button
        type="button"
        class="link"
        onclick={() => {
          filters = { ...DEFAULT_FILTERS, sort: filters.sort };
        }}>Reset filters</button
      >
    </p>
  {/if}
</section>

<style>
  .add {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    place-content: center stretch;
    justify-items: center;
    gap: 1.15rem;
    width: 100%;
    min-width: 0;
    min-height: 100%;
    box-sizing: border-box;
    padding: 2.5rem 1.5rem 3rem;
    text-align: center;
    background: radial-gradient(ellipse 60% 42% at 50% 30%, rgb(56 189 248 / 14%), transparent 70%);
  }

  .hero {
    position: relative;
    display: grid;
    justify-items: center;
    gap: 0.5rem;
    margin-bottom: 0.2rem;
  }

  .eyebrow {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.32rem 0.85rem;
    border: 1px solid rgb(153 246 228 / 24%);
    border-radius: 999px;
    background: rgb(94 234 212 / 8%);
    box-shadow: 0 0 0 4px rgb(94 234 212 / 4%);
    color: #b8fff4;
    font-size: 0.72rem;
    font-weight: 600;
    letter-spacing: 0.14em;
  }

  .hero-mark {
    position: relative;
    display: grid;
    place-items: center;
    margin: 0.45rem 0 0.1rem;
  }

  .hero-mark img {
    position: relative;
    z-index: 1;
    display: block;
    width: 5.6rem;
    height: 5.6rem;
    border-radius: 1.7rem;
    filter: drop-shadow(0 18px 40px rgb(56 189 248 / 48%)) drop-shadow(0 0 28px rgb(94 234 212 / 28%));
  }

  .mark-glow {
    position: absolute;
    z-index: 0;
    inset: -45%;
    background: radial-gradient(closest-side, rgb(94 234 212 / 42%), rgb(167 139 250 / 24%) 52%, transparent 76%);
    filter: blur(24px);
  }

  h1 {
    margin: 0;
    font-family: var(--font-display);
    font-size: clamp(3.4rem, 10vw, 6rem);
    font-weight: 700;
    line-height: 0.95;
    letter-spacing: -0.045em;
    background: linear-gradient(100deg, #a7fff2 0%, #67e8f9 32%, #a5b4fc 64%, #f0abfc 100%);
    background-clip: text;
    -webkit-background-clip: text;
    color: transparent;
    filter: drop-shadow(0 12px 46px rgb(94 234 212 / 34%));
  }

  .tagline {
    margin: 0.35rem 0 0;
    color: var(--text);
    font-size: clamp(1rem, 2vw, 1.22rem);
    font-weight: 600;
    letter-spacing: 0.1em;
  }

  .sub {
    margin: 0;
    color: var(--text-muted);
    font-size: 0.85rem;
    letter-spacing: 0.02em;
  }

  .mini-brand {
    display: flex;
    align-items: center;
    gap: 0.55rem;
  }

  .mini-brand img {
    width: 1.9rem;
    height: 1.9rem;
    border-radius: 0.6rem;
    filter: drop-shadow(0 6px 14px rgb(56 189 248 / 45%));
  }

  .mini-brand h1 {
    font-size: clamp(1.6rem, 4vw, 2.2rem);
    letter-spacing: -0.03em;
    filter: none;
  }

  form {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    width: min(46rem, 100%);
    padding: 0.45rem;
    box-sizing: border-box;
    border: 1px solid transparent;
    border-radius: 1.75rem;
    background:
      linear-gradient(160deg, rgb(26 44 82 / 76%), rgb(8 15 34 / 82%)) padding-box,
      linear-gradient(135deg, rgb(255 255 255 / 32%), rgb(94 234 212 / 44%) 28%, rgb(255 255 255 / 6%) 56%, rgb(167 139 250 / 44%))
        border-box;
    box-shadow:
      0 30px 80px -24px rgb(1 4 14 / 85%),
      0 0 0 6px rgb(56 189 248 / 5%),
      inset 0 1px 0 rgb(255 255 255 / 10%);
    backdrop-filter: blur(26px) saturate(155%);
    transition:
      box-shadow 0.22s ease,
      transform 0.22s ease;
  }

  form:focus-within {
    box-shadow:
      0 30px 80px -24px rgb(1 4 14 / 85%),
      0 0 0 5px rgb(94 234 212 / 16%),
      0 0 64px -12px rgb(56 189 248 / 38%),
      inset 0 1px 0 rgb(255 255 255 / 12%);
  }

  input[type='text'] {
    flex: 1;
    min-width: 0;
    padding: 0.82rem 1rem;
    border: 1px solid transparent;
    border-radius: 1.3rem;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 0.98rem;
  }

  input[type='text']::placeholder {
    color: rgb(159 178 214 / 70%);
  }

  input[type='text']::-webkit-calendar-picker-indicator {
    display: none;
  }

  input[type='text']:focus,
  select.category:focus-visible {
    outline: none;
  }

  select.category {
    flex: none;
    max-width: 9.5rem;
    padding: 0 0.7rem 0 0.95rem;
    border: 1px solid transparent;
    border-radius: 1.3rem;
    background: transparent;
    color: var(--text-muted);
    font: inherit;
    font-size: 0.88rem;
    cursor: pointer;
  }

  select.category:hover {
    background: rgb(255 255 255 / 7%);
    color: var(--text);
  }

  select.category option {
    background: #0c1730;
    color: var(--text);
  }

  select.category.set {
    border-color: rgb(94 234 212 / 45%);
    background: rgb(94 234 212 / 8%);
    color: var(--accent);
  }

  button {
    padding: 0.82rem 1.5rem;
    border: none;
    border-radius: 1.3rem;
    background: linear-gradient(135deg, #99f6e4 0%, #5eead4 30%, #38bdf8 72%, #818cf8 115%);
    color: #03161c;
    font: inherit;
    font-weight: 700;
    letter-spacing: 0.01em;
    cursor: pointer;
    box-shadow:
      0 12px 30px -6px rgb(56 189 248 / 55%),
      inset 0 1px 0 rgb(255 255 255 / 48%);
    transition:
      filter 0.16s ease,
      transform 0.16s ease;
  }

  button:hover:not(:disabled) {
    filter: brightness(1.07);
    transform: translateY(-1px);
  }

  button:disabled {
    opacity: 0.45;
    cursor: default;
  }

  button.secondary {
    padding: 0.62rem 1.1rem;
    border: 1px solid rgb(255 255 255 / 12%);
    border-radius: 999px;
    background: rgb(255 255 255 / 5%);
    color: var(--text);
    font-weight: 500;
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 6%);
    backdrop-filter: blur(12px);
  }

  button.secondary:hover:not(:disabled) {
    border-color: rgb(94 234 212 / 40%);
    background: rgb(94 234 212 / 10%);
    filter: none;
    transform: none;
  }

  .features {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 0.6rem;
    width: min(46rem, 100%);
    margin: 0.5rem 0 0;
    padding: 0;
    list-style: none;
    text-align: left;
  }

  .features li {
    display: flex;
    align-items: flex-start;
    gap: 0.55rem;
    padding: 0.7rem 0.75rem;
    border: 1px solid transparent;
    border-radius: 1.05rem;
    background:
      linear-gradient(155deg, rgb(36 58 104 / 40%), rgb(8 15 34 / 48%)) padding-box,
      linear-gradient(140deg, rgb(255 255 255 / 20%), rgb(94 234 212 / 16%) 40%, rgb(167 139 250 / 18%)) border-box;
    box-shadow:
      0 14px 34px -18px rgb(1 4 14 / 70%),
      inset 0 1px 0 rgb(255 255 255 / 7%);
    backdrop-filter: blur(18px) saturate(145%);
    transition:
      transform 0.2s ease,
      box-shadow 0.2s ease;
  }

  .features li:hover {
    transform: translateY(-2px);
    box-shadow:
      0 20px 40px -18px rgb(1 4 14 / 80%),
      0 0 26px -10px rgb(56 189 248 / 45%),
      inset 0 1px 0 rgb(255 255 255 / 10%);
  }

  .f-icon {
    display: grid;
    flex: none;
    place-items: center;
    width: 1.9rem;
    height: 1.9rem;
    border-radius: 0.65rem;
    background: linear-gradient(145deg, rgb(94 234 212 / 24%), rgb(167 139 250 / 20%));
    box-shadow: inset 0 0 0 1px rgb(153 246 228 / 24%);
    color: #99f6e4;
  }

  .features strong {
    display: block;
    color: var(--text);
    font-size: 0.78rem;
    font-weight: 600;
    white-space: nowrap;
  }

  .features small {
    display: block;
    margin-top: 0.14rem;
    color: var(--text-faint);
    font-size: 0.65rem;
    line-height: 1.4;
  }

  .or,
  .recent {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 0.75rem;
  }

  .recent {
    gap: 0.4rem;
    max-width: min(40rem, 90vw);
  }

  button.chip {
    padding: 0.3rem 0.8rem;
    border: 1px solid rgb(255 255 255 / 11%);
    border-radius: 999px;
    background: rgb(255 255 255 / 4%);
    color: var(--text-muted);
    font-size: 0.8125rem;
    font-weight: 400;
    box-shadow: none;
    backdrop-filter: blur(12px);
  }

  button.chip:hover:not(:disabled) {
    border-color: rgb(94 234 212 / 40%);
    background: rgb(94 234 212 / 10%);
    color: var(--text);
    filter: none;
    transform: none;
  }

  .hint {
    color: var(--text-muted);
    font-size: 0.875rem;
  }

  .status {
    min-height: 1.5em;
    margin: 0;
    color: var(--text-muted);
  }

  .status [role='alert'] {
    color: #fda4af;
  }

  .none {
    margin: 0;
    color: var(--text-muted);
  }

  /* With results, the page scrolls from the top instead of centering. */
  .add.has-results {
    place-content: start stretch;
    align-content: start;
    padding-top: 1.8rem;
    padding-bottom: 2.5rem;
    background: none;
  }

  .add.has-results form {
    width: min(64rem, 100%);
    border-radius: 1.4rem;
  }

  button.link {
    padding: 0 0.25rem;
    background: transparent;
    color: var(--accent);
    font-weight: 500;
    text-decoration: underline;
    box-shadow: none;
  }

  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }

  @media (max-width: 720px) {
    .features {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
</style>
