// The instance's title (Settings › Personalisation, or ONETICKET_TITLE on
// the server), shown in the browser tab and the top-left, so environments
// are easy to tell apart. Cached in localStorage so index.html can set the
// tab title before the app loads. The logo (shown before the title) is
// cached too, so the top bar doesn't flash the default on reload.
import { reactive, watch } from 'vue'
import { api } from './api'

export const TITLE_KEY = 'oneticket.title'
const LOGO_KEY = 'oneticket.logo'
const COLOURS_KEY = 'oneticket.historyColours'

function cached(key) {
  try {
    return localStorage.getItem(key)
  } catch {
    return null
  }
}

function store(key, value) {
  try {
    if (value) localStorage.setItem(key, value)
    else localStorage.removeItem(key)
  } catch {
    // storage blocked; the server copy is the source of truth anyway
  }
}

function cachedColours() {
  try {
    return JSON.parse(cached(COLOURS_KEY)) || {}
  } catch {
    return {}
  }
}

export const branding = reactive({
  title: cached(TITLE_KEY) || 'OneTicket',
  logo: cached(LOGO_KEY),
  history_colours: cachedColours(),
})

// History entry colours (Settings › Personalisation): the CSS variables to
// set, with null for "use the stylesheet's default".
export const HISTORY_COLOURS = [
  { key: 'public', cssVar: '--note-public', label: 'Public notes', hint: 'Sent to the contact. Default: the accent colour.' },
  { key: 'internal', cssVar: '--note-internal', label: 'Internal notes', hint: 'Seen by staff only. Default: amber.', fallback: '#d4a017' },
  { key: 'change', cssVar: '--note-change', label: 'Changes', hint: 'Edits to the ticket (status, fields, links). Default: violet.', fallback: '#8b6fd6' },
]
export function historyColourVars(colours) {
  return Object.fromEntries(HISTORY_COLOURS.map((c) => [c.cssVar, colours?.[c.key] || null]))
}

function applyColours(colours) {
  const style = document.documentElement.style
  for (const [v, value] of Object.entries(historyColourVars(colours))) {
    if (value) style.setProperty(v, value)
    else style.removeProperty(v)
  }
}

// Second-level labels under which the name is one further left
// (example.co.uk, example.com.au).
const SECOND_LEVEL = new Set(['co', 'com', 'net', 'org', 'gov', 'edu', 'ac', 'govt', 'nhs'])

/** The letter for the default logo: the first letter of the site's base
 *  domain (ticket.nonprod.katalysatorn.xyz → K). For an IP address or a
 *  bare host name it falls back to the host name, then the title. */
export function initialFor(hostname, title) {
  const host = (hostname || '').toLowerCase().replace(/\.$/, '')
  const isIp = /^[\d.]+$/.test(host) || host.includes(':')
  let name = ''
  if (host && !isIp) {
    const labels = host.split('.')
    let i = labels.length - 2
    if (i > 0 && SECOND_LEVEL.has(labels[i]) && labels[i + 1].length === 2) i--
    name = labels[Math.max(i, 0)]
  }
  const letter = [...(name || title || 'O')].find((c) => /\p{L}|\p{N}/u.test(c)) || 'O'
  return letter.toUpperCase()
}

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
      store(TITLE_KEY, title)
    },
    { immediate: true },
  )
  watch(() => branding.logo, (logo) => store(LOGO_KEY, logo))
  watch(
    () => branding.history_colours,
    (c) => {
      applyColours(c)
      store(COLOURS_KEY, c && Object.values(c).some(Boolean) ? JSON.stringify(c) : null)
    },
    { immediate: true, deep: true },
  )
  loadBranding()
}
