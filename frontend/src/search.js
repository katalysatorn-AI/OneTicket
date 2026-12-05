// Search query helpers shared by the top bar and the search page: splitting a
// query into tokens, the inline filters (key:value) and their autocomplete.
// The backend (src/search/query.rs) does the real parsing; keep the keys and
// aliases here in step with it.
import { api, STATUSES, statusLabel } from './api'

export const KIND_LABELS = {
  ticket: 'Ticket',
  note: 'Note',
  contact: 'Contact',
  user: 'User',
  group: 'Group',
  monitor: 'Health check',
  ci: 'Configuration Item',
  page: 'Page',
}

let usersCache
async function users() {
  usersCache ??= api.users().catch(() => [])
  return usersCache
}

let groupsCache
async function groups() {
  groupsCache ??= api.groups().catch(() => [])
  return groupsCache
}

export const quote = (v) => (/[\s,]/.test(v) ? `"${v}"` : v)

async function userValues(extra) {
  const list = (await users()).filter((u) => u.is_active)
  return [
    ...extra,
    ...list.map((u) => ({ value: u.username, label: u.display_name || u.username, hint: u.display_name ? `@${u.username}` : '' })),
  ]
}

// Each filter: its key, other names the backend accepts, a short
// description, and its values for autocomplete (given what's typed so far).
export const FILTERS = [
  { key: 'type', aliases: ['kind', 'in'], hint: 'ticket, note, contact, user…', values: async () => Object.entries(KIND_LABELS).map(([value, label]) => ({ value, label })) },
  { key: 'status', aliases: ['state'], hint: 'ticket status', values: async () => STATUSES.map((s) => ({ value: s, label: statusLabel(s) })) },
  { key: 'priority', aliases: ['prio'], hint: 'P1 (highest) to P4', values: async () => [1, 2, 3, 4].map((p) => ({ value: `p${p}`, label: `P${p}` })) },
  {
    key: 'is',
    aliases: [],
    hint: 'open, done, unassigned, mine…',
    values: async () => [
      { value: 'open', label: 'Open', hint: 'not resolved or closed' },
      { value: 'done', label: 'Done', hint: 'resolved or closed' },
      { value: 'mine', label: 'Mine', hint: 'assigned to me' },
      { value: 'unassigned', label: 'Unassigned' },
      { value: 'overdue', label: 'Overdue', hint: 'past its due date' },
      { value: 'due_soon', label: 'Due soon', hint: 'close to or past its due date' },
      { value: 'public', label: 'Public notes' },
      { value: 'internal', label: 'Internal notes' },
    ],
  },
  {
    key: 'assigned',
    aliases: ['assignee', 'assigned_to', 'to'],
    hint: 'who a ticket is assigned to',
    values: () => userValues([{ value: 'me', label: 'Me' }, { value: 'none', label: 'Nobody', hint: 'unassigned' }]),
  },
  { key: 'by', aliases: ['author', 'creator', 'created_by'], hint: 'who opened the ticket or wrote the note', values: () => userValues([{ value: 'me', label: 'Me' }]) },
  {
    key: 'contact',
    aliases: ['caller'],
    hint: 'the affected user / caller',
    values: async (typed) => (await api.contacts(typed).catch(() => [])).slice(0, 8).map((c) => ({ value: c.name, label: c.name, hint: c.email || '' })),
  },
  {
    key: 'group',
    aliases: ['team', 'assignment_group'],
    hint: 'the ticket’s assignment group',
    values: async () => [
      { value: 'none', label: 'No group' },
      ...(await groups()).filter((g) => g.is_assignment).map((g) => ({ value: g.name, label: g.name })),
    ],
  },
  {
    key: 'ci',
    aliases: ['asset', 'cis'],
    hint: 'a Configuration Item the ticket is about (CI00001 or name)',
    values: async (typed) => [
      { value: 'none', label: 'No Configuration Item' },
      ...(await api.cis({ q: typed }).catch(() => [])).slice(0, 8).map((c) => ({ value: c.id, label: c.name, hint: c.id })),
    ],
  },
  {
    key: 'cikind',
    aliases: ['ci_kind', 'assetkind', 'asset_kind'],
    hint: 'the kind of a Configuration Item the ticket is about',
    values: async () => (await api.ciKinds().catch(() => [])).map((k) => ({ value: k.name, label: k.name })),
  },
  { key: 'parent', aliases: ['under'], hint: 'children of a ticket (TICK00001), or none for top-level', values: async () => [{ value: 'none', label: 'None', hint: 'top-level tickets' }] },
  { key: 'after', aliases: ['since'], hint: 'created after: 2026-12-01, today, 7d', values: async () => dateValues() },
  { key: 'before', aliases: ['until'], hint: 'created before: 2026-12-01, 30d', values: async () => dateValues() },
]

