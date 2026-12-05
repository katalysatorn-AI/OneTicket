<script setup>
import { useRouter } from 'vue-router'
import { api } from './api'
import { session, setUser } from './session'
import GlobalSearch from './components/GlobalSearch.vue'
import { branding } from './branding'
import BrandMark from './components/BrandMark.vue'
import NotificationBell from './components/NotificationBell.vue'

const router = useRouter()
async function logout() {
  await api.logout().catch(() => {})
  await setUser(null)
  router.push('/login')
}
</script>

<template>
  <header class="topbar">
    <RouterLink to="/tickets" class="brand"><BrandMark />{{ branding.title }}</RouterLink>
    <GlobalSearch v-if="session.user" />
    <div v-if="session.user" class="who">
      <RouterLink to="/tickets">Tickets</RouterLink>
      <RouterLink to="/contacts">Contacts</RouterLink>
      <RouterLink to="/cis">Configuration Items</RouterLink>
      <RouterLink to="/settings">Settings</RouterLink>
      <NotificationBell />
      <span class="muted">{{ session.user.display_name || session.user.username }}</span>
      <button class="link" @click="logout">Log out</button>
    </div>
  </header>
  <main class="container">
    <RouterView />
  </main>
</template>
