<script setup>
import { ref, onMounted, onUnmounted } from 'vue'
import { useRouter } from 'vue-router'
import { onNotificationsChanged } from '../live'
import {
  notifications,
  loadNotifications,
  readNotification,
  readAllNotifications,
} from '../notifications'
import { statusLabel } from '../api'

// The bell in the top bar: the unread count, and a list of the latest
// notifications. Opening one goes to its ticket and marks it read.
const router = useRouter()
const open = ref(false)
const root = ref(null)

let stop
onMounted(() => {
  loadNotifications()
  stop = onNotificationsChanged(loadNotifications)
  document.addEventListener('click', outside)
})
onUnmounted(() => {
  stop?.()
  document.removeEventListener('click', outside)
})

function outside(e) {
  if (open.value && root.value && !root.value.contains(e.target)) open.value = false
}

function toggle() {
  open.value = !open.value
  if (open.value) loadNotifications()
}

function go(n) {
  open.value = false
  readNotification(n)
  router.push(`/tickets/${n.ticket}`)
}

function text(n) {
  const who = n.actor || 'Someone'
  switch (n.kind) {
    case 'assigned':
      return `${who} assigned ${n.ticket} to you`
    case 'assigned_group':
      return `${who} assigned ${n.ticket} to ${n.detail || 'your group'}`
    case 'note':
      return `${who} added a note to ${n.ticket}`
    case 'mention':
      return `${who} mentioned you on ${n.ticket}`
    case 'status':
      return `${who} set ${n.ticket} to ${statusLabel(n.detail)}`
    case 'sla_warning':
      return `${n.ticket} is due soon: ${n.detail}`
    case 'sla_breached':
      return `${n.ticket} is overdue: ${n.detail}`
    default:
      return `${who} changed ${n.ticket}`
  }
}

function ago(iso) {
  const s = Math.max(0, (Date.now() - new Date(iso)) / 1000)
  if (s < 60) return 'just now'
  if (s < 3600) return `${Math.floor(s / 60)} min ago`
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`
  return new Date(iso).toLocaleDateString()
}
</script>

<template>
  <div ref="root" class="bell">
    <button
      class="link bell-button"
      :aria-label="notifications.unread ? `Notifications, ${notifications.unread} unread` : 'Notifications'"
      :aria-expanded="open"
      @click="toggle"
    >
      <svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
        <path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9" /><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0" />
      </svg>
      <span v-if="notifications.unread" class="bell-count">{{ notifications.unread > 99 ? '99+' : notifications.unread }}</span>
    </button>
    <div v-if="open" class="bell-panel card">
      <div class="section-title">
        <strong>Notifications</strong>
        <button v-if="notifications.unread" class="link small" @click="readAllNotifications">Mark all read</button>
      </div>
      <ul v-if="notifications.items.length" class="bell-list">
        <li v-for="n in notifications.items" :key="n.id" :class="{ unread: !n.read }">
          <button class="link" @click="go(n)">
            <span>{{ text(n) }}</span>
            <span class="muted small">{{ n.ticket_title }}</span>
            <span v-if="n.kind === 'note' && n.detail" class="muted small">“{{ n.detail }}”</span>
            <span class="muted small">{{ ago(n.created_at) }}</span>
          </button>
        </li>
      </ul>
      <p v-else class="muted small">
        Nothing yet. You'll be told here when someone assigns you a ticket, or adds a note to or changes the status of
        a ticket you opened or are assigned to.
      </p>
    </div>
  </div>
</template>
