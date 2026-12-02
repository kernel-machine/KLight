import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// The engine serves the built UI; in development Vite proxies the API.
export default defineConfig({
  plugins: [svelte()],
  server: {
    port: 5173,
    proxy: {
      '/ws': { target: 'ws://127.0.0.1:9400', ws: true },
      '/api': 'http://127.0.0.1:9400',
    },
  },
  // three.js (~740 kB) is already split into its own chunk, loaded only when the 3D view opens;
  // the limit is raised just above it so that any other chunk growing past 800 kB still warns.
  build: { outDir: 'dist', emptyOutDir: true, chunkSizeWarningLimit: 800 },
  test: { include: ['src/**/*.test.ts'], environment: 'node', setupFiles: ['src/test-setup.ts'] },
});
