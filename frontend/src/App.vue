<script setup>
import { useRouter } from 'vue-router'
import { api } from './api'
import { session, setUser } from './session'
import GlobalSearch from './components/GlobalSearch.vue'
import { branding } from './branding'
import BrandMark from './components/BrandMark.vue'
import NotificationBell from './components/NotificationBell.vue'
import Modal from './components/Modal.vue'
import { ref, watch } from 'vue'

const router = useRouter()

// Encryption at rest: an admin on an unencrypted install is asked, once per
// sign-in, whether to encrypt it. "Not now" asks again next time; "Don't ask
// again" stops it.
const LATER = 'oneticket.encryptionLater'
const enc = ref(null)
const askEncrypt = ref(false)
const encrypting = ref(false)
const encError = ref('')
watch(
  () => session.user?.id,
  async (id) => {
    askEncrypt.value = false
    if (!id || !session.user.is_admin || sessionStorage.getItem(LATER) === String(id)) return
    enc.value = await api.encryption().catch(() => null)
    askEncrypt.value = !!enc.value?.prompt
  },
  { immediate: true },
)
function notNow() {
  sessionStorage.setItem(LATER, String(session.user.id))
  askEncrypt.value = false
}
async function neverAsk() {
  await api.setEncryptionPrompt('never').catch(() => {})
  askEncrypt.value = false
}
async function encryptNow() {
  encError.value = ''
  encrypting.value = true
  try {
    await api.encryptNow()
  } catch (e) {
    encError.value = e.message
    encrypting.value = false
    return
  }
  // OneTicket restarts; wait until it is down and back, then reload.
  let wentDown = false
  for (let i = 0; i < 90; i++) {
    await new Promise((r) => setTimeout(r, 2000))
    const up = await fetch('/api/health').then((r) => r.ok).catch(() => false)
    if (!up) wentDown = true
    else if (wentDown || i > 5) return location.reload()
  }
  encError.value = 'OneTicket hasn\'t come back yet. Check its logs, then reload this page.'
}
async function logout() {
  await api.logout().catch(() => {})
  await setUser(null)
  router.push('/login')
}
</script>

<template>
  <header class="topbar">
    <RouterLink to="/" class="brand"><BrandMark />{{ branding.title }}</RouterLink>
    <GlobalSearch v-if="session.user" />
    <div v-if="session.user" class="who">
      <RouterLink to="/tickets">Tickets</RouterLink>
      <RouterLink to="/contacts">Contacts</RouterLink>
      <RouterLink to="/cis">Configuration Items</RouterLink>
      <RouterLink to="/kb">Knowledge base</RouterLink>
      <RouterLink to="/reports">Reports</RouterLink>
      <RouterLink to="/settings">Settings</RouterLink>
      <NotificationBell />
      <span class="muted">{{ session.user.display_name || session.user.username }}</span>
      <button class="link" @click="logout">Log out</button>
    </div>
  </header>
  <main class="container">
    <RouterView />
  </main>
  <Modal v-model:open="askEncrypt" title="Encrypt this OneTicket?">
    <p>
      Its database isn't encrypted yet. Encrypting it protects everything in it (tickets, notes, images and settings),
      and the backups made from it, if the files are copied or stolen.
    </p>
    <p>
      The key is {{ enc?.key_source === 'DATA_KEY' ? 'the DATA_KEY setting' : 'the file data.key in the data directory' }}.
      <strong>Without that key the data can't be recovered</strong>: back it up somewhere other than the data directory
      (for example in <code>DATA_KEY</code>). It can't be turned off again from the app.
    </p>
    <p class="muted small">OneTicket restarts to do it, and is unavailable for a few seconds.</p>
    <p v-if="encrypting" class="notice">Encrypting and restarting… this page reloads by itself.</p>
    <p v-if="encError" class="error small">{{ encError }}</p>
    <div class="row">
      <button :disabled="encrypting" @click="encryptNow">Encrypt now</button>
      <button type="button" class="link" :disabled="encrypting" @click="notNow">Not now</button>
      <button type="button" class="link" :disabled="encrypting" @click="neverAsk">Don't ask again</button>
    </div>
  </Modal>
</template>
