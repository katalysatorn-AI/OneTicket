// The simple queue builder: a few fields that turn into a query in search
// syntax, and back again when a query only uses what the fields can say.
import { tokens, asFilter, quote } from './search'
import { STATUSES } from './api'

// status: '' (any), 'open', 'done' or one status; group: '' (any), 'none'
// or a group name; assignee: '' (anyone), 'me', 'none' or a username;
// contact: '' or a contact name; topLevel: only top-level tickets; words:
// free text the title or description must match.
export const emptyBuilder = () => ({ status: 'open', group: '', assignee: '', contact: '', topLevel: false, words: '' })

export function toQuery(b) {
  const out = []
  if (b.status === 'open' || b.status === 'done') out.push(`is:${b.status}`)
  else if (b.status) out.push(`status:${b.status}`)
  if (b.group) out.push(`group:${quote(b.group)}`)
  if (b.assignee) out.push(`assigned:${quote(b.assignee)}`)
  if (b.contact) out.push(`contact:${quote(b.contact)}`)
  if (b.topLevel) out.push('parent:none')
  if (b.words.trim()) out.push(b.words.trim())
  return out.join(' ')
}

// The builder fields for a query, or null if the query says more than the
// builder can show (other filters, negations, several values).
export function fromQuery(q) {
  const b = { ...emptyBuilder(), status: '' }
  const words = []
  const seen = new Set()
  for (const t of tokens(q)) {
    const f = asFilter(t.text)
    if (!f) {
      if (t.text.startsWith('-')) return null
      words.push(t.text)
      continue
    }
    if (f.negate || f.value.includes(',') || !f.value) return null
    const v = f.value
    const field = { is: 'status', status: 'status', group: 'group', assigned: 'assignee', contact: 'contact', parent: 'topLevel' }[f.key]
    if (!field || seen.has(field)) return null
    seen.add(field)
    if (f.key === 'is') {
      if (v !== 'open' && v !== 'done') return null
      b.status = v
    } else if (f.key === 'status') {
      if (!STATUSES.includes(v)) return null
      b.status = v
    } else if (f.key === 'parent') {
      if (v !== 'none') return null
      b.topLevel = true
    } else {
      b[field] = v
    }
  }
  b.words = words.join(' ')
  return b
}
