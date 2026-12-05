// The History card on a ticket or CI: notes, and (optionally) every other
// change from GET /api/tickets/{id}/history or /api/cis/{id}/history, in one
// timeline.

// Field names as the ticket and CI pages call them.
export const FIELD_LABELS = {
  name: 'Name',
  kind: 'Kind',
  owner_group: 'Owner group',
  contact: 'Contact',
  title: 'Short description',
  description: 'Description',
  status: 'Status',
  group: 'Assignment group',
  assignee: 'Assignee',
  parent: 'Parent ticket',
  impact: 'Users affected',
  degradation: 'Degradation',
  priority: 'Priority',
  attachment: 'Attachment',
  due_at: 'Due date',
  resolve_children: 'Resolve children with this ticket',
  resolve_when_children_done: 'Resolve when all children are done',
}

// Who made a change: the user, how (a webhook, the resolve rules...), or both.
export function who(e) {
  if (e.actor && e.via) return `${e.actor}, via ${e.via}`
  return e.actor || e.via || 'OneTicket'
}

// Notes (oldest first) and change events (newest first, as the API sends
// them) as one list, newest first: [{ kind: 'note' | 'change', key, at, item }].
// Note events are left out, since the notes themselves are shown. At the same
// second, changes come after notes, so "opened the ticket" is always last,
// except a note's email, which comes before (above) the note.
export function timeline(notes, events) {
  const rows = [
    ...(events || [])
      .filter((e) => e.field !== 'note')
      .map((e) => ({ kind: 'change', key: `change-${e.id}`, at: e.created_at, id: e.id, item: e })),
    ...(notes || []).map((n) => ({ kind: 'note', key: `note-${n.id}`, at: n.created_at, id: n.id, item: n })),
  ]
  const rank = (r) => (r.kind === 'note' ? 1 : r.item.field.startsWith('email_') ? 2 : 0)
  return rows.sort((a, b) => (a.at > b.at ? -1 : a.at < b.at ? 1 : rank(b) - rank(a) || b.id - a.id))
}