function dateValues() {
  return [
    { value: 'today', label: 'Today' },
    { value: 'yesterday', label: 'Yesterday' },
    { value: '7d', label: '7 days ago' },
    { value: '30d', label: '30 days ago' },
    { value: '1y', label: 'A year ago' },
  ]
}

export function filterFor(key) {
  const k = key.toLowerCase()
  return FILTERS.find((f) => f.key === k || f.aliases.includes(k))
}

// Tokens of a query with their positions: { start, end, text } where text
// keeps its quotes. Whitespace inside double quotes doesn't split.
export function tokens(q) {
  const out = []
  let start = -1
  let inQuotes = false
  for (let i = 0; i <= q.length; i++) {
    const c = q[i]
    const end = i === q.length || (/\s/.test(c) && !inQuotes)
    if (end) {
      if (start >= 0) out.push({ start, end: i, text: q.slice(start, i) })
      start = -1
      continue
    }
    if (start < 0) start = i
    if (c === '"') inQuotes = !inQuotes
  }
  return out
}

const unquote = (s) => s.replace(/"/g, '')

// A token as a filter, if it is one: { key, value, negate, filter }.
export function asFilter(text) {
  const negate = text.startsWith('-') && text.length > 1
  const body = negate ? text.slice(1) : text
  if (body.startsWith('"')) return null
  const i = body.indexOf(':')
  if (i < 0) return null
  const filter = filterFor(body.slice(0, i))
  if (!filter) return null
  return { key: filter.key, value: unquote(body.slice(i + 1)), negate, filter }
}

// The filters in a query, with where they are (for chips that remove them).
export function filtersIn(q) {
  return tokens(q)
    .map((t) => ({ ...t, ...asFilter(t.text) }))
    .filter((t) => t.key && t.value)
}

// The words of a query (not filters, not -excluded), for highlighting.
export function wordsIn(q) {
  return tokens(q)
    .filter((t) => !asFilter(t.text) && !t.text.startsWith('-'))
    .map((t) => unquote(t.text).toLowerCase())
    .filter(Boolean)
}

export function removeToken(q, t) {
  return (q.slice(0, t.start) + q.slice(t.end)).replace(/\s{2,}/g, ' ').trim()
}

// Autocomplete for the token at the caret: filter keys while typing a word
// that could start one, or values once the key and colon are typed. Each
// suggestion has the text to put in place of the token.
export async function suggest(q, caret) {
  const tok = tokens(q).find((t) => caret >= t.start && caret <= t.end) ?? { start: caret, end: caret, text: '' }
  const negate = tok.text.startsWith('-')
  const prefix = negate ? '-' : ''
  const body = negate ? tok.text.slice(1) : tok.text
  const colon = body.indexOf(':')

  if (colon < 0) {
    // Only offer keys at the start of a word, not inside quotes.
    if (body.startsWith('"')) return { token: tok, items: [] }
    const typed = body.toLowerCase()
    const items = FILTERS.filter((f) => [f.key, ...f.aliases].some((k) => k.startsWith(typed)))
      .filter(() => typed.length > 0 || q.trim() === '')
      .map((f) => ({ kind: 'key', label: `${prefix}${f.key}:`, hint: f.hint, insert: `${prefix}${f.key}:`, keepOpen: true }))
    return { token: tok, items: typed ? items.slice(0, 4) : items }
  }

  const filter = filterFor(body.slice(0, colon))
  if (!filter) return { token: tok, items: [] }
  // Values already typed before a comma stay; suggest for the last one.
  const rawValue = body.slice(colon + 1)
  const comma = rawValue.lastIndexOf(',')
  const done = comma >= 0 ? rawValue.slice(0, comma + 1) : ''
  const typed = unquote(rawValue.slice(comma + 1)).toLowerCase()
  const values = await filter.values(typed)
  const items = values
    .filter((v) => !typed || v.value.toLowerCase().includes(typed) || v.label.toLowerCase().includes(typed))
    .slice(0, 8)
    .map((v) => ({
      kind: 'value',
      label: v.label,
      hint: v.hint || (v.value !== v.label.toLowerCase() ? `${filter.key}:${v.value}` : ''),
      insert: `${prefix}${filter.key}:${done}${quote(v.value)} `,
    }))
  return { token: tok, items }
}

// Puts a suggestion in place of its token; returns the new query and caret.
export function applySuggestion(q, token, insert) {
  const after = q.slice(token.end).replace(/^ /, insert.endsWith(' ') ? '' : ' ')
  const text = q.slice(0, token.start) + insert + after
  return { text, caret: token.start + insert.length }
}

// Splits text into pieces, marking those that match a search word, so
// matches can be highlighted without v-html.
export function highlight(text, words) {
  if (!text || !words.length) return [{ text: text ?? '', hit: false }]
  const escaped = words.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
  const re = new RegExp(`(${escaped.join('|')})`, 'gi')
  return text
    .split(re)
    .filter((s) => s !== '')
    .map((s) => ({ text: s, hit: words.includes(s.toLowerCase()) }))
}
