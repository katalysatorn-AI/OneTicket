<script setup>
import { ref } from 'vue'
import { statusLabel } from '../api'
import { FIELD_LABELS, who } from '../history'

// One change in a ticket's History (anything but a note): who made it, how,
// and the old and new value.
defineProps({ e: { type: Object, required: true } })

const showText = ref(false) // a description change, shown in full
const show = (field, v) => (v == null || v === '' ? '—' : field === 'status' ? statusLabel(v) : v)
</script>

<template>
  <div class="row small">
    <strong>{{ who(e) }}</strong>
    <span class="muted">{{ e.created_at }}</span>
  </div>
  <div class="change">
    <span v-if="e.field === 'created'">Opened the ticket: <strong>{{ e.new_value }}</strong></span>
    <span v-else-if="e.field === 'child'">
      {{ e.new_value ? 'Added child ticket' : 'Removed child ticket' }}
      <RouterLink :to="`/tickets/${(e.new_value || e.old_value).split(' ')[0]}`"><strong>{{ e.new_value || e.old_value }}</strong></RouterLink>
    </span>
    <span v-else-if="e.field === 'contact_moved' || e.field === 'ci_moved'">
      Moved {{ e.field === 'ci_moved' ? 'CI' : 'contact' }} <strong>{{ e.old_value }}</strong> to place {{ e.new_value }}
    </span>
    <span v-else-if="e.field === 'email_sent'">Emailed the public note to {{ e.new_value || '—' }}</span>
    <span v-else-if="e.field === 'email_failed'" class="error">Couldn't email the public note: {{ e.new_value || '—' }}</span>
    <span v-else-if="e.field === 'contact' || e.field === 'ci'">
      {{ e.new_value ? 'Added' : 'Removed' }} {{ e.field === 'ci' ? 'CI' : 'contact' }}
      <strong>{{ e.new_value || e.old_value }}</strong>
    </span>
    <template v-else-if="e.field === 'description'">
      <span>Changed the description <button type="button" class="link small" @click="showText = !showText">{{ showText ? 'Hide' : 'Show' }} change</button></span>
      <template v-if="showText">
        <span class="muted small">Before</span><pre class="text">{{ e.old_value || '—' }}</pre>
        <span class="muted small">After</span><pre class="text">{{ e.new_value || '—' }}</pre>
      </template>
    </template>
    <span v-else>
      {{ FIELD_LABELS[e.field] || e.field }}: <del>{{ show(e.field, e.old_value) }}</del> → <strong>{{ show(e.field, e.new_value) }}</strong>
    </span>
  </div>
</template>
