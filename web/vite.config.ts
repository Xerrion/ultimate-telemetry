/// <reference types="vitest" />
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// Read process.env via `globalThis` so vite.config.ts does not pull in
// `@types/node` just for `process`. `VITESTS` and the `TAURI_*` vars are all
// injected by the surrounding toolchain (Vitest, Tauri CLI).
const env = (globalThis as { process?: { env?: Record<string, string | undefined> } }).process?.env ?? {};
const isVitest = env.VITEST !== undefined;
const tauriDevHost = env.TAURI_DEV_HOST;
const tauriPlatform = env.TAURI_ENV_PLATFORM;
const tauriDebug = env.TAURI_ENV_DEBUG;

// https://v2.tauri.app/start/frontend/vite/
export default defineConfig({
  plugins: [svelte()],
  // Prevent Vite from obscuring Rust errors emitted by the Tauri CLI.
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: tauriDevHost || false,
    hmr: tauriDevHost
      ? {
          protocol: 'ws',
          host: tauriDevHost,
          port: 1421
        }
      : undefined,
    watch: {
      // Tauri rebuilds its own sources; Vite watching them causes reload loops.
      ignored: ['**/src-tauri/**']
    }
  },
  // Expose Tauri-injected env vars to the client alongside the default VITE_ prefix.
  envPrefix: ['VITE_', 'TAURI_ENV_*'],
  build: {
    // Tauri's webview is Edge WebView2 on Windows and WebKit elsewhere.
    target: tauriPlatform == 'windows' ? 'chrome105' : 'safari13',
    minify: !tauriDebug ? 'esbuild' : false,
    sourcemap: !!tauriDebug
  },
  resolve: {
    // jsdom needs the browser build of Svelte so `mount()` is available; the
    // default "node" condition resolves the SSR build and throws
    // `lifecycle_function_unavailable` on render().
    conditions: isVitest ? ['browser'] : undefined
  },
  test: {
    environment: 'jsdom',
    globals: true,
    setupFiles: ['./src/test-setup.ts']
  }
});
