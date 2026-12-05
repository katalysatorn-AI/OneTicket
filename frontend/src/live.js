// Live updates from the server (GET /api/events, server-sent events). One
// connection per tab, opened while at least one view is listening. Events
// carry no data: listeners reload what they show through the normal API.

const listeners = new Set()
let source = null
let lostConnection = false

function notify() {
  for (const fn of listeners) fn()
}

function connect() {
  if (source) return
  source = new EventSource('/api/events')
  source.addEventListener('tickets', notify)
  // The browser reconnects by itself; changes made while the connection was
  // down were missed, so reload once it's back.
  source.addEventListener('open', () => {
    if (lostConnection) notify()
    lostConnection = false
  })
  source.addEventListener('error', () => {
    lostConnection = true
  })
}

// Calls fn (debounced, so a burst of changes means one reload) whenever
// tickets may have changed. Returns a function that stops listening.
export function onTicketsChanged(fn, wait = 300) {
  let timer = null
  const debounced = () => {
    clearTimeout(timer)
    timer = setTimeout(fn, wait)
  }
  listeners.add(debounced)
  connect()
  return () => {
    clearTimeout(timer)
    listeners.delete(debounced)
    if (!listeners.size && source) {
      source.close()
      source = null
      lostConnection = false
    }
  }
}
