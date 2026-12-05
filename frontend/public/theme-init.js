// Loaded by index.html before the app, as a file rather than an inline
// script so the Content-Security-Policy can forbid inline scripts.
// Apply the last-used theme and accent colour before the app loads (see
// src/theme.js). An unknown accent matches no CSS rule, so stays blue.
try {
  const t = localStorage.getItem('oneticket.theme')
  if (t === 'light' || t === 'dark') document.documentElement.dataset.theme = t
  // And the instance's title (see src/branding.js).
  const title = localStorage.getItem('oneticket.title')
  if (title) document.title = title
  const a = localStorage.getItem('oneticket.accent')
  const s = document.documentElement.style
  if (/^#[0-9a-f]{6}$/.test(a || '')) {
    s.setProperty('--accent-light', a)
    s.setProperty('--accent-dark', a)
    s.setProperty('--on-accent', localStorage.getItem('oneticket.onAccent') || '#fff')
  } else if (a && a !== 'blue') document.documentElement.dataset.accent = a
} catch {}
