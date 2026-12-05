// The instance's title (Settings › Personalisation, or ONETICKET_TITLE on
// the server), shown in the browser tab and the top-left, so environments
// are easy to tell apart. Cached in localStorage so index.html can set the
// tab title before the app loads.
import { reactive, watch } from 'vue'
import { api } from './api'

export const TITLE_KEY = 'oneticket.title'

function cached() {
  try {
    return localStorage.getItem(TITLE_KEY)
  } catch {
    return null
  }
}

export const branding = reactive({ title: cached() || 'OneTicket' })

export async function loadBranding() {
  try {
    Object.assign(branding, await api.branding())
  } catch {
    // Not fatal: keep the cached or default title.
  }
}

export function startBranding() {
  watch(
    () => branding.title,
    (title) => {
      document.title = title
      try {
        localStorage.setItem(TITLE_KEY, title)
      } catch {
        // storage blocked; the server copy is the source of truth anyway
      }
    },
    { immediate: true },
  )
  loadBranding()
}
