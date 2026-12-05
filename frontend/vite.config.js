import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// Two pages: the staff app (index.html) and the service portal
// (portal.html), served on its own port. In dev (`npm run dev`), API calls
// are proxied to a backend on :8470; open /portal.html for the portal (its
// API is only on the portal port, so set PORTAL_API=http://localhost:8480).
export default defineConfig({
  plugins: [vue()],
  build: {
    rollupOptions: {
      input: { main: 'index.html', portal: 'portal.html' },
    },
  },
  server: {
    proxy: {
      '/api/portal': process.env.PORTAL_API || 'http://localhost:8480',
      '/api': 'http://localhost:8470',
    },
  },
})
