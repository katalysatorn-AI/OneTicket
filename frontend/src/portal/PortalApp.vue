<script setup>
import { useRouter } from 'vue-router'
import BrandMark from '../components/BrandMark.vue'
import { branding, loadBranding } from '../branding'
import { portalApi } from './api'
import { me } from './session'

const router = useRouter()
loadBranding()

async function signOut() {
  await portalApi.logout().catch(() => {})
  me.user = null
  router.replace('/login')
}
</script>

<template>
  <header class="topbar">
    <RouterLink to="/" class="brand"><BrandMark />{{ branding.title }} <span class="muted portal-tag">Service portal</span></RouterLink>
    <nav v-if="me.user" class="row portal-nav">
      <RouterLink to="/">Raise a request</RouterLink>
      <RouterLink to="/tickets">My tickets</RouterLink>
      <RouterLink to="/kb">Help articles</RouterLink>
      <span class="muted small">{{ me.user.display_name || me.user.username }}</span>
      <button type="button" class="link" @click="signOut">Sign out</button>
    </nav>
  </header>
  <main class="container portal">
    <RouterView />
  </main>
</template>
