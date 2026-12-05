// Paging and sorting helpers for lists of tickets loaded one page at a time.

export const PAGE_SIZES = [25, 50, 100, 200]

// Where a page is: { from, to, page, pages } (from/to 1-based, 0 when empty).
export function pageInfo(offset, limit, total) {
  const pages = Math.max(1, Math.ceil(total / limit))
  const page = Math.min(pages, Math.floor(offset / limit) + 1)
  if (!total) return { from: 0, to: 0, page: 1, pages: 1 }
  return { from: Math.min(offset + 1, total), to: Math.min(offset + limit, total), page, pages }
}

// The offset of a page number (1-based), kept within the pages there are.
export function offsetOf(page, limit, total) {
  const pages = Math.max(1, Math.ceil(total / limit))
  return (Math.min(Math.max(1, page), pages) - 1) * limit
}

// Clicking a column: sort by it, or turn the sort round if it already is.
// New columns start descending for numbers and dates, ascending for text.
const DESC_FIRST = ['id', 'priority', 'updated']
export function toggleSort(current, key) {
  if (current === key) return `-${key}`
  if (current === `-${key}`) return key
  return DESC_FIRST.includes(key) ? `-${key}` : key
}

// '▲', '▼' or '' for a column header.
export function sortMark(current, key) {
  if (current === key) return '▲'
  if (current === `-${key}`) return '▼'
  return ''
}
