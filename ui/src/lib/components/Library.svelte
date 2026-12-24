<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
<script lang="ts">
  import type { LibraryItem } from '../bindings/LibraryItem';
  import { formatBytes } from '../format';
  import { groupLibrary, resumePosition, watchedFraction, watchedLabel } from '../library';
  import { formatTime } from '../seekbar';
  import { errorMessage } from '../ipc';
  import Icon from './Icon.svelte';

  interface Props {
    items: readonly LibraryItem[];
    isBusy: (item: LibraryItem) => boolean;
    onPlay: (item: LibraryItem) => void;
    onRemove: (infoHash: string) => Promise<void>;
  }

  let { items, isBusy, onPlay, onRemove }: Props = $props();
  const courses = $derived(groupLibrary(items));
  let confirming = $state<string | null>(null);
  let removing = $state<string | null>(null);
  let removeError = $state<string | null>(null);

  async function remove(infoHash: string): Promise<void> {
    if (removing !== null) {
      return;
    }
    removing = infoHash;
    removeError = null;
    try {
      await onRemove(infoHash);
      confirming = null;
    } catch (reason: unknown) {
      removeError = errorMessage(reason);
    } finally {
      removing = null;
    }
  }

  function progress(item: LibraryItem): string {
    const saved = watchedLabel(item);
    if (saved === 'Watched') {
      return saved;
    }
    if (item.durationSecs !== null) {
      return `${formatTime(item.positionSecs)} of ${formatTime(item.durationSecs)}`;
    }
    return saved ?? 'Not started';
  }

  function lastWatched(item: LibraryItem): string {
    return new Date(item.updatedAtSecs * 1000).toLocaleDateString(undefined, {
      month: 'short',
      day: 'numeric',
      year:
        item.updatedAtSecs * 1000 < Date.now() - 300 * 24 * 60 * 60 * 1000 ? 'numeric' : undefined,
    });
  }
</script>

