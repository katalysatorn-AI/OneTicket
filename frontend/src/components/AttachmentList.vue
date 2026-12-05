<script setup>
import { api } from '../api'
import { fileSize } from '../attachments'
import { session } from '../session'

// A list of attached files with download and remove links.
const props = defineProps({
  files: { type: Array, required: true },
  closed: { type: Boolean, default: false },
})
const emit = defineEmits(['removed'])

async function remove(f) {
  if (!confirm(`Remove ${f.filename}?`)) return
  await api.deleteAttachment(f.id)
  emit('removed', f)
}
const canRemove = (f) => !props.closed && (session.user?.is_admin || f.uploaded_by_id === session.user?.id)
</script>

<template>
  <ul v-if="files.length" class="attachments">
    <li v-for="f in files" :key="f.id">
      <a :href="`/api/attachments/${f.id}`" download>📎 {{ f.filename }}</a>
      <span class="muted small">{{ fileSize(f.size) }} · {{ f.uploaded_by || 'deleted user' }}</span>
      <button v-if="canRemove(f)" type="button" class="link small" @click="remove(f)">Remove</button>
    </li>
  </ul>
</template>
