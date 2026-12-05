// Helpers for live updates: copy only what changed from fresh API data into
// reactive state, so Vue re-renders just the parts that differ and leaves
// the rest of the page (and anything being typed) alone.

const same = (a, b) => a === b || JSON.stringify(a) === JSON.stringify(b)

// Updates `target`'s keys from `next` where the value differs; removes keys
// `next` no longer has.
export function assignChanged(target, next) {
  for (const k of Object.keys(target)) if (!(k in next)) delete target[k]
  for (const [k, v] of Object.entries(next)) if (!same(target[k], v)) target[k] = v
}

// Makes `list` (a reactive array of objects with `id`) match `next`, keeping
// the existing object for every item that is still there.
export function mergeById(list, next) {
  const old = new Map(list.map((x) => [x.id, x]))
  const merged = next.map((item) => {
    const existing = old.get(item.id)
    if (!existing) return item
    assignChanged(existing, item)
    return existing
  })
  if (merged.length !== list.length || merged.some((x, i) => x !== list[i])) {
    list.splice(0, list.length, ...merged)
  }
}
