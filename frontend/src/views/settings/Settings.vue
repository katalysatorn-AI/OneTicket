<script setup>
import { session } from '../../session'
</script>

<template>
  <h1>Settings</h1>
  <div class="settings">
    <nav class="side">
      <RouterLink to="/settings/profile">My profile</RouterLink>
      <RouterLink to="/settings/preferences">Preferences</RouterLink>
      <RouterLink to="/settings/tokens">API tokens</RouterLink>
      <RouterLink to="/settings/canned-responses">Canned responses</RouterLink>
      <template v-if="session.user?.is_admin">
        <!-- Admin-only pages, set apart from your own settings. -->
        <div class="side-section" role="separator">Administration</div>
        <RouterLink to="/settings/personalisation">Personalisation</RouterLink>
        <RouterLink to="/settings/tickets">Tickets</RouterLink>
        <RouterLink to="/settings/recurring-tickets">Recurring tickets</RouterLink>
        <RouterLink to="/settings/portal">Service portal</RouterLink>
        <RouterLink to="/settings/ci-kinds">Configuration Items</RouterLink>
        <RouterLink to="/settings/users">Users</RouterLink>
        <RouterLink to="/settings/groups">Groups</RouterLink>
        <RouterLink to="/settings/oidc">OIDC providers</RouterLink>
        <RouterLink to="/settings/email">Email (SMTP)</RouterLink>
        <RouterLink to="/settings/email-in">Email in</RouterLink>
        <RouterLink to="/settings/note-email">Public note email</RouterLink>
        <RouterLink to="/settings/health-checks">Health checks</RouterLink>
        <RouterLink to="/settings/outgoing-webhooks">Outgoing webhooks</RouterLink>
      </template>
    </nav>
    <section class="pane"><RouterView /></section>
  </div>
</template>
