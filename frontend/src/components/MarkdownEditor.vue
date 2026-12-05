<script setup>
// A single-box markdown editor with Obsidian-style live preview (see
// editor/livePreview.js): the text is markdown, shown formatted, with the
// markup revealed only on the line being edited. Images pasted or dropped
// into it are uploaded to the ticket and inserted as ![image](url); without
// a ticket (a ticket being created) images can't be added yet. Given
// `mentionUsers`, typing @ offers those people in a dropdown (mentions.js).
import { ref, watch, onMounted, onBeforeUnmount } from 'vue'
import { EditorState } from '@codemirror/state'
import { EditorView, keymap, placeholder as placeholderExt } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands'
import { markdown, markdownLanguage, markdownKeymap } from '@codemirror/lang-markdown'
import { autocompletion } from '@codemirror/autocomplete'
import { api } from '../api'
import { livePreview } from '../editor/livePreview'
import { mentionAt, mentionMatches } from '../mentions'

const props = defineProps({
  modelValue: { type: String, default: '' },
  ticketId: { type: String, default: null },
  rows: { type: Number, default: 4 },
  placeholder: { type: String, default: '' },
  // Why images can't be added without a ticket.
  noImages: { type: String, default: 'Images can be added once the ticket is created.' },
  // People offered after @ (null: no mention dropdown).
  mentionUsers: { type: Array, default: null },
})
const emit = defineEmits(['update:modelValue'])

const MAX_BYTES = 10 * 1024 * 1024
const TYPES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp']

const host = ref(null)
const uploading = ref(0)
const error = ref('')
let view

// Wraps the selection in `marker` (or removes it if already wrapped).
function toggleWrap(marker) {
  return (v) => {
    const { from, to } = v.state.selection.main
    const n = marker.length
    const before = v.state.sliceDoc(from - n, from)
    const after = v.state.sliceDoc(to, to + n)
    if (before === marker && after === marker) {
      v.dispatch({ changes: [{ from: from - n, to: from }, { from: to, to: to + n }], selection: { anchor: from - n, head: to - n } })
    } else {
      v.dispatch({
        changes: [{ from, insert: marker }, { from: to, insert: marker }],
        selection: { anchor: from + n, head: to + n },
      })
    }
    return true
  }
}

// Inserts `text` over the selection and puts the cursor after it.
function insert(text) {
  const { from, to } = view.state.selection.main
  view.dispatch({ changes: { from, to, insert: text }, selection: { anchor: from + text.length } })
  view.focus()
}

// Replaces the first occurrence of `marker` in the document, if it's still there.
function replaceMarker(marker, text) {
  const at = view.state.doc.toString().indexOf(marker)
  if (at >= 0) view.dispatch({ changes: { from: at, to: at + marker.length, insert: text } })
}

async function upload(files) {
  error.value = ''
  if (!props.ticketId) {
    error.value = props.noImages
    return
  }
  for (const file of files) {
    if (!TYPES.includes(file.type)) {
      error.value = 'Only PNG, JPEG, GIF and WebP images can be added.'
      continue
    }
    if (file.size > MAX_BYTES) {
      error.value = `${file.name || 'The image'} is larger than 10 MB.`
      continue
    }
    // A placeholder keeps the image's place while it uploads.
    const marker = `![Uploading ${file.name || 'image'} ${Date.now()}…]()`
    insert(marker)
    uploading.value++
    try {
      const { url } = await api.uploadImage(props.ticketId, file)
      replaceMarker(marker, `![image](${url})`)
    } catch (e) {
      replaceMarker(marker, '')
      error.value = `Couldn't add the image: ${e.message}`
    } finally {
      uploading.value--
    }
  }
}

// Suggests people while an @mention is being typed; picking one inserts
// `@username `. Reads the prop on every keystroke, so users loaded after
// the editor appear too.
function mentionSource(ctx) {
  const line = ctx.state.doc.lineAt(ctx.pos)
  const at = mentionAt(line.text.slice(0, ctx.pos - line.from))
  if (!at) return null
  const options = mentionMatches(props.mentionUsers, at.query).map((u) => ({
    label: '@' + u.username,
    detail: u.display_name || '',
    apply: '@' + u.username + ' ',
    type: 'variable',
  }))
  if (!options.length) return null
  return { from: line.from + at.from, options, filter: false }
}

const imagesIn = (list) => [...(list ?? [])].filter((f) => f.type.startsWith('image/'))

onMounted(() => {
  view = new EditorView({
    parent: host.value,
    state: EditorState.create({
      doc: props.modelValue,
      extensions: [
        history(),
        markdown({ base: markdownLanguage }),
        livePreview,
        ...(props.mentionUsers ? [autocompletion({ override: [mentionSource], icons: false })] : []),
        EditorView.lineWrapping,
        placeholderExt(props.placeholder),
        keymap.of([
          { key: 'Mod-b', run: toggleWrap('**') },
          { key: 'Mod-i', run: toggleWrap('*') },
          ...markdownKeymap,
          ...historyKeymap,
          ...defaultKeymap,
          indentWithTab,
        ]),
        EditorView.contentAttributes.of({ 'aria-label': props.placeholder || 'Markdown editor', 'aria-multiline': 'true' }),
        EditorView.theme({ '.cm-content': { minHeight: `${props.rows * 1.5}em` } }),
        EditorView.domEventHandlers({
          paste(e) {
            const files = imagesIn(e.clipboardData?.files)
            if (!files.length) return false
            e.preventDefault()
            upload(files)
            return true
          },
          drop(e, v) {
            const files = imagesIn(e.dataTransfer?.files)
            if (!files.length) return false
            e.preventDefault()
            const pos = v.posAtCoords({ x: e.clientX, y: e.clientY })
            if (pos != null) v.dispatch({ selection: { anchor: pos } })
            upload(files)
            return true
          },
        }),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) emit('update:modelValue', u.state.doc.toString())
        }),
      ],
    }),
  })
})

// Changes from outside (cleared after posting, "Discard changes").
watch(
  () => props.modelValue,
  (v) => {
    if (view && v !== view.state.doc.toString()) {
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: v } })
    }
  },
)

onBeforeUnmount(() => view?.destroy())
</script>

<template>
  <div class="md-editor">
    <div ref="host" class="md-box" />
    <p class="hint">
      Markdown, formatted as you type (Ctrl+B bold, Ctrl+I italic; Ctrl+click opens a link).<template v-if="ticketId"> Paste or drop an image to add it.</template>
      <template v-if="uploading"> Uploading…</template>
    </p>
    <p v-if="error" class="error small">{{ error }}</p>
  </div>
</template>
