<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../../api'
import { branding, HISTORY_COLOURS } from '../../branding'
import { normalizeHex } from '../../theme'
import BrandMark from '../../components/BrandMark.vue'

// The instance's title, so environments (production, non-production, ...)
// are easy to tell apart. ONETICKET_TITLE on the server overrides it.
const title = ref('')
const msg = ref('')
const error = ref('')

// History colours: edited here, previewed live, saved with "Save colours".
const colours = ref({ public: '', internal: '', change: '' })
const colourMsg = ref('')
const colourError = ref('')
function fill(b) {
  for (const c of HISTORY_COLOURS) colours.value[c.key] = b.history_colours?.[c.key] || ''
}
// What the colour picker shows when a colour is on its default.
function shown(c) {
  return normalizeHex(colours.value[c.key]) || c.fallback || getComputedStyle(document.documentElement).getPropertyValue('--accent-light').trim() || '#2f6fde'
}
async function saveColours() {
  colourMsg.value = colourError.value = ''
  try {
    const b = await api.updateHistoryColours(
      Object.fromEntries(HISTORY_COLOURS.map((c) => [c.key, colours.value[c.key].trim() || null])),
    )
    Object.assign(branding, b)
    fill(b)
    colourMsg.value = 'Colours saved.'
  } catch (e) {
    colourError.value = e.message
  }
}

onMounted(async () => {
  const b = await api.branding()
  Object.assign(branding, b)
  title.value = b.saved_title ?? ''
  fill(b)
})

// Logo: picked file previews straight away and uploads on "Upload".
const logoFile = ref(null)
const preview = ref('')
const logoMsg = ref('')
const logoError = ref('')

function pick(e) {
  logoMsg.value = logoError.value = ''
  if (preview.value) URL.revokeObjectURL(preview.value)
  logoFile.value = e.target.files[0] || null
  preview.value = logoFile.value ? URL.createObjectURL(logoFile.value) : ''
}

async function logoAction(fn, done) {
  logoMsg.value = logoError.value = ''
  try {
    Object.assign(branding, await fn())
    if (preview.value) URL.revokeObjectURL(preview.value)
    logoFile.value = null
    preview.value = ''
    logoMsg.value = done
  } catch (e) {
    logoError.value = e.message
  }
}
const upload = () => logoAction(() => api.uploadLogo(logoFile.value), 'Logo saved.')
const removeLogo = () =>
  confirm('Remove the logo and go back to the default?') && logoAction(api.deleteLogo, 'Logo removed.')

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

  <div class="card stack">
    <h3>Logo</h3>
    <p class="muted small">
      Shown before the title in the top-left. Without one, a rounded square with the first letter of this site's
      domain is shown.
    </p>
    <div class="row">
      <BrandMark :src="preview || branding.logo || ''" large />
      <span class="muted small">{{ preview ? 'Preview' : branding.logo ? 'Current logo' : 'Default' }}</span>
    </div>
    <label>Image
      <input type="file" accept="image/png,image/jpeg,image/gif,image/webp" @change="pick" />
      <span class="hint">PNG, JPEG, GIF or WebP, up to 1 MB. A square image works best.</span>
    </label>
    <div class="row">
      <button :disabled="!logoFile" @click="upload">Upload</button>
      <button v-if="branding.logo" class="link danger-text" @click="removeLogo">Remove logo</button>
      <span v-if="logoMsg" class="ok">{{ logoMsg }}</span>
      <span v-if="logoError" class="error">{{ logoError }}</span>
    </div>
  </div>

  <form class="card stack" @submit.prevent="saveColours">
    <h3>History colours</h3>
    <p class="muted small">
      The colours that tell entries apart in a ticket's History, for everyone. They are mixed with the light or dark
      background, so pick a clear, medium colour.
    </p>
    <div v-for="c in HISTORY_COLOURS" :key="c.key" class="row colour-row">
      <input type="color" :aria-label="`${c.label}: pick a colour`" :value="shown(c)" @input="colours[c.key] = $event.target.value" />
      <label class="grow">{{ c.label }}
        <input v-model="colours[c.key]" class="mono hex" placeholder="Default" maxlength="7" />
        <span class="hint">{{ c.hint }}</span>
      </label>
      <button v-if="colours[c.key]" type="button" class="link small" @click="colours[c.key] = ''">Use default</button>
    </div>
    <ul class="notes" :style="{ '--note-public': normalizeHex(colours.public) || undefined, '--note-internal': normalizeHex(colours.internal) || undefined, '--note-change': normalizeHex(colours.change) || undefined }">
      <li class="public"><div class="row small entry-head"><strong>alex</strong><span class="badge public">Public</span></div><p class="note-body">A public note.</p></li>
      <li class="change-row"><div class="row small entry-head"><strong>alex</strong></div><div class="change">Status: <del>Open</del> → <strong>In progress</strong></div></li>
      <li><div class="row small entry-head"><strong>sam</strong><span class="badge internal">Internal</span></div><p class="note-body">An internal note.</p></li>
    </ul>
    <div class="row">
      <button>Save colours</button>
      <span v-if="colourMsg" class="ok">{{ colourMsg }}</span>
      <span v-if="colourError" class="error">{{ colourError }}</span>
    </div>
  </form>
</template>
