<script setup>
// A textarea for markdown with a Write / Preview toggle. Images pasted or
// dropped into it are uploaded to the ticket and inserted as ![image](url).
import { ref, computed, nextTick } from 'vue'
import { api } from '../api'
import { renderMarkdown } from '../markdown'

const props = defineProps({
  modelValue: { type: String, default: '' },
  ticketId: { type: String, required: true },
  rows: { type: Number, default: 4 },
  placeholder: { type: String, default: '' },
  required: Boolean,
})
const emit = defineEmits(['update:modelValue'])

const MAX_BYTES = 10 * 1024 * 1024
const TYPES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp']

const textarea = ref(null)
const preview = ref(false)
const uploading = ref(0)
const error = ref('')
const html = computed(() => renderMarkdown(props.modelValue))

function update(v) {
  emit('update:modelValue', v)
}

// Puts `text` at the cursor (replacing any selection) and moves the cursor
// after it.
async function insertAtCursor(text) {
  const el = textarea.value
  const v = props.modelValue
  const start = el ? el.selectionStart : v.length
  const end = el ? el.selectionEnd : v.length
  update(v.slice(0, start) + text + v.slice(end))
  await nextTick()
  if (el) {
    el.focus()
    el.selectionStart = el.selectionEnd = start + text.length
  }
}

async function upload(files) {
  error.value = ''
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
    const marker = `![Uploading ${file.name || 'image'}…]()`
    await insertAtCursor(marker)
    uploading.value++
    try {
      const { url } = await api.uploadImage(props.ticketId, file)
      update(props.modelValue.replace(marker, `![image](${url})`))
    } catch (e) {
      update(props.modelValue.replace(marker, ''))
      error.value = `Couldn't add the image: ${e.message}`
    } finally {
      uploading.value--
    }
  }
}

const imagesIn = (items) => [...(items ?? [])].filter((f) => f.type.startsWith('image/'))

function onPaste(e) {
  const files = imagesIn(e.clipboardData?.files)
  if (!files.length) return
  e.preventDefault()
  upload(files)
}

function onDrop(e) {
  const files = imagesIn(e.dataTransfer?.files)
  if (!files.length) return
  e.preventDefault()
  upload(files)
}
</script>

<template>
  <div class="md-editor">
    <div class="tabs small" role="tablist">
      <button type="button" role="tab" :aria-selected="!preview" :class="{ active: !preview }" @click="preview = false">Write</button>
      <button type="button" role="tab" :aria-selected="preview" :class="{ active: preview }" @click="preview = true">Preview</button>
    </div>
    <textarea v-show="!preview" ref="textarea" :value="modelValue" :rows="rows" :placeholder="placeholder" :required="required"
              @input="update($event.target.value)" @paste="onPaste" @drop="onDrop" @dragover.prevent />
    <div v-if="preview" class="markdown md-preview">
      <div v-if="modelValue.trim()" v-html="html" />
      <p v-else class="muted">Nothing to preview.</p>
    </div>
    <p class="hint">
      Markdown supported: **bold**, *italic*, `code`, lists, [links](https://…). Paste or drop an image to add it.
      <template v-if="uploading"> Uploading…</template>
    </p>
    <p v-if="error" class="error small">{{ error }}</p>
  </div>
</template>