<section class="library" aria-labelledby="library-heading">
  <header>
    <div>
      <h2 id="library-heading" tabindex="-1">Library</h2>
      <p>Continue what you were watching, grouped by torrent.</p>
    </div>
    {#if items.length > 0}<span class="count"
        >{items.length} {items.length === 1 ? 'item' : 'items'}</span
      >{/if}
  </header>

  {#if courses.length === 0}
    <div class="empty">
      <Icon name="books" size="2.5rem" class="empty-icon" />
      <h3>Nothing watched yet</h3>
      <p>Videos and tracks appear here when you open them.</p>
    </div>
  {:else}
    <div class="courses">
      {#each courses as course (course.key)}
        <section class="course" aria-labelledby={`course-${course.key}`}>
          <div class="course-heading">
            <h3 id={`course-${course.key}`}>{course.name}</h3>
            <button
              type="button"
              class="remove"
              disabled={removing !== null || course.items.some(isBusy)}
              aria-label={`Remove ${course.name} from the library and delete its downloads`}
              aria-expanded={confirming === course.key}
              onclick={() => {
                confirming = course.key;
                removeError = null;
              }}>Remove torrent</button
            >
          </div>
          {#if confirming === course.key}
            <div class="confirm" role="group" aria-labelledby={`remove-${course.key}`}>
              <p id={`remove-${course.key}`}>
                Remove this torrent from the library and queue and permanently delete all its
                downloaded files? Playback of this torrent will stop.
              </p>
              <div class="confirm-actions">
                <button
                  type="button"
                  class="danger"
                  disabled={removing !== null}
                  onclick={() => void remove(course.key)}
                >
                  {removing === course.key ? 'Removing…' : 'Remove and delete downloads'}
                </button>
                <button
                  type="button"
                  disabled={removing !== null}
                  onclick={() => {
                    confirming = null;
                    removeError = null;
                  }}>Cancel</button
                >
              </div>
              {#if removeError}<p class="error" role="alert">{removeError}</p>{/if}
            </div>
          {/if}
          <ul>
            {#each course.items as item (`${item.infoHash}:${String(item.fileIndex)}`)}
              {@const fraction = watchedFraction(item)}
              <li>
                <button
                  type="button"
                  class="open"
                  disabled={isBusy(item)}
                  onclick={() => {
                    onPlay(item);
                  }}
                >
                  <span class="play" aria-hidden="true">
                    {#if isBusy(item)}<span class="spinner"></span>{:else}<Icon name="play" weight="fill" size="1.15rem" />{/if}
                  </span>
                  <span class="details">
                    <span class="title">{item.title}</span>
                    <span class="meta">
                      <span class:complete={item.completed}>{progress(item)}</span>
                      {#if item.sizeBytes !== null}
                        · {formatBytes(item.sizeBytes)}{/if}
                      · {lastWatched(item)}
                    </span>
                    <span
                      class="bar"
                      role="progressbar"
                      aria-label={`Watched ${item.title}`}
                      aria-valuemin={0}
                      aria-valuemax={100}
                      aria-valuenow={Math.floor(fraction * 100)}
                      ><span style:width={`${String(fraction * 100)}%`}></span></span
                    >
                  </span>
                  <span class="action"
                    >{isBusy(item)
                      ? 'Opening…'
                      : item.completed
                        ? 'Play again'
                        : resumePosition(item) !== null
                          ? 'Continue'
                          : 'Play'}</span
                  >
                </button>
              </li>
            {/each}
          </ul>
        </section>
      {/each}
    </div>
  {/if}
</section>

<style>
  .library {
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
    max-width: 58rem;
    margin-bottom: 2rem;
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

  header p,
  .empty p {
    margin: 0.35rem 0 0;
    color: var(--text-muted);
  }

  .count {
    color: var(--text-muted);
    font-size: 0.8rem;
  }

  .courses {
    display: grid;
    gap: 1.8rem;
    max-width: 58rem;
  }

  .course h3 {
    margin: 0;
    color: var(--text-muted);
    font-size: 0.8rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }

  ul {
    display: grid;
    gap: 0.35rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  button.open {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.8rem;
    width: 100%;
    padding: 0.8rem 1rem;
    border: 1px solid rgb(226 232 240 / 10%);
    border-radius: 1rem;
    background: rgb(13 21 38 / 48%);
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
    backdrop-filter: blur(18px) saturate(140%);
    box-shadow: 0 12px 34px rgb(2 6 23 / 22%);
    transition:
      border-color 0.18s ease,
      background 0.18s ease,
      transform 0.18s ease;
  }

  button:hover:not(:disabled),
  button:focus-visible {
    border-color: rgb(94 234 212 / 35%);
    background: rgb(23 34 58 / 62%);
    transform: translateY(-1px);
  }

  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  button:disabled {
    cursor: wait;
    opacity: 0.65;
  }

  .play {
    display: grid;
    width: 2.1rem;
    height: 2.1rem;
    place-items: center;
    border-radius: 50%;
    background: rgb(94 234 212 / 12%);
    color: var(--accent);
  }

  .details {
    display: grid;
    min-width: 0;
    gap: 0.18rem;
  }

  .title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    color: var(--text-muted);
    font-size: 0.76rem;
    font-variant-numeric: tabular-nums;
  }

  .complete {
    color: #6ee7b7;
  }

  .bar {
    display: block;
    height: 3px;
    overflow: hidden;
    border-radius: 2px;
    background: rgb(226 232 240 / 8%);
  }

  .bar > span {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width 0.4s linear;
  }

  .action {
    color: var(--accent);
    font-size: 0.78rem;
    white-space: nowrap;
  }

  .empty {
    display: grid;
    max-width: 30rem;
    min-height: 18rem;
    place-content: center;
    justify-items: center;
    margin-top: 2rem;
    border: 1px dashed rgb(226 232 240 / 14%);
    border-radius: 1.4rem;
    background: rgb(13 21 38 / 32%);
    color: var(--text-muted);
    text-align: center;
    backdrop-filter: blur(18px);
  }

  .empty h3 {
    margin: 0;
    color: var(--text);
    font-size: 1rem;
  }

  .spinner {
    width: 0.8rem;
    height: 0.8rem;
    border: 2px solid currentcolor;
    border-right-color: transparent;
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (max-width: 560px) {
    .action {
      display: none;
    }

    button.open {
      grid-template-columns: auto minmax(0, 1fr);
    }
  }

  .course-heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    margin-bottom: 0.55rem;
  }

  .course-heading h3 {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .remove,
  .confirm button {
    flex: none;
    padding: 0.4rem 0.65rem;
    border: 1px solid rgb(226 232 240 / 15%);
    border-radius: 0.4rem;
    background: var(--surface);
    color: var(--text-muted);
    font: inherit;
    font-size: 0.8rem;
    cursor: pointer;
  }

  .confirm {
    margin-bottom: 0.75rem;
    padding: 0.8rem;
    border: 1px solid rgb(253 164 175 / 35%);
    border-radius: 0.6rem;
    background: rgb(253 164 175 / 6%);
    font-size: 0.85rem;
  }

  .confirm p {
    margin: 0 0 0.6rem;
  }

  .confirm-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  .confirm .danger,
  .confirm .error {
    color: #fda4af;
  }

  @media (prefers-reduced-motion: reduce) {
    .bar > span {
      transition: none;
    }
    .spinner {
      animation: none;
    }
  }

  /* Aurora glass pass */
  .courses {
    gap: 1.15rem;
  }

  .course {
    padding: 1rem 1.1rem 1.1rem;
    border: 1px solid transparent;
    border-radius: 1.5rem;
    background:
      linear-gradient(160deg, rgb(32 52 94 / 44%), rgb(8 15 34 / 54%) 58%, rgb(16 26 54 / 44%)) padding-box,
      linear-gradient(140deg, rgb(255 255 255 / 22%), rgb(94 234 212 / 22%) 30%, rgb(255 255 255 / 5%) 58%, rgb(167 139 250 / 24%))
        border-box;
    box-shadow:
      0 24px 56px -24px rgb(1 4 14 / 75%),
      inset 0 1px 0 rgb(255 255 255 / 8%);
    backdrop-filter: blur(24px) saturate(150%);
  }

  .course h3 {
    color: var(--text);
    font-family: var(--font-display);
    font-size: 0.98rem;
    letter-spacing: 0.01em;
    text-transform: none;
  }

  button.open {
    border: 1px solid transparent;
    border-radius: 1.1rem;
    background:
      linear-gradient(155deg, rgb(26 44 82 / 50%), rgb(7 13 30 / 62%)) padding-box,
      linear-gradient(140deg, rgb(255 255 255 / 18%), rgb(94 234 212 / 14%) 40%, rgb(167 139 250 / 16%)) border-box;
    box-shadow:
      0 12px 30px -18px rgb(1 4 14 / 70%),
      inset 0 1px 0 rgb(255 255 255 / 6%);
    backdrop-filter: blur(18px) saturate(145%);
    transition:
      transform 0.18s ease,
      box-shadow 0.18s ease;
  }

  button:hover:not(:disabled),
  button:focus-visible {
    border-color: transparent;
    background:
      linear-gradient(155deg, rgb(36 60 110 / 58%), rgb(9 16 36 / 66%)) padding-box,
      linear-gradient(140deg, rgb(153 246 228 / 55%), rgb(255 255 255 / 10%) 40%, rgb(196 181 253 / 50%)) border-box;
    transform: translateY(-1px);
    box-shadow:
      0 18px 36px -18px rgb(1 4 14 / 80%),
      0 0 28px -12px rgb(56 189 248 / 50%),
      inset 0 1px 0 rgb(255 255 255 / 9%);
  }

  .play {
    background: linear-gradient(140deg, #99f6e4, #38bdf8 60%, #818cf8);
    color: #03161c;
    box-shadow:
      0 8px 20px -6px rgb(56 189 248 / 60%),
      inset 0 1px 0 rgb(255 255 255 / 50%);
  }

  .title {
    font-weight: 600;
  }

  .bar {
    height: 4px;
    border-radius: 999px;
    background: rgb(255 255 255 / 8%);
  }

  .bar > span {
    border-radius: inherit;
    background: linear-gradient(90deg, #5eead4, #38bdf8 60%, #a78bfa);
    box-shadow: 0 0 12px rgb(94 234 212 / 55%);
  }

  .action {
    padding: 0.22rem 0.65rem;
    border-radius: 999px;
    background: rgb(94 234 212 / 10%);
    box-shadow: inset 0 0 0 1px rgb(94 234 212 / 22%);
    color: #b8fff4;
    font-size: 0.74rem;
    font-weight: 600;
  }

  .empty {
    max-width: 34rem;
    border: 1px dashed rgb(153 246 228 / 22%);
    border-radius: 1.6rem;
    background:
      radial-gradient(ellipse 80% 70% at 50% 0%, rgb(94 234 212 / 10%), transparent 70%),
      rgb(10 18 40 / 44%);
    backdrop-filter: blur(22px) saturate(145%);
  }

  .empty :global(.empty-icon) {
    color: rgb(153 246 228 / 80%);
    filter: drop-shadow(0 8px 20px rgb(56 189 248 / 45%));
  }

  .remove,
  .confirm button {
    border: 1px solid rgb(255 255 255 / 12%);
    border-radius: 999px;
    background: rgb(255 255 255 / 5%);
    color: var(--text-muted);
  }

  .confirm {
    border-radius: 1rem;
    background: rgb(253 164 175 / 8%);
  }

</style>
