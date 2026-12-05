// The signed-in user's preferences, stored server-side (/api/preferences) so
// they follow the user between browsers. The server stores any JSON per key;
// the keys and their defaults live here.
import { reactive } from 'vue'
import { api } from './api'

export const DEFAULTS = {
  // 'auto' follows the operating system's light/dark setting.
  theme: 'auto',
  // Accent colour: one of ACCENTS in theme.js, or 'custom' for accent.custom.
  accent: 'blue',
  'accent.custom': '#2f6fde',
  'ticketList.filters': { status: '', topLevelOnly: true },
  // Email me when a ticket is assigned to me (read by the server too).
  'email.assigned': true,
  // Queue ID the logo and the base URL open, or null for all tickets.
  'home.queue': null,
}

// Only the keys the user has changed; everything else comes from DEFAULTS.
const saved = reactive({})

export function getPref(key) {
  return key in saved ? saved[key] : DEFAULTS[key]
}

export async function loadPrefs() {
  clearPrefs()
  try {
    Object.assign(saved, await api.preferences())
  } catch {
    // Not fatal: the defaults still work.
  }
}

export function clearPrefs() {
  for (const k of Object.keys(saved)) delete saved[k]
}

// Updates the preference straight away and saves it in the background.
export async function setPref(key, value) {
  saved[key] = value
  await api.updatePreferences({ [key]: value })
}
