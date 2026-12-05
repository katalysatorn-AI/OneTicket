<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../../api'

const providers = ref([])
onMounted(async () => (providers.value = await api.oidcProviders()))
</script>

<template>
  <div class="row between">
    <h2>OIDC providers</h2>
    <RouterLink to="/settings/oidc/new" class="button">Add provider</RouterLink>
  </div>
  <p class="muted small">Single sign-on through an OpenID Connect provider such as PocketID, Authentik, Keycloak or Entra ID.</p>
  <div class="table-wrap">
  <table class="tickets">
    <thead><tr><th>Name</th><th>Issuer</th><th>Client ID</th><th></th></tr></thead>
    <tbody>
      <tr v-for="p in providers" :key="p.id">
        <td><RouterLink :to="`/settings/oidc/${p.id}`">{{ p.name }}</RouterLink></td>
        <td class="small">{{ p.issuer_url }}</td>
        <td class="mono small">{{ p.client_id }}</td>
        <td><span v-if="!p.enabled" class="badge closed">disabled</span></td>
      </tr>
      <tr v-if="!providers.length"><td colspan="4" class="muted">No providers yet.</td></tr>
    </tbody>
  </table>
  </div>
</template>
