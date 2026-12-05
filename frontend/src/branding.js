// The instance's title (Settings › Personalisation, or ONETICKET_TITLE on
// the server), shown in the browser tab and the top-left, so environments
// are easy to tell apart. Cached in localStorage so index.html can set the
// tab title before the app loads. The logo (shown before the title) is
// cached too, so the top bar doesn't flash the default on reload.
import { reactive, watch } from 'vue'
import { api } from './api'

export const TITLE_KEY = 'oneticket.title'
const LOGO_KEY = 'oneticket.logo'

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

export const branding = reactive({ title: cached(TITLE_KEY) || 'OneTicket', logo: cached(LOGO_KEY) })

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
  loadBranding()
}
