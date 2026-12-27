<script setup>
import { ref, onMounted, defineAsyncComponent } from 'vue'
import { api } from '../../api'
import ContactsPicker from '../../components/ContactsPicker.vue'
import CisPicker from '../../components/CisPicker.vue'
import { IMPACTS, DEGRADATIONS } from '../../priority'
import { WEEKDAYS, PLACEHOLDERS, describe, blank, toForm, toBody } from '../../recurring'
const MarkdownEditor = defineAsyncComponent(() => import('../../components/MarkdownEditor.vue'))

// Templates that open a ticket on a schedule.
const items = ref([])
const groups = ref([])
const editing = ref(null) // the form (recurring.js)
const error = ref('')
const opened = ref(null) // { id } of the ticket just opened by hand
const busy = ref(false)
const zones = Intl.supportedValuesOf?.('timeZone') ?? []

async function load() {
  items.value = await api.recurringTickets()
}
onMounted(async () => {
  groups.value = (await api.groups().catch(() => [])).filter((g) => g.is_assignment)
  await load().catch((e) => (error.value = e.message))
})

const when = (iso) => new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })

function edit(form) {
  error.value = ''
  opened.value = null
  editing.value = form
}
async function attempt(action) {
  error.value = ''
  busy.value = true
  try {
    await action()
    await load()
  } catch (e) {
    error.value = e.message
  } finally {
    busy.value = false
  }
}
const save = () =>
  attempt(async () => {
    const body = toBody(editing.value)
    if (editing.value.id) await api.updateRecurringTicket(editing.value.id, body)
    else await api.createRecurringTicket(body)
    editing.value = null
  })
const run = (r) => attempt(async () => (opened.value = await api.runRecurringTicket(r.id)))
const remove = (r) => {
  if (confirm(`Delete "${r.title}"? The tickets it opened stay.`)) attempt(() => api.deleteRecurringTicket(r.id))
}
</script>

<template>
  <h2>Recurring tickets</h2>
  <p class="muted small">Open a ticket on a schedule, for example for monthly patching.</p>
  <button v-if="!editing" @click="edit(blank())">New recurring ticket</button>

  <form v-if="editing" class="card stack" @submit.prevent="save">
    <label>Short description <input v-model="editing.title" required maxlength="200" placeholder="Patching {{month}}" /></label>
    <div class="field"><span>Long description</span><MarkdownEditor v-model="editing.description" :rows="5" no-images="Images can't be added to a recurring ticket." /></div>
    <p class="muted small">
      Placeholders for the date it is due:
      <template v-for="(example, key, i) in PLACEHOLDERS" :key="key"><template v-if="i">, </template><code v-text="`{{${key}}}`" /> {{ example }}</template>.
    </p>
    <div class="field"><span>Contacts (affected users / callers)</span><ContactsPicker v-model="editing.contacts" /></div>
    <div class="field"><span>Configuration Items (what the ticket is about)</span><CisPicker v-model="editing.cis" /></div>
    <div class="row ticket-priority">
      <label>Users affected
        <select v-model="editing.impact"><option v-for="i in IMPACTS" :key="i.value" :value="i.value">{{ i.label }}</option></select>
      </label>
      <label>Degradation
        <select v-model="editing.degradation"><option v-for="d in DEGRADATIONS" :key="d.value" :value="d.value">{{ d.label }}</option></select>
      </label>
      <label>Assignment group
        <select v-model="editing.group">
          <option value="">Default</option>
          <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
        </select>
      </label>
    </div>

    <h3>Schedule</h3>
    <div class="row">
      <label>Every <input v-model.number="editing.every" type="number" min="1" :max="{ day: 365, week: 52, month: 24 }[editing.unit]" required /></label>
      <label>Unit
        <select v-model="editing.unit">
          <option value="day">days</option>
          <option value="week">weeks</option>
          <option value="month">months</option>
        </select>
      </label>
      <label v-if="editing.unit === 'month'">On day <input v-model.number="editing.month_day" type="number" min="1" max="31" required /></label>
      <label>At <input v-model="editing.at_time" type="time" required /></label>
    </div>
    <div v-if="editing.unit === 'week'" class="row" role="group" aria-label="Weekdays">
      <label v-for="(name, i) in WEEKDAYS" :key="name" class="inline"><input v-model="editing.weekdays" type="checkbox" :value="i + 1" /> {{ name }}</label>
    </div>
    <p v-if="editing.unit === 'month' && editing.month_day > 28" class="muted small">In shorter months, on the last day.</p>
    <div class="row">
      <label>Starting <input v-model="editing.start_on" type="date" required /></label>
      <label>Time zone <input v-model="editing.timezone" list="recurring-zones" required /></label>
      <datalist id="recurring-zones"><option v-for="z in zones" :key="z" :value="z" /></datalist>
    </div>
    <label class="inline"><input v-model="editing.enabled" type="checkbox" /> On</label>
    <div class="row">
      <button :disabled="busy">Save</button>
      <button type="button" class="link" @click="editing = null">Cancel</button>
    </div>
  </form>

  <p v-if="error" class="error" role="alert">{{ error }}</p>
  <p v-if="opened" role="status">Opened <RouterLink :to="`/tickets/${opened.id}`" class="mono">{{ opened.id }}</RouterLink>.</p>

  <div class="table-wrap">
    <table class="tickets">
      <thead><tr><th>Ticket</th><th>Schedule</th><th>Next</th><th>Last</th><th></th></tr></thead>
      <tbody>
        <tr v-for="r in items" :key="r.id">
          <td>
            {{ r.title }}
            <div class="muted small">{{ [r.assignment_group, ...r.cis.map((c) => c.name)].filter(Boolean).join(' · ') }}</div>
            <div v-if="r.last_error" class="error small">Couldn't open the last ticket, trying again: {{ r.last_error }}</div>
          </td>
          <td>{{ describe(r.schedule) }}<div class="muted small">{{ r.schedule.timezone }}</div></td>
          <td>
            <span v-if="!r.enabled" class="badge">off</span>
            <span v-else :title="r.upcoming.map(when).join('\n')">{{ when(r.upcoming[0]) }}</span>
          </td>
          <td><RouterLink v-if="r.last_ticket" :to="`/tickets/${r.last_ticket}`" class="mono">{{ r.last_ticket }}</RouterLink><span v-else class="muted">—</span></td>
          <td class="actions">
            <button class="link" :disabled="busy" @click="run(r)">Open now</button>
            <button class="link" @click="edit(toForm(r))">Edit</button>
            <button class="link danger-text" :disabled="busy" @click="remove(r)">Delete</button>
          </td>
        </tr>
        <tr v-if="!items.length"><td colspan="5" class="muted">No recurring tickets yet.</td></tr>
      </tbody>
    </table>
  </div>
</template>
