<script lang="ts">
  /*
   * Aurora's main navigation: a glass rail at the left, always present (except in fullscreen).
   * Brand mark at the top, Back/Forward, the views, Settings at the bottom.
   */
  import type { ViewName } from '../nav';
  import type { IconName } from '../icons';
  import Icon from './Icon.svelte';

  interface Props {
    current: ViewName;
    canBack: boolean;
    canForward: boolean;
    /** Whether a torrent's file list can be shown. */
    hasTorrent: boolean;
    /** Whether something is playing (or paused) that the player can return to. */
    playing: boolean;
    /** Items waiting in the queue. */
    upcoming: number;
    onBack: () => void;
    onForward: () => void;
    onNavigate: (view: ViewName) => void;
  }

  let {
    current,
    canBack,
    canForward,
    hasTorrent,
    playing,
    upcoming,
    onBack,
    onForward,
    onNavigate,
  }: Props = $props();

  type Item = {
    view: ViewName;
    label: string;
    title: string;
    disabled: boolean;
    icon: IconName;
  };

  const items: Item[] = $derived([
    {
      view: 'search',
      label: 'Search',
      title: 'Search (Ctrl+F)',
      disabled: false,
      icon: 'magnifying-glass',
    },
    {
      view: 'open',
      label: 'Open',
      title: 'Open a link or .torrent file (Ctrl+O)',
      disabled: false,
      icon: 'folder-open',
    },
    {
      view: 'downloads',
      label: 'Downloads',
      title: 'Direct downloads: 迅雷 / magnet / 网盘 links',
      disabled: false,
      icon: 'download-simple',
    },
    {
      view: 'library',
      label: 'Library',
      title: 'Library and watch progress',
      disabled: false,
      icon: 'books',
    },
    {
      view: 'torrent',
      label: 'Files',
      title: hasTorrent ? 'Files of the last opened torrent' : 'Files (open a torrent first)',
      disabled: !hasTorrent,
      icon: 'list-bullets',
    },
    {
      view: 'player',
      label: 'Queue',
      title: playing ? 'Back to the video and its queue' : 'The queue',
      disabled: false,
      icon: 'queue',
    },
  ]);
</script>

