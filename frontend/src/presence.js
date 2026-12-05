import { ref, watch, onUnmounted } from 'vue'
import { api } from './api'
import { onPresenceChanged } from './live'

// How often an open ticket page reports in. The server forgets a page that
// misses two reports (40 s), e.g. after the laptop went to sleep.
const HEARTBEAT_MS = 15000
// Typing marks you as writing; this long without typing turns it back to viewing.
const WRITING_MS = 8000

// One id per page load, so two tabs of the same person don't cancel out.
const tab = Math.random().toString(36).slice(2) + Date.now().toString(36)

// Reports this page's activity on the ticket `ticketId` (a ref with a
// TICK id) and keeps `others` up to date: the other people on it, each
// { user_id, name, activity, field }. Call writing('note' | 'description')
// whenever the user types.
export function usePresence(ticketId) {
  const others = ref([])
  let activity = 'viewing'
  let field = null
  let heartbeat = null
  let idle = null
  let current = null // the ticket reported on

  const send = (id, body) => api.reportPresence(id, { tab, ...body }).catch(() => {})

  async function refresh() {
    const id = current
    if (!id) return
    const list = await api.presence(id).catch(() => null)
    if (list && id === current) others.value = list
  }

  function report() {
    if (current) send(current, { activity, field })
  }

  // Tells the server this page left `id`. keepalive lets it finish while the
  // page unloads.
  function leave(id) {
    if (!id) return
    fetch(`/api/presence/${id}`, {
      method: 'POST',
      credentials: 'same-origin',
      keepalive: true,
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ tab, activity: 'gone' }),
    }).catch(() => {})
  }

  function start(id) {
    leave(current)
    current = id
    others.value = []
    activity = 'viewing'
    field = null
    clearTimeout(idle)
    report()
    refresh()
  }

  function writing(f) {
    clearTimeout(idle)
    idle = setTimeout(() => {
      activity = 'viewing'
      field = null
      report()
    }, WRITING_MS)
    if (activity === 'writing' && field === f) return
    activity = 'writing'
    field = f
    report()
  }

  watch(ticketId, (id) => start(id), { immediate: true })
  heartbeat = setInterval(() => {
    report()
    refresh() // also heals a missed event
  }, HEARTBEAT_MS)
  const stopEvents = onPresenceChanged((id) => {
    if (id === null || id === current) refresh()
  })
  // Closing the tab or navigating away from the app.
  const onPageHide = () => leave(current)
  // Back from another page or the back/forward cache: report in again.
  const onPageShow = (e) => e.persisted && start(current)
  window.addEventListener('pagehide', onPageHide)
  window.addEventListener('pageshow', onPageShow)

  onUnmounted(() => {
    clearInterval(heartbeat)
    clearTimeout(idle)
    stopEvents()
    window.removeEventListener('pagehide', onPageHide)
    window.removeEventListener('pageshow', onPageShow)
    leave(current)
    current = null
  })

  return { others, writing }
}

// "Blair is viewing", "Sam is writing a note", "Ann is editing the description".
export function describe(v) {
  if (v.activity !== 'writing') return `${v.name} is viewing`
  if (v.field === 'note') return `${v.name} is writing a note`
  if (v.field === 'description') return `${v.name} is editing the description`
  return `${v.name} is writing`
}
