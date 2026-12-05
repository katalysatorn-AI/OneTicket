// Ticket priority: P1 (highest) to P4, from users affected (impact) and how
// badly (degradation), through the matrix in Settings › Tickets.

// Fewest users first.
export const IMPACTS = [
  { value: 'one', label: 'One person' },
  { value: 'team', label: 'A team' },
  { value: 'site', label: 'A site or department' },
  { value: 'everyone', label: 'Everyone' },
]

// Mildest first.
export const DEGRADATIONS = [
  { value: 'minor', label: 'Minor inconvenience' },
  { value: 'degraded', label: 'Degraded or slow' },
  { value: 'partial', label: 'Partly unusable' },
  { value: 'down', label: 'Completely down' },
]

export const PRIORITIES = [1, 2, 3, 4]

export const priorityLabel = (p) => (p ? `P${p}` : '—')

const labelOf = (list, v) => list.find((x) => x.value === v)?.label ?? v
export const impactLabel = (v) => labelOf(IMPACTS, v)
export const degradationLabel = (v) => labelOf(DEGRADATIONS, v)

// The matrix's priority for a pair; matrix is GET /api/priority's
// [{ impact, degradation, priority }].
export function lookup(matrix, impact, degradation) {
  return (matrix || []).find((c) => c.impact === impact && c.degradation === degradation)?.priority ?? null
}

// The matrix as rows (impacts) of cells (degradations), for editing.
export function grid(matrix) {
  return IMPACTS.map((i) => ({
    impact: i,
    cells: DEGRADATIONS.map((d) => ({ degradation: d, priority: lookup(matrix, i.value, d.value) ?? 4 })),
  }))
}

// Back to the API's list.
export function fromGrid(rows) {
  return rows.flatMap((r) => r.cells.map((c) => ({ impact: r.impact.value, degradation: c.degradation.value, priority: Number(c.priority) })))
}
