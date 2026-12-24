// SPDX-License-Identifier: MIT OR Apache-2.0

import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';

// Dev server: `/api` and `/stream` proxy to the Rust web server (`cargo run -p torrentplayer-app`).
// The production build is served by that server itself from `ui/dist`.
declare const process: { env: Record<string, string | undefined> };
const BACKEND = process.env.TORRENTPLAYER_WEB_URL ?? 'http://127.0.0.1:8787';

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    host: '127.0.0.1',
    proxy: {
      '/api': { target: BACKEND, changeOrigin: false },
      '/stream': { target: BACKEND, changeOrigin: false },
    },
    // The About screen imports THIRD_PARTY_NOTICES.md from the repository root.
    fs: { allow: ['.', '../THIRD_PARTY_NOTICES.md'] },
  },
  build: {
    target: ['es2022', 'chrome120', 'safari16'],
    sourcemap: false,
  },
  test: {
    include: ['src/**/*.test.ts'],
    environment: 'node',
  },
});
