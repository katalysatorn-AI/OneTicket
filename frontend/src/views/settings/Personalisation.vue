<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../../api'
import { branding } from '../../branding'
import BrandMark from '../../components/BrandMark.vue'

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
</template>
