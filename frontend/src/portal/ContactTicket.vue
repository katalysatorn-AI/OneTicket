<script setup>
import { ref, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { portalApi } from './api'
import { STATUS_LABELS } from './forms'
import { renderMarkdown } from '../markdown'
import { fileSize } from '../attachments'

// A contact's view of their ticket, through a single-use emailed link
// (backend contact_access.rs). No sign-in: the link is swapped for a short
// session on first use, and the token is taken out of the address.
const props = defineProps({ token: { type: String, default: '' } })
const router = useRouter()
const ticket = ref(null)
const error = ref('')
const reply = ref('')
const sending = ref(false)
const replyError = ref('')

onMounted(async () => {
  try {
    if (props.token) {
      await portalApi.redeemContactLink(props.token)
      router.replace('/c')
    }
    ticket.value = await portalApi.contactTicket()
  } catch (e) {
    error.value = e.status === 401 ? 'This page has expired. Ask for a new link to see your ticket.' : e.message
  }
})

async function send() {
  replyError.value = ''
  sending.value = true
  try {
    ticket.value = await portalApi.contactReply(reply.value)
    reply.value = ''
  } catch (e) {
    replyError.value = e.status === 401 ? 'This page has expired. Ask for a new link to reply.' : e.message
  } finally {
    sending.value = false
  }
}
async function leave() {
  await portalApi.contactLogout().catch(() => {})
  ticket.value = null
  error.value = 'You have left the page. Ask for a new link to come back.'
}
</script>

<template>
  <main class="portal-main stack">
    <p v-if="error" class="card">{{ error }}</p>
    <template v-else-if="ticket">
      <div class="card stack">
        <div class="row between">
          <h1>{{ ticket.title }}</h1>
          <span :class="['badge', ticket.status]">{{ STATUS_LABELS[ticket.status] ?? ticket.status }}</span>
        </div>
        <p class="muted small">{{ ticket.id }} · opened {{ new Date(ticket.created_at).toLocaleString() }} · for {{ ticket.contact }}</p>
      </div>
      <form v-if="ticket.status !== 'closed'" class="card stack" @submit.prevent="send">
        <label>Reply
          <textarea v-model="reply" rows="4" maxlength="20000" placeholder="Add information or answer a question…" />
        </label>
        <div class="row between">
          <button :disabled="sending || !reply.trim()">{{ sending ? 'Sending…' : 'Send reply' }}</button>
          <button type="button" class="link small" @click="leave">Leave this page</button>
        </div>
        <p v-if="replyError" class="error small">{{ replyError }}</p>
      </form>
      <p v-else class="muted">This ticket is closed. Ask for a new ticket if the problem comes back.</p>
      <ul class="notes">
        <li v-for="(n, i) in [...ticket.notes].reverse()" :key="i" :class="{ public: !n.from_contact }">
          <div class="row small entry-head">
            <strong>{{ n.from_contact ? 'You' : n.author || 'Support' }}</strong>
            <span class="muted">{{ new Date(n.created_at).toLocaleString() }}</span>
          </div>
          <div class="markdown note-body" v-html="renderMarkdown(n.body)" />
          <ul v-if="n.files?.length" class="attachments">
            <li v-for="f in n.files" :key="f.id">
              <a :href="portalApi.contactFileUrl(f.id)" download>📎 {{ f.filename }}</a>
              <span class="muted small">{{ fileSize(f.size) }}</span>
            </li>
          </ul>
        </li>
        <li v-if="!ticket.notes.length" class="muted">No updates yet.</li>
      </ul>
    </template>
    <p v-else class="muted">Opening your ticket…</p>
  </main>
</template>
