<script setup>
import { ref, onMounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { portalApi } from './api'
import { me, loadMe } from './session'

const route = useRoute()
const router = useRouter()
const providers = ref([])
const username = ref('')
const password = ref('')
const error = ref(route.query.error || '')
const busy = ref(false)
const next = () => route.query.next || '/'

onMounted(async () => {
  if (me.user) return router.replace(next())
  providers.value = await portalApi.providers().catch(() => [])
})

async function submit() {
  error.value = ''
  busy.value = true
  try {
    await portalApi.login(username.value, password.value)
    await loadMe(true)
    router.replace(next())
  } catch (e) {
    error.value = e.message
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="card narrow stack">
    <h1>Service portal</h1>
    <p class="muted small">Sign in to raise a request and follow your tickets.</p>
    <template v-for="p in providers" :key="p.id">
      <form v-if="p.kind === 'password'" class="stack" @submit.prevent="submit">
        <label>Username <input v-model="username" autocomplete="username" required /></label>
        <label>Password <input v-model="password" type="password" autocomplete="current-password" required /></label>
        <button :disabled="busy">Sign in</button>
      </form>
      <a v-else-if="p.kind === 'redirect'" class="button sso" :href="`${p.login_url}?next=${encodeURIComponent(next())}`">Sign in with {{ p.name }}</a>
    </template>
    <p v-if="error" class="error">{{ error }}</p>
  </div>
</template>
