// Live updates from the server (GET /api/events, server-sent events). One
// connection per tab, opened while at least one view is listening. Events
// carry no data beyond a ticket id for `presence`: listeners reload what they
// show through the normal API.

const listeners = new Set()
const presenceListeners = new Set() // called with a ticket id, or null for "any"
const notificationListeners = new Set()
let source = null
let lostConnection = false
let retryTimer = null
let retryDelay = 1000

function notify() {
  for (const fn of listeners) fn()
}

function notifyNotifications() {
  for (const fn of notificationListeners) fn()
}

function notifyPresence(ticketId) {
  for (const fn of presenceListeners) fn(ticketId)
}

function connect() {
  if (source) return
  source = new EventSource('/api/events')
  source.addEventListener('tickets', notify)
  source.addEventListener('presence', (e) => notifyPresence(e.data))
  // Only this user's tabs get it; it carries no content.
  source.addEventListener('notifications', notifyNotifications)
  // Changes made while the connection was down were missed, so reload once
  // it's back.
  source.addEventListener('open', () => {
    if (lostConnection) catchUp()
    lostConnection = false
    retryDelay = 1000
  })
  source.addEventListener('error', () => {
    lostConnection = true
    // The browser retries a dropped stream by itself, but gives up for good
    // when a retry gets an error response instead of a stream (e.g. a 502
    // from the reverse proxy while OneTicket restarts for an update). Then
    // start a new connection ourselves, backing off up to 30 s.
    if (source?.readyState === EventSource.CLOSED) {
      source.close()
      source = null
      clearTimeout(retryTimer)
      retryTimer = setTimeout(() => {
        retryTimer = null
        if (hasListeners()) connect()
      }, retryDelay)
      retryDelay = Math.min(retryDelay * 2, 30000)
    }
  })
}

function catchUp() {
  notify()
  notifyPresence(null)
  notifyNotifications()
}

function hasListeners() {
  return listeners.size + presenceListeners.size + notificationListeners.size > 0
}

// A tab in the background may have been asleep (laptop lid, browser
// throttling) and missed events without the connection noticing: reload
// what's shown when it comes back, and reconnect if needed.
if (typeof document !== 'undefined') {
  let hiddenAt = 0
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) {
      hiddenAt = Date.now()
    } else if (hasListeners() && Date.now() - hiddenAt > 30000) {
      if (!source) connect()
      catchUp()
    }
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
    disconnectIfIdle()
  }
}

// Calls fn(ticketId) when who is viewing or writing on a ticket changed
// (ticketId null: possibly any ticket). Returns a function that stops.
export function onPresenceChanged(fn) {
  presenceListeners.add(fn)
  connect()
  return () => {
    presenceListeners.delete(fn)
    disconnectIfIdle()
  }
}

// Calls fn when the signed-in user's notifications changed (a new one, or
// read in another tab). Returns a function that stops listening.
export function onNotificationsChanged(fn) {
  notificationListeners.add(fn)
  connect()
  return () => {
    notificationListeners.delete(fn)
    disconnectIfIdle()
  }
}

function disconnectIfIdle() {
  if (!hasListeners()) {
    clearTimeout(retryTimer)
    retryTimer = null
    source?.close()
    source = null
    lostConnection = false
  }
}
