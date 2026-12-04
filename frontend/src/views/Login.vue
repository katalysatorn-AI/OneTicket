<script setup>
import { ref, onMounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api } from '../api'
import { session, setUser } from '../session'

const route = useRoute()
const router = useRouter()
const providers = ref([])
const username = ref('')
const password = ref('')
const error = ref(route.query.error || '')
const busy = ref(false)

onMounted(async () => {
  if (session.user) return router.replace('/tickets')
  providers.value = await api.providers().catch(() => [])
})

async function submit() {
  error.value = ''
  busy.value = true
  try {
    await setUser(await api.login(username.value, password.value))
    router.replace(route.query.next || '/tickets')
  } catch (e) {
    error.value = e.message
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="card narrow">
    <h1>Sign in</h1>
    <!-- Password providers render a form; redirect providers (OIDC, later) render a button. -->
    <template v-for="p in providers" :key="p.id">
      <form v-if="p.kind === 'password'" @submit.prevent="submit" class="stack">
        <label>Username <input v-model="username" autocomplete="username" required /></label>
        <label>Password <input v-model="password" type="password" autocomplete="current-password" required /></label>
        <button :disabled="busy">Sign in</button>
      </form>
      <a v-else-if="p.kind === 'redirect'" class="button sso" :href="`${p.login_url}?next=${encodeURIComponent(route.query.next || '/tickets')}`">Sign in with {{ p.name }}</a>
    </template>
    <p v-if="error" class="error">{{ error }}</p>
  </div>
</template>
