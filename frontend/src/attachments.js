// File attachments (backend attachments.rs).

// 1536 -> "1.5 KB"
export function fileSize(bytes) {
  if (bytes < 1024) return `${bytes} B`
  const units = ['KB', 'MB', 'GB']
  let n = bytes / 1024
  let i = 0
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024
    i++
  }
  return `${n < 10 ? n.toFixed(1).replace(/\.0$/, '') : Math.round(n)} ${units[i]}`
}

// Files over the limit (in MB), by name.
export function tooBig(files, maxMb) {
  return [...files].filter((f) => f.size > maxMb * 1024 * 1024).map((f) => f.name)
}
