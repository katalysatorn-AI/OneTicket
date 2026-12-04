// Renders note markdown to safe HTML. Raw HTML in the markdown is shown as
// text (the same as in public note emails), single line breaks are kept, and
// the output goes through DOMPurify before it reaches v-html.
import { Marked } from 'marked'
import DOMPurify from 'dompurify'

const escape = (s) => s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c])

const marked = new Marked({
  gfm: true,
  breaks: true,
  renderer: {
    html: ({ text }) => escape(text),
  },
})

// Links open in a new tab, without giving the page a handle on ours.
DOMPurify.addHook('afterSanitizeAttributes', (node) => {
  if (node.tagName === 'A' && node.getAttribute('href')) {
    node.setAttribute('target', '_blank')
    node.setAttribute('rel', 'noopener noreferrer')
  }
})

export function renderMarkdown(text) {
  return DOMPurify.sanitize(marked.parse(text ?? ''))
}
