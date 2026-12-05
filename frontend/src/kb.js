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
