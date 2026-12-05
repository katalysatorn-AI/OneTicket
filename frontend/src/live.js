// Live updates from the server (GET /api/events, server-sent events). One
// connection per tab, opened while at least one view is listening. Events
// carry no data beyond a ticket id for `presence`: listeners reload what they
// show through the normal API.

const listeners = new Set()
const presenceListeners = new Set() // called with a ticket id, or null for "any"
const notificationListeners = new Set()
let source = null
let lostConnection = false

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
  // The browser reconnects by itself; changes made while the connection was
  // down were missed, so reload once it's back.
  source.addEventListener('open', () => {
    if (lostConnection) {
      notify()
      notifyPresence(null)
      notifyNotifications()
    }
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
  if (!listeners.size && !presenceListeners.size && !notificationListeners.size && source) {
    source.close()
    source = null
    lostConnection = false
  }
}
