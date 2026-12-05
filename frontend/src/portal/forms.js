// Service portal form logic: the catalogue and the values a requester fills in.

// The built-in general request, open to everyone.
export const GENERAL = {
  id: 'general',
  name: 'General request',
  description: "Anything that isn't in the catalogue: describe what you need or what's wrong.",
  category: '',
  variables: [],
}

// Forms grouped by category, in order: [{ category, forms }]. Forms without
// a category come first, under "".
export function byCategory(forms) {
  const groups = new Map()
  for (const f of forms) {
    const c = f.category || ''
    if (!groups.has(c)) groups.set(c, [])
    groups.get(c).push(f)
  }
  return [...groups.entries()]
    .sort(([a], [b]) => (a === '' ? -1 : b === '' ? 1 : a.localeCompare(b)))
    .map(([category, forms]) => ({ category, forms }))
}

// Empty values for a form's variables: { key: '' }.
export function emptyValues(form) {
  return Object.fromEntries(form.variables.map((v) => [v.key, '']))
}

// Labels of required variables that are still empty.
export function missing(form, values) {
  return form.variables.filter((v) => v.required && !String(values[v.key] ?? '').trim()).map((v) => v.label)
}

// Matches a form by words in its name, description or category.
export function matches(form, q) {
  const words = q.toLowerCase().split(/\s+/).filter(Boolean)
  const text = `${form.name} ${form.description} ${form.category}`.toLowerCase()
  return words.every((w) => text.includes(w))
}

export const STATUS_LABELS = {
  open: 'Open',
  in_progress: 'In progress',
  blocked: 'Waiting',
  resolved: 'Resolved',
  closed: 'Closed',
}
