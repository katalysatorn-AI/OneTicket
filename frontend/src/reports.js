// Reports (backend reports.rs).

// 0.5 -> "30 min", 26 -> "1.1 days"; null -> "–".
export function hours(h) {
  if (h == null) return '–'
  if (h < 1) return `${Math.max(1, Math.round(h * 60))} min`
  if (h < 48) return `${h < 10 ? h.toFixed(1).replace(/\.0$/, '') : Math.round(h)} h`
  const d = h / 24
  return `${d < 10 ? d.toFixed(1).replace(/\.0$/, '') : Math.round(d)} days`
}

// Satisfaction average (1 to 5) -> "4.2 / 5"; null -> "–".
export const rating = (avg) => (avg == null ? '–' : `${avg.toFixed(1)} / 5`)

// Share of surveys answered -> "75%"; nothing sent -> "–".
export const responseRate = (sent, answered) => (sent ? `${Math.round((100 * answered) / sent)}%` : '–')

// Answers per rating [n1..n5] -> rows from 5 down to 1, each with its
// share of all answers in percent (for the bars).
export function ratingRows(counts) {
  const total = counts.reduce((a, b) => a + b, 0)
  return counts
    .map((n, i) => ({ rating: i + 1, count: n, percent: total ? Math.round((100 * n) / total) : 0 }))
    .reverse()
}

// A Date as YYYY-MM-DD in UTC (the period the backend uses).
export const isoDay = (d) => d.toISOString().slice(0, 10)

// Quick periods: [label, from, to] for today's date.
export function presets(now = new Date()) {
  const day = 86400000
  const today = isoDay(now)
  const back = (n) => isoDay(new Date(now.getTime() - n * day))
  const monthStart = `${today.slice(0, 8)}01`
  const prev = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), 0))
  return [
    ['Last 7 days', back(6), today],
    ['Last 30 days', back(29), today],
    ['This month', monthStart, today],
    ['Last month', `${isoDay(prev).slice(0, 8)}01`, isoDay(prev)],
    ['Last 12 months', back(364), today],
  ]
}
