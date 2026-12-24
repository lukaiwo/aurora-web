<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
<script lang="ts">
  /*
   * The Settings page: a section list on the left, grouped cards on the right. Every change is
   * validated as it is made and saved shortly after (merged into one update), with a quiet
   * "Saved" confirmation. Esc or Back returns to the previous screen.
   */
  import { onDestroy, onMount, untrack } from 'svelte';
  import Icon from '../Icon.svelte';
  import {
    errorMessage,
    getSettings,
    secretStatus,
    updateSettings,
    type SecretStatus,
    type Settings,
    type SettingsView,
  } from '../../ipc';
  import {
    createSaver,
    fieldError,
    patchAt,
    validate,
    withPatch,
    type SettingsSection,
  } from '../../settings';
  import AboutSection from './AboutSection.svelte';
  import AdvancedSection from './AdvancedSection.svelte';
  import BandwidthSection from './BandwidthSection.svelte';
  import NetworkSection from './NetworkSection.svelte';
  import PlaybackSection from './PlaybackSection.svelte';
  import SearchSection from './SearchSection.svelte';
  import StorageSection from './StorageSection.svelte';

  interface Props {
    onBack: () => void;
    /** The section shown first. */
    section?: SettingsSection;
    /** Where Back goes, for its label. */
    backLabel?: string;
  }

  let { onBack, section = 'playback', backLabel = 'Back' }: Props = $props();

  type SectionId = SettingsSection;

  const SECTIONS: { id: SectionId; label: string }[] = [
    { id: 'playback', label: 'Playback' },
    { id: 'storage', label: 'Downloads & storage' },
    { id: 'bandwidth', label: 'Bandwidth & sharing' },
    { id: 'search', label: 'Search' },
    { id: 'network', label: 'Network & VPN' },
    { id: 'advanced', label: 'Advanced' },
    { id: 'about', label: 'About' },
  ];

  const RESTART_NAMES: Record<string, string> = {
    'storage.downloadDir': 'download folder',
    'advanced.engine': 'torrent engine',
  };

  let view = $state<SettingsView | null>(null);
  // What the page shows: the saved settings plus changes not yet saved.
  let local = $state<Settings | null>(null);
  let errors = $state<Record<string, string>>({});
  let loadError = $state<string | null>(null);
  let secrets = $state<SecretStatus | null>(null);
  let active = $state<SectionId>(untrack(() => section));
  let toast = $state<{ text: string; error: boolean } | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  let navButtons = $state<HTMLButtonElement[]>([]);

  function showToast(text: string, error = false): void {
    toast = { text, error };
    clearTimeout(toastTimer);
    toastTimer = setTimeout(
      () => {
        toast = null;
      },
      error ? 6000 : 1600,
    );
  }

  function showSaved(next: SettingsView): void {
    view = next;
    local = withPatch(next.settings, saver.pending() ?? {});
  }

  const saver = createSaver({
    save: (patch) => updateSettings(patch),
    onSaved: (next, more) => {
      showSaved(next);
      if (!more) {
        showToast('Saved');
      }
    },
    onError: (reason) => {
      const field = fieldError(reason);
      if (field) {
        errors = { ...errors, [field.field]: field.message };
      }
      showToast(`Not saved: ${field ? field.message : errorMessage(reason)}`, true);
      if (view) {
        showSaved(view);
      }
    },
  });

  function update(path: string, value: unknown): void {
    const problem = validate(path, value);
    if (problem !== null) {
      errors = { ...errors, [path]: problem };
      return;
    }
    if (path in errors) {
      errors = Object.fromEntries(Object.entries(errors).filter(([key]) => key !== path));
    }
    const patch = patchAt(path, value);
    if (local) {
      local = withPatch(local, patch);
    }
    saver.queue(patch);
  }

  function refreshSecrets(): void {
    secretStatus()
      .then((status) => {
        secrets = status;
      })
      .catch(() => undefined);
  }

  // Back (or Escape) waits for the last save; a second press meanwhile must not leave twice.
  let leaving = $state(false);

  async function leave(): Promise<void> {
    if (leaving) {
      return;
    }
    leaving = true;
    try {
      await saver.flush();
      onBack();
    } finally {
      leaving = false;
    }
  }

  function select(id: SectionId): void {
    active = id;
  }

  function onNavKey(event: KeyboardEvent, index: number): void {
    const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (step === 0) {
      return;
    }
    event.preventDefault();
    const next = (index + step + SECTIONS.length) % SECTIONS.length;
    const section = SECTIONS[next];
    if (section) {
      select(section.id);
      navButtons[next]?.focus();
    }
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape' && !event.defaultPrevented) {
      event.preventDefault();
      void leave();
    }
  }

  onMount(() => {
    getSettings()
      .then((next) => {
        view = next;
        local = next.settings;
      })
      .catch((reason: unknown) => {
        loadError = errorMessage(reason);
      });
    refreshSecrets();
  });

  onDestroy(() => {
    void saver.flush();
    clearTimeout(toastTimer);
  });
