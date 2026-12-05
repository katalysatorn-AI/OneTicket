// The signed-in user's in-app notifications (the bell in the top bar).
// Loaded by the bell, and reloaded on the `notifications` live event.
import { reactive } from 'vue'
import { api } from './api'

export const notifications = reactive({ unread: 0, items: [], loaded: false })

export async function loadNotifications() {
  try {
    const r = await api.notifications({ limit: 30 })
    notifications.unread = r.unread
    notifications.items = r.notifications
    notifications.loaded = true
  } catch {
    // not fatal: the bell just stays as it is
  }
}

async function markRead(which) {
  try {
    const r = await api.readNotifications(which)
    notifications.unread = r.unread
  } catch {
    // not fatal
  }
}

/** Marks a ticket's notifications read (opening the ticket). */
export async function readTicketNotifications(ticket) {
  if (!notifications.unread) return
  for (const n of notifications.items) if (n.ticket === ticket) n.read = true
  await markRead({ ticket })
}

export async function readNotification(n) {
  if (n.read) return
  n.read = true
  await markRead({ ids: [n.id] })
}

export async function readAllNotifications() {
  for (const n of notifications.items) n.read = true
  await markRead({ all: true })
}
