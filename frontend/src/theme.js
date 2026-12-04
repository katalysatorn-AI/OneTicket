// Applies the user's theme preference ('auto', 'light' or 'dark') by setting
// data-theme on <html>; style.css keys the colours off it. 'auto' removes the
// attribute so prefers-color-scheme decides. The choice is also cached in
// localStorage so index.html can apply it before the app loads (no flash of
// the wrong theme on reload).
import { watch } from 'vue'
import { getPref } from './prefs'

export const THEME_KEY = 'oneticket.theme'

function apply(theme) {
  const el = document.documentElement
  if (theme === 'light' || theme === 'dark') el.dataset.theme = theme
  else delete el.dataset.theme
  try {
    localStorage.setItem(THEME_KEY, theme)
  } catch {
    // storage blocked; the server copy is the source of truth anyway
  }
}

export function startTheme() {
  watch(() => getPref('theme'), apply, { immediate: true })
}
