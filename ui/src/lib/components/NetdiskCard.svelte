<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
<script lang="ts">
  /*
   * A recognised 百度网盘 / 夸克网盘 share link: copy the link/code or open the share page.
   * These services have no public download API and block direct downloads, so the card only
   * helps with the manual step (open in browser/client, paste the extraction code).
   */
  import { onDestroy } from 'svelte';
  import Icon from './Icon.svelte';
  import { copyText, type NetdiskLink } from '../links';

  interface Props {
    link: NetdiskLink;
  }

  let { link }: Props = $props();

  let copied = $state<'link' | 'code' | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function copy(text: string, which: 'link' | 'code'): Promise<void> {
    const ok = await copyText(text);
    if (!ok) {
      return;
    }
    copied = which;
    clearTimeout(timer);
    timer = setTimeout(() => {
      copied = null;
    }, 1800);
  }

  onDestroy(() => {
    clearTimeout(timer);
  });
</script>

<article class="netdisk" class:quark={link.provider === 'quark'} aria-label={`${link.name}分享链接`}>
  <div class="badge" aria-hidden="true">
    <Icon name="link-simple" size="1.15rem" weight="fill" />
  </div>
  <div class="body">
    <div class="head">
      <strong>{link.name}</strong>
      <span class="tag">已识别分享链接</span>
    </div>
    <p class="url" title={link.url}>{link.url}</p>
    <div class="row">
      {#if link.code}
        <span class="code">提取码 <code>{link.code}</code></span>
      {/if}
      <a class="btn primary" href={link.url} target="_blank" rel="noopener noreferrer">
        <Icon name="arrow-square-out" size="0.9rem" weight="fill" />
        打开网页
      </a>
      <button type="button" class="btn" onclick={() => void copy(link.url, 'link')}>
        <Icon name={copied === 'link' ? 'check' : 'copy'} size="0.9rem" />
        {copied === 'link' ? '已复制' : '复制链接'}
      </button>
      {#if link.code}
        <button type="button" class="btn" onclick={() => void copy(link.code ?? '', 'code')}>
          <Icon name={copied === 'code' ? 'check' : 'copy'} size="0.9rem" />
          {copied === 'code' ? '已复制' : '复制提取码'}
        </button>
      {/if}
    </div>
    <p class="hint">
      网盘文件不会由本站直接下载；请打开网页或客户端保存，提取码可一键复制。不支持绕过登录/会员的解析下载。
    </p>
  </div>
</article>

<style>
  .netdisk {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 0.9rem;
    width: min(44rem, 100%);
    box-sizing: border-box;
    padding: 1rem 1.15rem;
    border: 1px solid rgb(96 165 250 / 26%);
    border-radius: 1.15rem;
    background:
      linear-gradient(145deg, rgb(59 130 246 / 13%), rgb(13 21 38 / 58%) 55%),
      rgb(13 21 38 / 48%);
    text-align: left;
    backdrop-filter: blur(22px) saturate(150%);
    box-shadow:
      0 16px 40px rgb(2 6 23 / 38%),
      inset 0 1px 0 rgb(255 255 255 / 8%);
  }

  .netdisk.quark {
    border-color: rgb(196 181 253 / 28%);
    background:
      linear-gradient(145deg, rgb(167 139 250 / 15%), rgb(13 21 38 / 58%) 55%),
      rgb(13 21 38 / 48%);
  }

  .badge {
    display: grid;
    place-items: center;
    width: 2.35rem;
    height: 2.35rem;
    border-radius: 0.85rem;
    background: linear-gradient(135deg, rgb(96 165 250 / 32%), rgb(56 189 248 / 16%));
    color: #bfdbfe;
    box-shadow: inset 0 0 0 1px rgb(147 197 253 / 28%);
  }

  .quark .badge {
    background: linear-gradient(135deg, rgb(167 139 250 / 32%), rgb(94 234 212 / 14%));
    color: #ddd6fe;
    box-shadow: inset 0 0 0 1px rgb(196 181 253 / 30%);
  }

  .body {
    min-width: 0;
  }

  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }

  strong {
    font-family: var(--font-display);
    font-size: 1rem;
    letter-spacing: -0.01em;
  }

  .tag {
    padding: 0.12rem 0.5rem;
    border-radius: 999px;
    background: rgb(94 234 212 / 12%);
    color: #99f6e4;
    font-size: 0.7rem;
    font-weight: 600;
  }

  .url {
    overflow: hidden;
    margin: 0.4rem 0 0.7rem;
    color: var(--text-muted);
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: 0.8rem;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.45rem;
  }

  .code {
    padding: 0.3rem 0.65rem;
    border: 1px solid rgb(226 232 240 / 12%);
    border-radius: 0.7rem;
    background: rgb(5 8 22 / 45%);
    color: var(--text-muted);
    font-size: 0.78rem;
  }

  .code code {
    margin-left: 0.3rem;
    color: #fde68a;
    font-size: 0.9rem;
    font-weight: 700;
    letter-spacing: 0.08em;
  }

  .btn {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.42rem 0.75rem;
    border: 1px solid rgb(226 232 240 / 12%);
    border-radius: 0.7rem;
    background: rgb(23 34 58 / 55%);
    color: var(--text);
    font: inherit;
    font-size: 0.78rem;
    font-weight: 600;
    text-decoration: none;
    cursor: pointer;
    transition:
      border-color 0.16s ease,
      background 0.16s ease,
      transform 0.16s ease;
  }

  .btn:hover {
    border-color: rgb(94 234 212 / 38%);
    background: rgb(30 45 75 / 68%);
    transform: translateY(-1px);
  }

  .btn.primary {
    border-color: transparent;
    background: linear-gradient(135deg, #5eead4, #38bdf8);
    color: #04131c;
    box-shadow: 0 8px 22px rgb(56 189 248 / 24%);
  }

  .hint {
    margin: 0.7rem 0 0;
    color: rgb(147 164 196 / 78%);
    font-size: 0.72rem;
    line-height: 1.5;
  }

  /* Aurora glass pass */
  .netdisk {
    border: 1px solid transparent;
    border-radius: 1.35rem;
    background:
      linear-gradient(150deg, rgb(37 99 235 / 16%), rgb(8 15 34 / 60%) 58%) padding-box,
      linear-gradient(135deg, rgb(147 197 253 / 45%), rgb(255 255 255 / 6%) 45%, rgb(94 234 212 / 26%)) border-box;
    box-shadow:
      0 22px 50px -24px rgb(1 4 14 / 80%),
      inset 0 1px 0 rgb(255 255 255 / 8%);
  }

  .netdisk.quark {
    border-color: transparent;
    background:
      linear-gradient(150deg, rgb(139 92 246 / 20%), rgb(8 15 34 / 60%) 58%) padding-box,
      linear-gradient(135deg, rgb(196 181 253 / 50%), rgb(255 255 255 / 6%) 45%, rgb(244 114 182 / 28%)) border-box;
  }

  .badge {
    border-radius: 0.9rem;
  }

  .btn {
    border-radius: 999px;
    background: rgb(255 255 255 / 5%);
  }

  .btn.primary {
    background: linear-gradient(135deg, #99f6e4 0%, #5eead4 30%, #38bdf8 72%, #818cf8 115%);
    color: #03161c;
    box-shadow:
      0 8px 22px -6px rgb(56 189 248 / 50%),
      inset 0 1px 0 rgb(255 255 255 / 45%);
  }

  .code {
    border-radius: 999px;
    background: rgb(6 12 28 / 55%);
  }

</style>
