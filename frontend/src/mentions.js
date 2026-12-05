// @mention suggestions for the note editor: what's being typed after an @,
// and which people match it. The backend (watchers.rs) decides who is
// actually notified; these rules mirror its `mentioned` parser.

const WORD = /[\p{L}\p{N}._-]/u

// The mention being typed at the end of `before` (the text up to the
// cursor): { from, query }, where `from` is the offset of the @. Null when
// the cursor isn't in a mention: an @ inside a word (an email address) or
// after another @ doesn't start one.
export function mentionAt(before) {
  const m = /@([\p{L}\p{N}._-]*)$/u.exec(before)
  if (!m) return null
  const prev = before[m.index - 1]
  if (prev && (WORD.test(prev) || prev === '@')) return null
  return { from: m.index, query: m[1] }
}

// Active people (no service accounts) whose username or name contains
// `query`, without regard to case. Prefix matches come first, then by
// username; at most `limit`.
export function mentionMatches(users, query, limit = 8) {
  const q = (query || '').toLowerCase()
  const rank = (u) => {
    const name = (u.display_name || '').toLowerCase()
    const user = u.username.toLowerCase()
    if (user.startsWith(q) || name.startsWith(q) || name.split(/\s+/).some((w) => w.startsWith(q))) return 0
    if (user.includes(q) || name.includes(q)) return 1
    return -1
  }
  return (users || [])
    .filter((u) => u.is_active && !u.is_service)
    .map((u) => [rank(u), u])
    .filter(([r]) => r >= 0)
    .sort((a, b) => a[0] - b[0] || a[1].username.localeCompare(b[1].username))
    .slice(0, limit)
    .map(([, u]) => u)
}
