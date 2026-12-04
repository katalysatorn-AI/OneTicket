// Obsidian-style live preview for CodeMirror 6. The document stays plain
// markdown; this only decorates it. Formatting is always styled (bold looks
// bold, headings look like headings), and the markup characters (**, #, the
// (url) of a link, ...) are hidden on every line except the ones the cursor
// or selection is on, so you see the source only where you're editing.
// Images are shown below their markdown; task list boxes can be clicked.
import { RangeSetBuilder } from '@codemirror/state'
import { Decoration, EditorView, ViewPlugin, WidgetType } from '@codemirror/view'
import { syntaxTree } from '@codemirror/language'

const hide = Decoration.replace({})
const mark = (cls) => Decoration.mark({ class: cls })
const line = (cls) => Decoration.line({ class: cls })

const INLINE_STYLES = {
  Emphasis: mark('cm-md-em'),
  StrongEmphasis: mark('cm-md-strong'),
  Strikethrough: mark('cm-md-strike'),
  InlineCode: mark('cm-md-code'),
}
// Markup hidden away from the cursor.
const HIDDEN_MARKS = new Set(['EmphasisMark', 'StrikethroughMark', 'HeaderMark', 'QuoteMark'])

// Only our own uploads and http(s) images are loaded in the editor.
const safeImageUrl = (url) => /^(\/api\/images\/[0-9a-f]{32}|https?:\/\/\S+)$/i.test(url)
const safeLinkUrl = (url) => /^(https?:|mailto:|\/)/i.test(url)

class ImageWidget extends WidgetType {
  constructor(url, alt) {
    super()
    this.url = url
    this.alt = alt
  }
  eq(other) {
    return other.url === this.url && other.alt === this.alt
  }
  toDOM(view) {
    const wrap = document.createElement('span')
    wrap.className = 'cm-md-image'
    const img = document.createElement('img')
    img.src = this.url
    img.alt = this.alt
    // The editor measures line heights; remeasure once the image has a size.
    img.onload = () => view.requestMeasure()
    wrap.appendChild(img)
    return wrap
  }
  ignoreEvent() {
    return false
  }
}

class BulletWidget extends WidgetType {
  eq() {
    return true
  }
  toDOM() {
    const s = document.createElement('span')
    s.className = 'cm-md-bullet'
    s.textContent = '•'
    return s
  }
}

class TaskWidget extends WidgetType {
  constructor(checked, pos) {
    super()
    this.checked = checked
    this.pos = pos
  }
  eq(other) {
    return other.checked === this.checked && other.pos === this.pos
  }
  toDOM(view) {
    const box = document.createElement('input')
    box.type = 'checkbox'
    box.className = 'cm-md-task'
    box.checked = this.checked
    box.addEventListener('mousedown', (e) => e.preventDefault())
    box.addEventListener('click', (e) => {
      e.preventDefault()
      view.dispatch({ changes: { from: this.pos + 1, to: this.pos + 2, insert: this.checked ? ' ' : 'x' } })
    })
    return box
  }
  ignoreEvent() {
    return true
  }
}

class RuleWidget extends WidgetType {
  eq() {
    return true
  }
  toDOM() {
    const hr = document.createElement('span')
    hr.className = 'cm-md-hr'
    return hr
  }
}

// Line numbers (1-based) the selection touches; markup stays visible there.
// None while the editor isn't focused, so it then reads fully formatted.
function activeLines(view) {
  const { state } = view
  const lines = new Set()
  if (!view.hasFocus) return lines
  for (const r of state.selection.ranges) {
    const first = state.doc.lineAt(r.from).number
    const last = state.doc.lineAt(r.to).number
    for (let n = first; n <= last; n++) lines.add(n)
  }
  return lines
}

