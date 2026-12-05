<script setup>
import { ref } from 'vue'
import { statusLabel } from '../api'
import { FIELD_LABELS, who } from '../history'
import { impactLabel, degradationLabel } from '../priority'

// One change in a ticket's or CI's History (anything but a note): who made
// it, how, and the old and new value.
defineProps({
  e: { type: Object, required: true },
  // Whose history: 'ticket' or 'ci' (fields with the same name differ).
  of: { type: String, default: 'ticket' },
})
// A link to a ticket or CI named by a value like "TICK00012 Printer".
const link = (v) => (v.startsWith('TICK') ? `/tickets/${v.split(' ')[0]}` : `/cis/${v.split(' ')[0]}`)

const showText = ref(false) // a description change, shown in full
const show = (field, v) =>
  v == null || v === ''
    ? '—'
    : field === 'status'
      ? statusLabel(v)
      : field === 'impact'
        ? impactLabel(v)
        : field === 'degradation'
          ? degradationLabel(v)
          : v
</script>

<template>
  <div class="row small entry-head">
    <strong>{{ who(e) }}</strong>
    <span class="muted">{{ e.created_at }}</span>
  </div>
  <div class="change">
    <span v-if="e.field === 'created'">{{ of === 'ci' ? 'Created the Configuration Item' : 'Opened the ticket' }}: <strong>{{ e.new_value }}</strong></span>
    <span v-else-if="e.field === 'child' || e.field === 'ticket'">
      {{ e.new_value ? 'Added' : 'Removed' }} {{ e.field === 'ticket' ? 'ticket' : of === 'ci' ? 'child Configuration Item' : 'child ticket' }}
      <RouterLink :to="link(e.new_value || e.old_value)"><strong>{{ e.new_value || e.old_value }}</strong></RouterLink>
    </span>
    <span v-else-if="e.field === 'parent' && of === 'ci'">
      Parent Configuration Item: <del>{{ e.old_value || '—' }}</del> → <strong>{{ e.new_value || '—' }}</strong>
    </span>
    <span v-else-if="e.field === 'attribute'">
      <template v-if="e.old_value && e.new_value">Attribute <del>{{ e.old_value }}</del> → <strong>{{ e.new_value }}</strong></template>
      <template v-else>{{ e.new_value ? 'Added' : 'Removed' }} attribute <strong>{{ e.new_value || e.old_value }}</strong></template>
    </span>
    <span v-else-if="e.field === 'attribute_moved'">Moved attribute <strong>{{ e.old_value }}</strong> to place {{ e.new_value }}</span>
    <span v-else-if="e.field === 'monitor' || e.field === 'service'">
      {{ e.new_value ? 'Linked' : 'Unlinked' }} {{ e.field === 'monitor' ? 'URL check' : 'webhook service' }} <strong>{{ e.new_value || e.old_value }}</strong>
    </span>
    <span v-else-if="e.field === 'contact_moved' || e.field === 'ci_moved'">
      Moved {{ e.field === 'ci_moved' ? 'Configuration Item' : 'contact' }} <strong>{{ e.old_value }}</strong> to place {{ e.new_value }}
    </span>
    <span v-else-if="e.field === 'email_sent'">Emailed the public note to {{ e.new_value || '—' }}</span>
    <span v-else-if="e.field === 'email_failed'" class="error">Couldn't email the public note: {{ e.new_value || '—' }}</span>
    <span v-else-if="of === 'ticket' && (e.field === 'contact' || e.field === 'ci')">
      {{ e.new_value ? 'Added' : 'Removed' }} {{ e.field === 'ci' ? 'Configuration Item' : 'contact' }}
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
