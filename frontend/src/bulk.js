// Bulk edit (POST /api/tickets/bulk).

// The change to send: only fields that were chosen. '' means "leave as is";
// 'none' (group or assignee) means "clear it".
export function bulkChanges({ status = '', priority = '', group = '', assignee = '' }) {
  const c = {}
  if (status) c.status = status
  if (priority) c.priority = Number(priority)
  if (group) c.assignment_group_id = group === 'none' ? null : Number(group)
  if (assignee) c.assignee_id = assignee === 'none' ? null : Number(assignee)
  return c
}

// [{ id, error }] -> "Changed 3 tickets. 1 not changed: TICK00002 (ticket is closed)."
export function bulkSummary(outcomes) {
  const failed = outcomes.filter((o) => o.error)
  const changed = outcomes.length - failed.length
  let s = `Changed ${changed} ticket${changed === 1 ? '' : 's'}.`
  if (failed.length) s += ` ${failed.length} not changed: ${failed.map((o) => `${o.id} (${o.error})`).join(', ')}.`
  return s
}
