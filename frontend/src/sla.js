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

// "4 h", "3 days 2 h", "15 min": a length of time in minutes.
export function duration(mins) {
  const m = Math.round(Math.abs(mins))
  const d = Math.floor(m / 1440)
  const h = Math.floor((m % 1440) / 60)
  const r = m % 60
  const parts = [d && `${d} ${d === 1 ? 'day' : 'days'}`, h && `${h} h`, !d && r && `${r} min`].filter(Boolean)
  return parts.join(' ') || '0 min'
}

// The SLA table on a ticket: one row each for the response and the
// resolution, when the ticket has that target.
// [{ name, target, due, at, state, margin }]: target is a duration, at the
// time it was met (or null), margin "2 h left" / "30 min late" / "1 h early".
export function slaRows(t, now = Date.now()) {
  const mins = (a, b) => (new Date(b) - new Date(a)) / 60000
  const row = (name, due, at, state, fromHand) => {
    const end = at || now
    const diff = mins(end, due) // > 0: before the due time
    const margin = at
      ? diff >= 0 ? `${duration(diff)} early` : `${duration(diff)} late`
      : diff >= 0 ? `${duration(diff)} left` : `${duration(diff)} over`
    return { name, target: fromHand ? 'set by hand' : duration(mins(t.created_at, due)), due, at, state, margin }
  }
  const rows = []
  if (t.respond_by) {
    const at = t.responded_at || null
    rows.push(row('Response', t.respond_by, at, t.response_sla, false))
    if (!at && !t.response_sla) rows[rows.length - 1].margin = 'not needed'
  }
  if (t.due_at) {
    const done = ['resolved', 'closed'].includes(t.status)
    rows.push(row('Resolution', t.due_at, done ? t.resolved_at || t.closed_at || t.updated_at : null, t.sla, t.due_by_hand))
  }
  return rows
}
