// Canned responses (backend canned.rs): placeholders filled in from the
// ticket when a response is inserted into a note.

export const PLACEHOLDERS = {
  contact: "the first contact's name",
  contacts: "every contact's name",
  ticket: 'the ticket number',
  title: 'the ticket title',
  status: 'the status',
  assignee: 'the assignee',
  group: 'the assignment group',
  me: 'your name',
}

const STATUS = { open: 'open', in_progress: 'in progress', blocked: 'blocked', resolved: 'resolved', closed: 'closed' }

// The text with {placeholders} filled in. Unknown ones are left as they are,
// known ones without a value become empty, and {contact} / {contacts} fall
// back to "there", so "Hi {contact}" still reads well.
export function fill(body, ticket, me) {
  const contacts = ticket?.contacts ?? []
  const values = {
    contact: contacts[0]?.name || 'there',
    contacts: contacts.map((c) => c.name).join(', ') || 'there',
    ticket: ticket?.id ?? '',
    title: ticket?.title ?? '',
    status: STATUS[ticket?.status] ?? ticket?.status ?? '',
    assignee: ticket?.assignee ?? '',
    group: ticket?.assignment_group ?? '',
    me: me?.display_name || me?.username || '',
  }
  return body.replace(/\{(\w+)\}/g, (m, k) => (k in values ? String(values[k]) : m))
}

// Where to put inserted text: after what's written, separated by a blank line.
export function insert(current, text) {
  return current.trim() ? `${current.replace(/\s+$/, '')}\n\n${text}` : text
}
