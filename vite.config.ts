import { defineConfig } from 'vite'

// `--mode web` builds the browser version (nox and lux over Web MIDI) into dist-web.
export default defineConfig(({ mode }) => ({
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**', '**/target/**'] } },
  build: { target: 'es2022', outDir: mode === 'web' ? 'dist-web' : 'dist' },
  worker: { format: 'es' },
}))
