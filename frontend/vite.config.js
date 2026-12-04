import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// In dev (`npm run dev`), API calls are proxied to a backend on :8470.
export default defineConfig({
  plugins: [vue()],
  server: {
    proxy: { '/api': 'http://localhost:8470' },
  },
})
