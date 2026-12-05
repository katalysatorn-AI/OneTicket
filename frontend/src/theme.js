// Applies the user's theme preference ('auto', 'light' or 'dark') by setting
// data-theme on <html>; style.css keys the colours off it. 'auto' removes the
// attribute so prefers-color-scheme decides. The choice is also cached in
// localStorage so index.html can apply it before the app loads (no flash of
// the wrong theme on reload).
//
// The accent colour works the same way through data-accent: one of ACCENTS,
// each defined in style.css with a light- and a dark-theme shade. Blue, the
// default, removes the attribute.
import { watch } from 'vue'
import { getPref } from './prefs'

export const THEME_KEY = 'oneticket.theme'
export const ACCENT_KEY = 'oneticket.accent'

export const ACCENTS = [
  { value: 'blue', label: 'Blue' },
  { value: 'purple', label: 'Purple' },
  { value: 'teal', label: 'Teal' },
  { value: 'green', label: 'Green' },
  { value: 'orange', label: 'Orange' },
  { value: 'pink', label: 'Pink' },
]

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

function applyAccent(accent) {
  const el = document.documentElement
  if (accent !== 'blue' && ACCENTS.some((a) => a.value === accent)) el.dataset.accent = accent
  else delete el.dataset.accent
  remember(ACCENT_KEY, accent)
}

export function startTheme() {
  watch(() => getPref('theme'), apply, { immediate: true })
  watch(() => getPref('accent'), applyAccent, { immediate: true })
}
