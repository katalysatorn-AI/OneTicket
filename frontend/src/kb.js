// Knowledge base links (backend kb.rs). An article inserted into a note is a
// markdown link. A published, public article links to the service portal
// when its address is known, so the link also works in emails and on the
// portal; anything else links to the article in OneTicket (staff only).

export function kbUrl(article, portalUrl, origin) {
  const portal = article.status === 'published' && article.audience === 'public' && portalUrl
  const base = portal ? portalUrl.replace(/\/+$/, '') : origin
  return `${base}/kb/${article.id}`
}

// "[KB00003: Reset your VPN](url)"; ] and \ in the title are escaped.
export function kbMarkdown(article, portalUrl, origin) {
  const title = article.title.replace(/[\\[\]]/g, (c) => `\\${c}`)
  return `[${article.id}: ${title}](${kbUrl(article, portalUrl, origin)})`
}

// The sidebar tree: folders nested under their parents, each with its
// articles, in the order the server sent them. Returns the top level:
// { folders: [{ id, name, folders, articles }], articles }.
export function buildTree(folders, articles) {
  const nodes = new Map(folders.map((f) => [f.id, { id: f.id, name: f.name, folders: [], articles: [] }]))
  const top = { folders: [], articles: [] }
  for (const f of folders) {
    const parent = f.parent_id != null && nodes.get(f.parent_id)
    ;(parent || top).folders.push(nodes.get(f.id))
  }
  for (const a of articles) {
    ;((a.folder_id != null && nodes.get(a.folder_id)) || top).articles.push(a)
  }
  return top
}

// Folders for a <select>, depth-first, with their depth for indenting:
// [{ id, name, depth }]. Leaves out `skip` and everything inside it (a
// folder can't move into itself).
export function folderOptions(folders, skip = null) {
  const tree = buildTree(folders, [])
  const out = []
  const walk = (list, depth) => {
    for (const f of list) {
      if (f.id === skip) continue
      out.push({ id: f.id, name: f.name, depth })
      walk(f.folders, depth + 1)
    }
  }
  walk(tree.folders, 0)
  return out
}

// The ids of a folder and the folders above it, to open the tree down to it.
export function folderTrail(folders, id) {
  const parent = new Map(folders.map((f) => [f.id, f.parent_id]))
  const out = []
  for (let at = id; at != null && !out.includes(at); at = parent.get(at)) out.push(at)
  return out
}