function build(view) {
  const { state } = view
  const active = activeLines(view)
  const isActive = (from, to) => {
    const a = state.doc.lineAt(from).number
    const b = state.doc.lineAt(to).number
    for (let n = a; n <= b; n++) if (active.has(n)) return true
    return false
  }
  // Decorations must be added in order, so collect then sort.
  const decos = []
  // Replacements hide a range (possibly showing a widget instead); line
  // decorations are zero-length with a class; everything else is a mark or
  // an inserted widget.
  const kindOf = (from, to, deco) => {
    if (from < to && (deco === hide || deco.spec.widget)) return 'replace'
    if (from === to && !deco.spec.widget) return 'line'
    return 'other'
  }
  const add = (from, to, deco) => decos.push({ from, to, deco, kind: kindOf(from, to, deco) })

  for (const { from, to } of view.visibleRanges) {
    syntaxTree(state).iterate({
      from,
      to,
      enter(node) {
        const name = node.name
        const text = () => state.sliceDoc(node.from, node.to)
        const on = isActive(node.from, node.to)

        const heading = /^(ATX|Setext)Heading(\d)$/.exec(name)
        if (heading) {
          add(node.from, node.from, line(`cm-md-h cm-md-h${heading[2]}`))
          return
        }
        if (INLINE_STYLES[name]) {
          add(node.from, node.to, INLINE_STYLES[name])
          return
        }
        if (HIDDEN_MARKS.has(name)) {
          if (on) return
          let end = node.to
          // Also hide the space after "#" and ">".
          if ((name === 'HeaderMark' || name === 'QuoteMark') && state.sliceDoc(end, end + 1) === ' ') end++
          // A setext underline (=== / ---) is a HeaderMark on its own line.
          if (end > node.from) add(node.from, end, hide)
          return
        }
        if (name === 'CodeMark') {
          // Backticks of inline code; fences of code blocks are left visible.
          if (!on && node.node.parent?.name === 'InlineCode') add(node.from, node.to, hide)
          return
        }
        if (name === 'Blockquote') {
          for (let pos = node.from; pos <= node.to; ) {
            const l = state.doc.lineAt(pos)
            add(l.from, l.from, line('cm-md-quote'))
            pos = l.to + 1
          }
          return
        }
        if (name === 'FencedCode' || name === 'CodeBlock') {
          for (let pos = node.from; pos <= node.to; ) {
            const l = state.doc.lineAt(pos)
            add(l.from, l.from, line('cm-md-codeblock'))
            pos = l.to + 1
          }
          return false
        }
        if (name === 'ListMark') {
          const isBullet = /^[-*+]$/.test(text())
          const isTask = node.node.parent?.getChild('Task')
          if (!on && isBullet && !isTask) add(node.from, node.to, Decoration.replace({ widget: new BulletWidget() }))
          else if (!on && isBullet && isTask) {
            let end = node.to
            if (state.sliceDoc(end, end + 1) === ' ') end++
            add(node.from, end, hide)
          }
          return
        }
        if (name === 'TaskMarker') {
          if (!on) {
            const checked = /x/i.test(text())
            add(node.from, node.to, Decoration.replace({ widget: new TaskWidget(checked, node.from) }))
          }
          return
        }
        if (name === 'HorizontalRule') {
          if (!on) add(node.from, node.to, Decoration.replace({ widget: new RuleWidget() }))
          return
        }
        if (name === 'Link') {
          const url = node.node.getChild('URL')
          const marks = node.node.getChildren('LinkMark')
          const href = url ? state.sliceDoc(url.from, url.to) : ''
          if (marks.length >= 2) {
            const textFrom = marks[0].to
            const textTo = marks[1].from
            if (textTo > textFrom) {
              const attrs = safeLinkUrl(href) ? { 'data-href': href, title: `${href} (Ctrl/Cmd+click to open)` } : {}
              add(textFrom, textTo, Decoration.mark({ class: 'cm-md-link', attributes: attrs }))
            }
            if (!on) {
              add(marks[0].from, marks[0].to, hide)
              add(marks[1].from, node.to, hide)
            }
          }
          return false
        }
        if (name === 'Image') {
          const url = node.node.getChild('URL')
          const href = url ? state.sliceDoc(url.from, url.to) : ''
          const marks = node.node.getChildren('LinkMark')
          const alt = marks.length >= 2 ? state.sliceDoc(marks[0].to, marks[1].from) : ''
          if (safeImageUrl(href)) {
            const widget = new ImageWidget(href, alt)
            if (on) add(node.to, node.to, Decoration.widget({ widget, side: 1 }))
            else add(node.from, node.to, Decoration.replace({ widget }))
          }
          return false
        }
      },
    })
  }

  decos.sort((a, b) => a.from - b.from || a.deco.startSide - b.deco.startSide || a.to - b.to)
  const builder = new RangeSetBuilder()
  const seenLines = new Set()
  let replacedTo = -1
  for (const { from, to, deco, kind } of decos) {
    if (kind === 'line') {
      // Nested blocks (a quote in a quote) would add the same class twice.
      const key = `${from}:${deco.spec.class}`
      if (seenLines.has(key)) continue
      seenLines.add(key)
    } else if (kind === 'replace') {
      // Skip a replacement inside one already made.
      if (from < replacedTo) continue
      replacedTo = to
    }
    builder.add(from, to, deco)
  }
  return builder.finish()
}

export const livePreview = [
  ViewPlugin.fromClass(
    class {
      constructor(view) {
        this.decorations = build(view)
      }
      update(u) {
        if (u.docChanged || u.selectionSet || u.focusChanged || u.viewportChanged || syntaxTree(u.startState) !== syntaxTree(u.state)) {
          this.decorations = build(u.view)
        }
      }
    },
    { decorations: (v) => v.decorations },
  ),
  // Ctrl/Cmd+click a link to open it.
  EditorView.domEventHandlers({
    mousedown(e) {
      if (!(e.ctrlKey || e.metaKey)) return false
      const a = e.target.closest?.('[data-href]')
      if (!a) return false
      e.preventDefault()
      window.open(a.dataset.href, '_blank', 'noopener,noreferrer')
      return true
    },
  }),
]
