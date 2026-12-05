// Where "home" is (the logo, the site's base URL): the ticket list, or the
// queue the user chose in Settings → Preferences, if they can still see it.

// The home route for a home-queue preference and the queues the user can
// see now.
export function homeRoute(queueId, queues) {
  if (queueId && queues.some((q) => q.id === queueId)) return { path: '/tickets', query: { queue: String(queueId) } }
  return { path: '/tickets' }
}

// "5 min ago" style, for lists. `now` is for tests.
export function ago(iso, now = Date.now()) {
  if (!iso) return ''
  const s = Math.max(0, Math.round((now - Date.parse(iso)) / 1000))
  if (s < 60) return 'just now'
  if (s < 3600) return `${Math.floor(s / 60)} min ago`
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`
  if (s < 86400 * 30) return `${Math.floor(s / 86400)} d ago`
  return iso.slice(0, 10)
}
