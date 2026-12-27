// Recurring tickets (backend recurring.rs): schedules in words, and the form.

export const WEEKDAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'] // 1 to 7

export const PLACEHOLDERS = { date: '2026-12-28', month: 'December 2026', week: '2026-W53', year: '2026' }

const ordinal = (n) => {
  const teen = n % 100 >= 11 && n % 100 <= 13
  return n + ((!teen && { 1: 'st', 2: 'nd', 3: 'rd' }[n % 10]) || 'th')
}

// "Every 2 weeks on Mon, Fri at 09:00"
export function describe(s) {
  const every = s.every === 1 ? `Every ${s.unit}` : `Every ${s.every} ${s.unit}s`
  const on =
    s.unit === 'week' ? ` on ${s.weekdays.map((d) => WEEKDAYS[d - 1]).join(', ')}`
    : s.unit === 'month' ? ` on the ${ordinal(s.month_day)}`
    : ''
  return `${every}${on} at ${s.at_time}`
}

const two = (n) => String(n).padStart(2, '0')

// An empty form: monthly, on today's day, in the browser's time zone.
export function blank(now = new Date(), timezone = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC') {
  return {
    title: '',
    description: '',
    contacts: [],
    cis: [],
    impact: 'one',
    degradation: 'minor',
    group: '',
    enabled: true,
    unit: 'month',
    every: 1,
    weekdays: [now.getDay() || 7],
    month_day: now.getDate(),
    start_on: `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`,
    at_time: '09:00',
    timezone,
  }
}

// A saved one as the form's fields. What its unit doesn't use gets a default,
// so switching units starts from something sensible.
export function toForm(r) {
  const s = r.schedule
  const d = blank()
  return {
    ...d,
    id: r.id,
    title: r.title,
    description: r.description,
    contacts: [...r.contacts],
    cis: [...r.cis],
    impact: r.impact,
    degradation: r.degradation,
    group: r.assignment_group_id ?? '',
    enabled: r.enabled,
    ...s,
    weekdays: s.weekdays.length ? [...s.weekdays] : d.weekdays,
    month_day: s.month_day ?? d.month_day,
  }
}

// The form as the API's body.
export function toBody(f) {
  return {
    title: f.title,
    description: f.description,
    impact: f.impact,
    degradation: f.degradation,
    assignment_group_id: f.group || null,
    contact_ids: f.contacts.map((c) => c.id),
    ci_ids: f.cis.map((c) => c.id),
    enabled: f.enabled,
    schedule: {
      unit: f.unit,
      every: Number(f.every),
      weekdays: f.unit === 'week' ? [...f.weekdays].sort() : [],
      month_day: f.unit === 'month' ? Number(f.month_day) : null,
      start_on: f.start_on,
      at_time: f.at_time,
      timezone: f.timezone,
    },
  }
}
