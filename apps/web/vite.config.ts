import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import path from 'node:path';
import { readFileSync } from 'node:fs';
const version = process.env.DORHAM_WINDOWS_VERSION ?? process.env.DORHAM_ANDROID_VERSION ?? process.env.DORHAM_WEB_VERSION ?? JSON.parse(readFileSync('package.json', 'utf8')).version;
if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version)) throw new Error('Invalid Dorham client version');
const desktopEntry = {
  name: 'dorham-tauri-entry',
  transformIndexHtml: { order: 'pre' as const, handler: (html: string) => html.replace('/src/main.tsx', '/src/tauri-entry.ts') },
};
export default defineConfig({
  define: { __APP_VERSION__: JSON.stringify(version) },
  root: path.resolve('apps/web'),
  plugins: [
    react(),
    {
      name: 'client-version',
      generateBundle() {
        this.emitFile({ type: 'asset', fileName: 'client-version.txt', source: version });
      },
    },
    ...(process.env.DORHAM_WINDOWS_VERSION ? [desktopEntry] : []),
  ],
  base: './',
  server: {
    host: '127.0.0.1',
    port: 5173,
    proxy: {
      '/api': 'http://127.0.0.1:3001',
      '/avatars': 'http://127.0.0.1:3001',
      '/catalog': 'http://127.0.0.1:3001',
      '/socket.io': { target: 'http://127.0.0.1:3001', ws: true },
    },
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    chunkSizeWarningLimit: 900,
    rollupOptions: {
      output: {
        // Merge tiny shared core modules back into one shared chunk so lazy-loaded
        // panels don't fragment cold startup into 8-9 micro-requests.
        manualChunks(id) {
          const normalized = id.replace(/\\/g, '/');
          if (
            normalized.includes('/apps/web/src/api.ts') ||
            normalized.includes('/packages/media/src/network-pressure.ts') ||
            normalized.includes('/packages/media/src/screen-capture.ts') ||
            normalized.includes('/node_modules/@capacitor/core/') ||
            normalized.includes('/node_modules/lucide-react/dist/esm/createLucideIcon')
          ) {
            return 'core';
          }
          return undefined;
        },
      },
    },
  },
});
