<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../../api'
import { branding } from '../../branding'

// The instance's title, so environments (production, non-production, ...)
// are easy to tell apart. ONETICKET_TITLE on the server overrides it.
const title = ref('')
const msg = ref('')
const error = ref('')

onMounted(async () => {
  const b = await api.branding()
  Object.assign(branding, b)
  title.value = b.saved_title ?? ''
})

async function save() {
  msg.value = error.value = ''
  try {
    const b = await api.updateBranding({ title: title.value })
    Object.assign(branding, b)
    title.value = b.saved_title ?? ''
    msg.value = 'Saved.'
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <h2>Personalisation</h2>
  <p class="muted small">
    Give this instance its own title, shown in the browser tab and the top-left of every page, so that environments
    such as production and non-production are easy to tell apart.
  </p>
  <form class="card stack" @submit.prevent="save">
    <label>Title
      <input v-model="title" :placeholder="branding.default_title || 'OneTicket'" maxlength="60" :disabled="branding.locked" />
      <span class="hint">Up to 60 characters, e.g. “OneTicket (non-prod)”. Leave empty for the default.</span>
    </label>
    <p v-if="branding.locked" class="notice small">
      This instance's title is set to <strong>{{ branding.title }}</strong> by <span class="mono">ONETICKET_TITLE</span>
      on the server, so it can't be changed here.
    </p>
    <div class="row">
      <button :disabled="branding.locked">Save</button>
      <span v-if="msg" class="ok">{{ msg }}</span>
      <span v-if="error" class="error">{{ error }}</span>
    </div>
  </form>
</template>
