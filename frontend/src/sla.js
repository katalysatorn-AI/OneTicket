// SLAs: due dates and response targets (backend sla.rs).

// Ticket `sla` states, and how to show them.
export const SLA_LABELS = {
  on_track: 'On track',
  due_soon: 'Due soon',
  overdue: 'Overdue',
  met: 'Met',
  missed: 'Missed',
}

// Response states (`response_sla`).
export const RESPONSE_LABELS = {
  pending: 'Awaiting response',
  overdue: 'Response overdue',
  met: 'Responded in time',
  missed: 'Responded late',
}

const UNITS = [
  ['days', 24 * 60],
  ['hours', 60],
  ['minutes', 1],
]

// 240 -> { value: 4, unit: 'hours' }: the largest unit that divides it.
// null -> { value: '', unit: 'hours' } (no target).
export function splitMinutes(m) {
  if (m == null) return { value: '', unit: 'hours' }
  const [unit, size] = UNITS.find(([, size]) => m % size === 0)
  return { value: m / size, unit }
}

// The reverse; an empty value means no target (null).
export function joinMinutes({ value, unit }) {
  if (value === '' || value == null) return null
  const size = UNITS.find(([u]) => u === unit)?.[1] ?? 1
  return Math.round(Number(value) * size)
}

// "in 3 h", "2 days ago": how far `iso` is from `now`.
export function relative(iso, now = Date.now()) {
  const mins = Math.round((new Date(iso) - now) / 60000)
  const a = Math.abs(mins)
  const span = a < 60 ? `${a} min` : a < 48 * 60 ? `${Math.floor(a / 60)} h` : `${Math.floor(a / 1440)} days`
  return mins >= 0 ? `in ${span}` : `${span} ago`
}

// An ISO time as the value of an <input type="datetime-local">, in local
// time, and back.
export function toLocalInput(iso) {
  if (!iso) return ''
  const d = new Date(iso)
  const pad = (n) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`
}
export function fromLocalInput(v) {
  return v ? new Date(v).toISOString().replace(/\.\d{3}Z$/, 'Z') : null
}