</script>

<svelte:window onkeydown={onKeydown} />

<div class="page">
  <header>
    <button type="button" class="back" disabled={leaving} onclick={() => void leave()}
      >← {backLabel}</button
    >
    <div class="title-row">
      <span class="head-icon" aria-hidden="true"><Icon name="gear-six" size="1.4rem" weight="fill" /></span>
      <h2>Settings</h2>
    </div>
  </header>
  <div class="layout">
    <nav aria-label="Settings sections">
      <ul>
        {#each SECTIONS as section, i (section.id)}
          <li>
            <button
              type="button"
              bind:this={navButtons[i]}
              class:active={active === section.id}
              aria-current={active === section.id ? 'page' : undefined}
              onclick={() => {
                select(section.id);
              }}
              onkeydown={(event: KeyboardEvent) => {
                onNavKey(event, i);
              }}>{section.label}</button
            >
          </li>
        {/each}
      </ul>
    </nav>
    <div class="content">
      {#if loadError}
        <p class="load-error" role="alert">Settings could not be loaded: {loadError}</p>
      {:else if !view || !local}
        <p class="muted">Loading…</p>
      {:else}
        {#if view.warnings.length > 0}
          <ul class="warnings" role="status">
            {#each view.warnings as warning, i (i)}
              <li>{warning}</li>
            {/each}
          </ul>
        {/if}
        {#if view.restartRequired.length > 0}
          <p class="restart" role="status">
            Restart Aurora to use the new {view.restartRequired
              .map((path) => RESTART_NAMES[path] ?? path)
              .join(' and ')}.
          </p>
        {/if}
        {#if active === 'playback'}
          <PlaybackSection settings={local} {errors} {update} />
        {:else if active === 'storage'}
          <StorageSection settings={local} {view} {errors} {update} onView={showSaved} />
        {:else if active === 'bandwidth'}
          <BandwidthSection settings={local} {errors} {update} />
        {:else if active === 'search'}
          <SearchSection settings={local} {errors} {update} />
        {:else if active === 'network'}
          <NetworkSection
            settings={local}
            {errors}
            {update}
            {secrets}
            onSecrets={(status: SecretStatus) => {
              secrets = status;
            }}
            onView={(next: SettingsView) => {
              showSaved(next);
              refreshSecrets();
            }}
          />
        {:else if active === 'advanced'}
          <AdvancedSection settings={local} {view} {errors} {update} onView={showSaved} />
        {:else}
          <AboutSection />
        {/if}
      {/if}
    </div>
  </div>
  <div class="toast-region" aria-live="polite">
    {#if toast}
      <span class="toast" class:error={toast.error}>{toast.text}</span>
    {/if}
  </div>
</div>

<style>
  .page {
    position: relative;
    box-sizing: border-box;
    height: 100%;
    overflow-y: auto;
    padding: 2rem clamp(1rem, 5vw, 4rem) 3rem;
    background: transparent;
  }

  header {
    max-width: 64rem;
    margin: 0 auto 1.5rem;
  }

  h2 {
    margin: 0.75rem 0 0;
    font-family: var(--font-display);
    font-size: clamp(1.6rem, 3.5vw, 2.4rem);
    font-weight: 700;
    letter-spacing: -0.025em;
  }

  .back {
    padding: 0.35rem 0.8rem;
    border: 1px solid rgb(226 232 240 / 12%);
    border-radius: 999px;
    background: rgb(15 23 42 / 45%);
    color: var(--text-muted);
    font: inherit;
    font-size: 0.85rem;
    cursor: pointer;
    backdrop-filter: blur(12px);
  }

  .back:hover {
    border-color: rgb(94 234 212 / 35%);
    color: var(--text);
  }

  .layout {
    display: grid;
    grid-template-columns: 12rem minmax(0, 1fr);
    gap: 2rem;
    max-width: 64rem;
    margin: 0 auto;
  }

  nav {
    position: sticky;
    top: 0;
    align-self: start;
  }

  nav ul {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  nav button {
    width: 100%;
    padding: 0.55rem 0.85rem;
    border: none;
    border-radius: 0.8rem;
    background: none;
    color: var(--text-muted);
    font: inherit;
    font-size: 0.9rem;
    text-align: left;
    cursor: pointer;
    transition:
      background 0.18s ease,
      color 0.18s ease;
  }

  nav button:hover {
    color: var(--text);
    background: rgb(226 232 240 / 5%);
  }

  nav button.active {
    background: linear-gradient(135deg, rgb(94 234 212 / 16%), rgb(167 139 250 / 12%));
    box-shadow: inset 0 0 0 1px rgb(94 234 212 / 22%);
    color: #ccfbf1;
  }

  .content {
    display: flex;
    flex-direction: column;
    gap: 1.25rem;
    min-width: 0;
  }

  .muted {
    color: var(--text-muted);
  }

  .load-error {
    color: #fda4af;
  }

  .warnings,
  .restart {
    margin: 0;
    padding: 0.75rem 1rem;
    border-radius: 0.6rem;
    background: rgb(94 234 212 / 8%);
    font-size: 0.85rem;
    line-height: 1.45;
  }

  .warnings {
    padding-left: 2rem;
  }

  .toast-region {
    position: fixed;
    right: 1.5rem;
    bottom: 2.75rem;
    pointer-events: none;
  }

  .toast {
    display: inline-block;
    padding: 0.4rem 0.9rem;
    border-radius: 999px;
    background: rgb(17 25 46 / 92%);
    box-shadow: 0 4px 18px rgb(0 0 0 / 35%);
    color: var(--text-muted);
    font-size: 0.8rem;
    animation: fade-in 150ms ease;
  }

  .toast.error {
    color: #fda4af;
  }

  @keyframes fade-in {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .toast {
      animation: none;
    }
  }

  @media (width < 760px) {
    .layout {
      grid-template-columns: 1fr;
      gap: 1rem;
    }

    nav {
      position: static;
      overflow-x: auto;
    }

    nav ul {
      flex-direction: row;
    }

    nav button {
      white-space: nowrap;
    }
  }

  /* Shared by the section components. */
  .page :global(.card) {
    padding: 1.25rem 1.5rem;
    border: 1px solid rgb(226 232 240 / 10%);
    border-radius: 1.2rem;
    background: rgb(13 21 38 / 46%);
    box-shadow:
      0 18px 50px rgb(2 6 23 / 28%),
      inset 0 1px 0 rgb(255 255 255 / 6%);
    backdrop-filter: blur(22px) saturate(140%);
  }

  .page :global(.card h3) {
    margin: 0 0 0.75rem;
    font-family: var(--font-display);
    font-size: 1.25rem;
    font-weight: 400;
  }

  .page :global(.card h4) {
    margin: 1rem 0 0.25rem;
    color: var(--text-muted);
    font-size: 0.75rem;
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  .page :global(.card h3 + h4) {
    margin-top: 0;
  }

  .page :global(input[type='text']),
  .page :global(input[type='number']),
  .page :global(input[type='password']),
  .page :global(select) {
    box-sizing: border-box;
    padding: 0.4rem 0.6rem;
    border: 1px solid rgb(226 232 240 / 10%);
    border-radius: 0.45rem;
    background: rgb(0 0 0 / 25%);
    color: var(--text);
    font: inherit;
    font-size: 0.9rem;
  }

  .page :global(input:disabled),
  .page :global(select:disabled) {
    opacity: 0.5;
  }

  .page :global(input[aria-invalid='true']) {
    border-color: rgb(253 164 175 / 70%);
  }

  .page :global(input:focus-visible),
  .page :global(select:focus-visible),
  .page :global(button:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }

  .page :global(input.wide) {
    width: min(22rem, 100%);
  }

  .page :global(input.number) {
    width: 6.5rem;
    font-variant-numeric: tabular-nums;
  }

  .page :global(.unit) {
    color: var(--text-muted);
    font-size: 0.85rem;
  }

  .page :global(label.inline) {
    display: inline-flex;
    gap: 0.4rem;
    align-items: center;
    color: var(--text-muted);
    font-size: 0.85rem;
    cursor: pointer;
  }

  .page :global(.card button:not([role='switch'])) {
    padding: 0.4rem 0.85rem;
    border: 1px solid rgb(226 232 240 / 12%);
    border-radius: 0.45rem;
    background: rgb(226 232 240 / 4%);
    color: var(--text);
    font: inherit;
    font-size: 0.85rem;
    cursor: pointer;
  }

  .page :global(.card button:not([role='switch']):hover:not(:disabled)) {
    background: rgb(226 232 240 / 8%);
  }

  .page :global(.card button:disabled) {
    cursor: default;
    opacity: 0.5;
  }

  .page :global(.card button.primary) {
    border-color: transparent;
    background: var(--accent);
    color: #04131c;
  }

  .page :global(.card button.primary:hover:not(:disabled)) {
    background: #a5b4fc;
  }

  .page :global(.card button.danger) {
    border-color: transparent;
    background: #f43f5e;
    color: #f8fbff;
  }

  .page :global(.card button.danger-quiet) {
    color: #fda4af;
  }

  .page :global(.note) {
    margin: 0.5rem 0 0;
    color: var(--text-muted);
    font-size: 0.85rem;
  }

  .page :global(code) {
    font-family: ui-monospace, 'Cascadia Mono', Consolas, monospace;
    font-size: 0.85em;
  }

  /* Aurora glass pass */
  header {
    max-width: 66rem;
    margin: 0 auto 1.7rem;
  }

  .title-row {
    display: flex;
    align-items: center;
    gap: 0.8rem;
    margin-top: 0.8rem;
  }

  .head-icon {
    display: grid;
    flex: none;
    place-items: center;
    width: 2.8rem;
    height: 2.8rem;
    border-radius: 0.95rem;
    background: linear-gradient(140deg, #99f6e4, #38bdf8 58%, #818cf8);
    color: #03161c;
    box-shadow:
      0 12px 28px -8px rgb(56 189 248 / 65%),
      inset 0 1px 0 rgb(255 255 255 / 45%);
  }

  h2 {
    margin: 0;
    font-size: clamp(1.8rem, 3.8vw, 2.6rem);
    background: linear-gradient(100deg, #a7fff2, #7dd3fc 45%, #c4b5fd);
    background-clip: text;
    -webkit-background-clip: text;
    color: transparent;
    filter: drop-shadow(0 8px 26px rgb(56 189 248 / 26%));
  }

  .back {
    padding: 0.38rem 0.9rem;
    border: 1px solid rgb(255 255 255 / 12%);
    border-radius: 999px;
    background: rgb(255 255 255 / 5%);
    color: var(--text-muted);
    backdrop-filter: blur(12px);
    transition:
      border-color 0.16s ease,
      background 0.16s ease,
      color 0.16s ease;
  }

  .back:hover {
    border-color: rgb(94 234 212 / 38%);
    background: rgb(94 234 212 / 8%);
    color: var(--text);
  }

  .layout {
    grid-template-columns: 13rem minmax(0, 1fr);
    gap: 1.5rem;
    max-width: 66rem;
  }

  nav {
    padding: 0.45rem;
    border: 1px solid transparent;
    border-radius: 1.35rem;
    background:
      linear-gradient(165deg, rgb(22 38 72 / 58%), rgb(8 15 34 / 62%)) padding-box,
      linear-gradient(140deg, rgb(255 255 255 / 20%), rgb(94 234 212 / 16%) 35%, rgb(255 255 255 / 4%) 60%, rgb(167 139 250 / 18%))
        border-box;
    box-shadow:
      0 22px 50px -26px rgb(1 4 14 / 75%),
      inset 0 1px 0 rgb(255 255 255 / 7%);
    backdrop-filter: blur(22px) saturate(150%);
  }

  nav ul {
    gap: 0.2rem;
  }

  nav button {
    padding: 0.6rem 0.9rem;
    border-radius: 0.85rem;
    font-size: 0.88rem;
    transition:
      background 0.16s ease,
      color 0.16s ease,
      box-shadow 0.16s ease;
  }

  nav button:hover {
    background: rgb(255 255 255 / 5%);
  }

  nav button.active {
    background: linear-gradient(140deg, rgb(94 234 212 / 22%), rgb(56 189 248 / 13%) 50%, rgb(167 139 250 / 20%));
    box-shadow:
      inset 0 0 0 1px rgb(153 246 228 / 28%),
      0 10px 24px -12px rgb(56 189 248 / 55%);
    color: #d9fffa;
    font-weight: 600;
  }

  .page :global(.card) {
    padding: 1.5rem 1.65rem;
    border: 1px solid transparent;
    border-radius: 1.6rem;
    background:
      linear-gradient(160deg, rgb(30 50 92 / 48%), rgb(8 15 34 / 60%) 56%, rgb(15 25 52 / 50%)) padding-box,
      linear-gradient(140deg, rgb(255 255 255 / 24%), rgb(94 234 212 / 22%) 30%, rgb(255 255 255 / 5%) 58%, rgb(167 139 250 / 24%))
        border-box;
    box-shadow:
      0 28px 64px -28px rgb(1 4 14 / 80%),
      inset 0 1px 0 rgb(255 255 255 / 8%);
    backdrop-filter: blur(26px) saturate(155%);
  }

  .page :global(.card h3) {
    margin-bottom: 0.9rem;
    font-size: 1.35rem;
    font-weight: 600;
    letter-spacing: -0.015em;
  }

  .page :global(.card h4) {
    color: var(--text-faint);
    font-size: 0.7rem;
    font-weight: 700;
    letter-spacing: 0.13em;
  }

  .page :global(input[type='text']),
  .page :global(input[type='number']),
  .page :global(input[type='password']),
  .page :global(select) {
    padding: 0.48rem 0.7rem;
    border: 1px solid rgb(255 255 255 / 11%);
    border-radius: 0.75rem;
    background: rgb(4 9 22 / 45%);
    transition:
      border-color 0.16s ease,
      box-shadow 0.16s ease;
  }

  .page :global(input:focus-visible),
  .page :global(select:focus-visible) {
    border-color: rgb(94 234 212 / 55%);
    box-shadow: 0 0 0 3px rgb(94 234 212 / 14%);
    outline: none;
  }

  .page :global(.card button:not([role='switch'])) {
    padding: 0.42rem 0.9rem;
    border: 1px solid rgb(255 255 255 / 13%);
    border-radius: 999px;
    background: rgb(255 255 255 / 5%);
    transition:
      background 0.16s ease,
      border-color 0.16s ease;
  }

  .page :global(.card button:not([role='switch']):hover:not(:disabled)) {
    border-color: rgb(94 234 212 / 40%);
    background: rgb(94 234 212 / 9%);
  }

  .page :global(.card button.primary) {
    border-color: transparent;
    background: linear-gradient(135deg, #99f6e4 0%, #5eead4 30%, #38bdf8 72%, #818cf8 115%);
    color: #03161c;
    font-weight: 700;
    box-shadow:
      0 10px 26px -6px rgb(56 189 248 / 55%),
      inset 0 1px 0 rgb(255 255 255 / 45%);
  }

  .page :global(.card button.primary:hover:not(:disabled)) {
    background: linear-gradient(135deg, #b2fff1 0%, #6ff2de 30%, #4fc9fb 72%, #969ffb 115%);
    color: #03161c;
  }

  .page :global(.card button.danger) {
    background: linear-gradient(135deg, #fb7185, #f43f5e);
    color: #fff5f7;
  }

  .page :global(.card button.danger:hover:not(:disabled)) {
    background: linear-gradient(135deg, #fda4af, #fb7185);
  }

  .page :global(.card button.danger-quiet) {
    background: transparent;
    color: #fda4af;
  }

  .toast {
    padding: 0.45rem 1rem;
    border: 1px solid rgb(255 255 255 / 12%);
    background: linear-gradient(160deg, rgb(24 42 78 / 94%), rgb(8 15 34 / 96%));
    box-shadow:
      0 10px 26px rgb(1 4 14 / 50%),
      inset 0 1px 0 rgb(255 255 255 / 8%);
    color: var(--text);
  }

  .warnings,
  .restart {
    border: 1px solid rgb(94 234 212 / 20%);
    border-radius: 1rem;
    background: rgb(94 234 212 / 8%);
  }

  @media (width < 760px) {
    nav button {
      white-space: nowrap;
    }
  }

</style>