<nav class="rail" aria-label="Main">
  <button
    type="button"
    class="brand"
    title="Aurora — home"
    aria-label="Aurora home"
    onclick={() => {
      onNavigate('search');
    }}
  >
    <img src="/aurora.svg" alt="" width="38" height="38" />
    <span class="brand-name">Aurora</span>
  </button>

  <div class="history">
    <button
      type="button"
      class="step"
      aria-label="Back"
      title="Back (Alt+←)"
      disabled={!canBack}
      onclick={onBack}
    >
      <Icon name="caret-left" size="1rem" />
    </button>
    <button
      type="button"
      class="step"
      aria-label="Forward"
      title="Forward (Alt+→)"
      disabled={!canForward}
      onclick={onForward}
    >
      <Icon name="caret-right" size="1rem" />
    </button>
  </div>

  <ul>
    {#each items as item (item.view)}
      <li>
        <button
          type="button"
          class="item"
          class:active={current === item.view}
          aria-current={current === item.view ? 'page' : undefined}
          title={item.title}
          disabled={item.disabled}
          onclick={() => {
            onNavigate(item.view);
          }}
        >
          <span class="icon">
            <Icon name={item.icon} size="1.25rem" weight={current === item.view ? 'fill' : 'regular'} />
            {#if item.view === 'player' && upcoming > 0}
              <span class="badge" aria-hidden="true">{upcoming > 99 ? '99+' : upcoming}</span>
            {/if}
            {#if item.view === 'player' && playing && upcoming === 0}
              <span class="live" aria-hidden="true"></span>
            {/if}
          </span>
          <span class="label">
            {item.label}
            {#if item.view === 'player' && upcoming > 0}
              <span class="sr-only">, {upcoming} to play in the queue</span>
            {/if}
          </span>
        </button>
      </li>
    {/each}
  </ul>

  <button
    type="button"
    class="item settings"
    class:active={current === 'settings'}
    aria-current={current === 'settings' ? 'page' : undefined}
    title="Settings (Ctrl+,)"
    onclick={() => {
      onNavigate('settings');
    }}
  >
    <span class="icon">
      <Icon name="gear-six" size="1.25rem" weight={current === 'settings' ? 'fill' : 'regular'} />
    </span>
    <span class="label">Settings</span>
  </button>
</nav>

<style>
  .rail {
    position: relative;
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: stretch;
    gap: 0.45rem;
    width: 5.1rem;
    padding: 0.85rem 0.45rem 0.75rem;
    box-sizing: border-box;
    overflow-y: auto;
    overflow-x: hidden;
    border-right: 1px solid transparent;
    background:
      linear-gradient(180deg, rgb(12 22 48 / 66%), rgb(5 10 24 / 58%)) padding-box,
      linear-gradient(180deg, rgb(255 255 255 / 16%), rgb(94 234 212 / 14%) 30%, rgb(255 255 255 / 4%) 62%, rgb(167 139 250 / 18%)) border-box;
    backdrop-filter: blur(28px) saturate(160%);
    box-shadow:
      10px 0 44px rgb(1 4 14 / 45%),
      inset 0 1px 0 rgb(255 255 255 / 8%);
  }

  button {
    border: none;
    background: none;
    color: var(--text-muted);
    font: inherit;
    cursor: pointer;
  }

  button:disabled {
    cursor: default;
    opacity: 0.32;
  }

  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }

  .brand {
    display: grid;
    justify-items: center;
    gap: 0.22rem;
    padding: 0.15rem 0 0.5rem;
    margin-bottom: 0.1rem;
    border-radius: 1rem;
    transition: transform 0.2s ease;
  }

  .brand:hover {
    transform: translateY(-1px);
  }

  .brand img {
    display: block;
    width: 2.35rem;
    height: 2.35rem;
    border-radius: 0.8rem;
    filter: drop-shadow(0 8px 18px rgb(56 189 248 / 42%));
  }

  .brand-name {
    font-family: var(--font-display);
    font-size: 0.66rem;
    font-weight: 700;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    background: var(--grad-text);
    background-clip: text;
    -webkit-background-clip: text;
    color: transparent;
  }

  .history {
    display: flex;
    justify-content: center;
    gap: 0.15rem;
    padding: 0.28rem 0.15rem;
    margin-bottom: 0.15rem;
    border-radius: 999px;
    background: rgb(255 255 255 / 4%);
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 6%);
  }

  ul {
    display: grid;
    gap: 0.22rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .step {
    display: inline-flex;
    padding: 0.28rem;
    border-radius: 999px;
    transition:
      color 0.16s ease,
      background 0.16s ease;
  }

  .step:hover:not(:disabled) {
    color: var(--text);
    background: rgb(255 255 255 / 9%);
  }

  .item {
    position: relative;
    display: grid;
    justify-items: center;
    gap: 0.24rem;
    width: 100%;
    padding: 0.58rem 0 0.52rem;
    border-radius: 1.05rem;
    transition:
      background 0.2s ease,
      color 0.2s ease,
      box-shadow 0.2s ease,
      transform 0.2s ease;
  }

  .item:hover:not(:disabled, .active) {
    color: var(--text);
    background: rgb(255 255 255 / 6%);
  }

  .item:active:not(:disabled) {
    transform: scale(0.97);
  }

  .item.active {
    color: #d9fffa;
    background:
      linear-gradient(155deg, rgb(94 234 212 / 26%), rgb(56 189 248 / 16%) 48%, rgb(167 139 250 / 24%))
        padding-box,
      linear-gradient(150deg, rgb(153 246 228 / 70%), rgb(255 255 255 / 12%) 45%, rgb(196 181 253 / 60%))
        border-box;
    border: 1px solid transparent;
    box-shadow:
      0 12px 28px -8px rgb(56 189 248 / 55%),
      inset 0 1px 0 rgb(255 255 255 / 22%);
  }

  .item.active::before {
    position: absolute;
    top: 26%;
    bottom: 26%;
    left: -0.42rem;
    width: 3px;
    border-radius: 999px;
    background: linear-gradient(180deg, #99f6e4, #38bdf8 55%, #c4b5fd);
    box-shadow: 0 0 14px rgb(94 234 212 / 85%);
    content: '';
  }

  .settings {
    margin-top: auto;
  }

  .icon {
    position: relative;
    display: inline-flex;
  }

  .label {
    font-size: 0.64rem;
    font-weight: 600;
    letter-spacing: 0.03em;
  }

  .badge {
    position: absolute;
    top: -0.4rem;
    right: -0.7rem;
    min-width: 0.95rem;
    padding: 0 0.22rem;
    box-sizing: border-box;
    border-radius: 1rem;
    background: linear-gradient(135deg, #99f6e4, #38bdf8);
    color: #03161c;
    font-size: 0.58rem;
    font-weight: 800;
    line-height: 0.95rem;
    text-align: center;
    font-variant-numeric: tabular-nums;
    box-shadow: 0 4px 12px rgb(56 189 248 / 55%);
  }

  .live {
    position: absolute;
    top: -0.2rem;
    right: -0.3rem;
    width: 0.45rem;
    height: 0.45rem;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 10px rgb(94 234 212 / 90%);
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  /* Small windows: icons only. */
  @media (max-width: 640px) {
    .rail {
      width: 3.2rem;
      padding: 0.6rem 0.25rem;
    }

    .brand-name {
      display: none;
    }

    .brand img {
      width: 1.9rem;
      height: 1.9rem;
    }

    .history {
      flex-direction: column;
      align-items: center;
      border-radius: 0.9rem;
    }

    .label {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }

    .item {
      padding: 0.55rem 0;
    }

    .item.active::before {
      left: -0.26rem;
    }
  }
</style>
