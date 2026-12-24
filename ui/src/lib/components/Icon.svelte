<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
<script lang="ts">
  /*
   * A Phosphor icon (256px grid, `currentColor`). The SVG bodies live in `../icons.ts`, so
   * icons ship in the bundle and work offline. `weight="fill"` picks the solid counterpart
   * used for active states; `badge` draws a short number (e.g. "10") over the glyph.
   *
   * Sizing is inline (`size`) because parent scoped CSS does not reach into this component.
   */
  import { filledIcons, icons, type IconName } from '../icons';

  interface Props {
    name: IconName;
    weight?: 'regular' | 'fill';
    class?: string;
    /** CSS width/height of the icon; percentage sizes are relative to the parent box. */
    size?: string;
    badge?: string;
    /** Accessible label; when omitted the icon is hidden from assistive technology. */
    label?: string;
  }

  let {
    name,
    weight = 'regular',
    class: className = '',
    size = '1.2rem',
    badge,
    label,
  }: Props = $props();

  const body = $derived(weight === 'fill' ? (filledIcons[name] ?? icons[name]) : icons[name]);
</script>

<svg
  viewBox="0 0 256 256"
  class={className}
  role={label === undefined ? undefined : 'img'}
  aria-label={label}
  aria-hidden={label === undefined ? 'true' : undefined}
  style="width: {size}; height: {size}; flex: none; display: inline-block; vertical-align: middle; fill: currentColor; stroke: none;"
>
  {@html body}
  {#if badge !== undefined}
    <text
      x="128"
      y="176"
      text-anchor="middle"
      font-size="92"
      font-weight="700"
      font-family="system-ui, sans-serif"
      fill="currentColor"
      stroke="var(--icon-badge-ring, #050816)"
      stroke-width="20"
      paint-order="stroke"
    >
      {badge}
    </text>
  {/if}
</svg>
