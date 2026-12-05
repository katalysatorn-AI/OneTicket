// Applies the user's theme preference ('auto', 'light' or 'dark') by setting
// data-theme on <html>; style.css keys the colours off it. 'auto' removes the
// attribute so prefers-color-scheme decides. The choice is also cached in
// localStorage so index.html can apply it before the app loads (no flash of
// the wrong theme on reload).
//
// The accent colour works the same way through data-accent: one of ACCENTS,
// each defined in style.css with a light- and a dark-theme shade. Blue, the
// default, removes the attribute. 'custom' uses the user's own colour (the
// 'accent.custom' preference, '#rrggbb') in both themes, set as inline CSS
// variables, with black or white text on it, whichever contrasts more.
import { watch } from 'vue'
import { getPref } from './prefs'

export const THEME_KEY = 'oneticket.theme'
// Cached for index.html: a preset name or '#rrggbb', plus the text colour
// to use on it.
export const ACCENT_KEY = 'oneticket.accent'
export const ON_ACCENT_KEY = 'oneticket.onAccent'

export const ACCENTS = [
  { value: 'blue', label: 'Blue' },
  { value: 'purple', label: 'Purple' },
  { value: 'teal', label: 'Teal' },
  { value: 'green', label: 'Green' },
  { value: 'orange', label: 'Orange' },
  { value: 'pink', label: 'Pink' },
]

// '#abc', 'abc', '#aabbcc' or 'aabbcc' (any case) -> '#aabbcc'; else null.
export function normalizeHex(input) {
  const m = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(String(input ?? '').trim())
  if (!m) return null
  let h = m[1].toLowerCase()
  if (h.length === 3) h = h.replace(/./g, (c) => c + c)
  return `#${h}`
}

// Black or white, whichever has the higher WCAG contrast against hex.
export function textOn(hex) {
  const lin = (i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4
  }
  const l = 0.2126 * lin(1) + 0.7152 * lin(3) + 0.0722 * lin(5)
  return 1.05 / (l + 0.05) >= (l + 0.05) / 0.05 ? '#fff' : '#000'
}

function remember(key, value) {
  try {
    localStorage.setItem(key, value)
  } catch {
    // storage blocked; the server copy is the source of truth anyway
  }
}

function apply(theme) {
  const el = document.documentElement
  if (theme === 'light' || theme === 'dark') el.dataset.theme = theme
  else delete el.dataset.theme
  remember(THEME_KEY, theme)
}

const CUSTOM_VARS = ['--accent-light', '--accent-dark', '--on-accent']

function applyAccent([accent, custom]) {
  const el = document.documentElement
  const hex = accent === 'custom' ? normalizeHex(custom) : null
  if (hex) {
    const on = textOn(hex)
    delete el.dataset.accent
    el.style.setProperty('--accent-light', hex)
    el.style.setProperty('--accent-dark', hex)
    el.style.setProperty('--on-accent', on)
    remember(ACCENT_KEY, hex)
    remember(ON_ACCENT_KEY, on)
    return
  }
  for (const v of CUSTOM_VARS) el.style.removeProperty(v)
  if (accent !== 'blue' && ACCENTS.some((a) => a.value === accent)) el.dataset.accent = accent
  else delete el.dataset.accent
  remember(ACCENT_KEY, el.dataset.accent || 'blue')
}

export function startTheme() {
  watch(() => getPref('theme'), apply, { immediate: true })
  watch(() => [getPref('accent'), getPref('accent.custom')], applyAccent, { immediate: true })
}
