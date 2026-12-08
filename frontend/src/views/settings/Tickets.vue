<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../../api'
import { grid, fromGrid, PRIORITIES, priorityLabel } from '../../priority'
import { splitMinutes, joinMinutes } from '../../sla'

// When resolved tickets close by themselves. Nobody closes tickets by hand,
// and closed tickets are read-only.
// Also the default assignment group new tickets get when none is chosen.
const form = ref(null)
const groups = ref([])
const msg = ref('')
const error = ref('')

// Priority: the mode and the matrix (users affected × degradation).
const prio = ref(null)
const prioMsg = ref('')
const prioError = ref('')
const toPrio = (s) => ({ mode: s.mode, rows: grid(s.matrix) })

// SLA targets, each as { value, unit } for the form.
const sla = ref(null)
const slaMsg = ref('')
const slaError = ref('')
const toSla = (s) => ({
  warn_percent: s.warn_percent,
  targets: s.targets.map((t) => ({
    priority: t.priority,
    response: splitMinutes(t.response_minutes),
    resolve: splitMinutes(t.resolve_minutes),
  })),
})
async function saveSla() {
  slaMsg.value = slaError.value = ''
  try {
    sla.value = toSla(
      await api.saveSla({
        warn_percent: Number(sla.value.warn_percent),
        targets: sla.value.targets.map((t) => ({
          priority: t.priority,
          response_minutes: joinMinutes(t.response),
          resolve_minutes: joinMinutes(t.resolve),
        })),
      }),
    )
    slaMsg.value = 'Saved.'
  } catch (e) {
    slaError.value = e.message
  }
}

async function savePrio() {
  prioMsg.value = prioError.value = ''
  try {
    prio.value = toPrio(await api.savePriority({ mode: prio.value.mode, matrix: fromGrid(prio.value.rows) }))
    prioMsg.value = 'Saved.'
  } catch (e) {
    prioError.value = e.message
  }
}

onMounted(async () => {
  api.priority().then((s) => (prio.value = toPrio(s)))
  api.sla().then((s) => (sla.value = toSla(s)))
  const [settings, all] = await Promise.all([api.ticketSettings(), api.groups()])
  groups.value = all.filter((g) => g.is_assignment)
  form.value = { ...settings, default_assignment_group_id: settings.default_assignment_group_id ?? '' }
})

async function save() {
  msg.value = error.value = ''
  try {
    const saved = await api.updateTicketSettings({
      close_after_days: Number(form.value.close_after_days),
      attachment_max_mb: Number(form.value.attachment_max_mb),
      default_assignment_group_id: form.value.default_assignment_group_id || null,
      survey_enabled: form.value.survey_enabled,
    })
    form.value = { ...saved, default_assignment_group_id: saved.default_assignment_group_id ?? '' }
    msg.value = 'Saved.'
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <h2>Tickets</h2>
  <p class="muted small">
    Resolvers set a ticket to <strong>resolved</strong>, never to closed. A resolved ticket closes by itself after the
    number of days below, unless it's reopened first. A <strong>closed</strong> ticket is read-only: no edits, notes or
    new child or parent tickets. If the problem comes back, it gets a new ticket (health checks do this too).
  </p>
  <form v-if="form" class="card stack" @submit.prevent="save">
    <label>Largest file attachment
      <span class="row"><input v-model="form.attachment_max_mb" type="number" min="1" max="100" required style="width:7em" /> MB</span>
      <span class="hint">Between 1 and 100. Files are stored in the database, so large ones make it (and its backups) grow.</span>
    </label>
    <label>Close resolved tickets after
      <span class="row"><input v-model="form.close_after_days" type="number" min="1" max="365" required style="width:7em" /> days</span>
      <span class="hint">Between 1 and 365. A change applies to tickets that are already resolved, counted from when they were resolved.</span>
    </label>
    <label>Default assignment group
      <select v-model="form.default_assignment_group_id">
        <option value="">None</option>
        <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
      </select>
      <span class="hint">
        New tickets get this group when nobody picks one, including tickets opened by health checks and webhooks.
        The new-ticket form starts with it selected; choosing <em>None</em> there still creates a ticket without a group.
        Only assignment groups can be chosen (mark one in <RouterLink to="/settings/groups">Groups</RouterLink>).
      </span>
    </label>
    <label class="inline">
      <input v-model="form.survey_enabled" type="checkbox" /> Send satisfaction surveys
    </label>
    <span class="hint">
      When a ticket without a parent is resolved, its first contact with an email address gets a link to rate the
      help from 1 to 5, with a comment. Only tickets resolved after this is turned on are asked, each once. Needs email
      (<RouterLink to="/settings/email">Email</RouterLink>) and the service portal's address (<code>PORTAL_PUBLIC_URL</code>).
      Answers show on the ticket and in <RouterLink to="/reports">Reports</RouterLink>.
    </span>
    <div class="row">
      <button>Save</button>
      <span v-if="msg" class="ok">{{ msg }}</span>
      <span v-if="error" class="error">{{ error }}</span>
    </div>
  </form>

  <h2>Priority</h2>
  <p class="muted small">
    Every ticket has <strong>users affected</strong> and <strong>degradation</strong>. The matrix turns each pair into a
    priority, P1 (highest) to P4. Health-check tickets are set to everyone, completely down.
  </p>
  <form v-if="prio" class="card stack" @submit.prevent="savePrio">
    <fieldset class="stack">
      <legend>How the priority is set</legend>
      <label class="inline"><input v-model="prio.mode" type="radio" value="suggested" />
        <span><strong>Suggested</strong>: the matrix sets it, and whoever works the ticket can still change it.</span></label>
      <label class="inline"><input v-model="prio.mode" type="radio" value="automatic" />
        <span><strong>Automatic</strong>: it always follows the matrix and can't be changed by hand. Saving brings every
          ticket that isn't closed in line with the matrix.</span></label>
    </fieldset>
    <table class="priority-matrix">
      <thead>
        <tr><th>Users affected ↓ · Degradation →</th><th v-for="c in prio.rows[0].cells" :key="c.degradation.value">{{ c.degradation.label }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="r in prio.rows" :key="r.impact.value">
          <th>{{ r.impact.label }}</th>
          <td v-for="c in r.cells" :key="c.degradation.value">
            <select v-model.number="c.priority" :class="['prio', `p${c.priority}`]" :aria-label="`${r.impact.label}, ${c.degradation.label}`">
              <option v-for="p in PRIORITIES" :key="p" :value="p">{{ priorityLabel(p) }}</option>
            </select>
          </td>
        </tr>
      </tbody>
    </table>
    <div class="row">
      <button>Save</button>
      <span v-if="prioMsg" class="ok">{{ prioMsg }}</span>
      <span v-if="prioError" class="error">{{ prioError }}</span>
    </div>
  </form>

  <h2>SLAs</h2>
  <p class="muted small">
    Targets per priority, counted from when a ticket is opened (calendar time). The <strong>response</strong> is the first
    note or the first move out of <em>open</em>; <strong>resolve</strong> sets the ticket's due date. Leave a target empty
    for none. Changing the priority moves the dates; a due date set by hand on a ticket stays. The assignee (or else the
    group) is notified when a ticket is due soon and when it is overdue.
  </p>
  <form v-if="sla" class="card stack" @submit.prevent="saveSla">
    <table class="sla-targets">
      <thead><tr><th>Priority</th><th>Respond within</th><th>Resolve within</th></tr></thead>
      <tbody>
        <tr v-for="t in sla.targets" :key="t.priority">
          <th><span :class="['badge', 'prio', `p${t.priority}`]">{{ priorityLabel(t.priority) }}</span></th>
          <td v-for="k in ['response', 'resolve']" :key="k">
            <span class="row">
              <input v-model="t[k].value" type="number" min="0.1" step="any" style="width:6em" :aria-label="`${priorityLabel(t.priority)} ${k}`" placeholder="none" />
              <select v-model="t[k].unit" :aria-label="`${priorityLabel(t.priority)} ${k} unit`">
                <option value="minutes">minutes</option><option value="hours">hours</option><option value="days">days</option>
              </select>
            </span>
          </td>
        </tr>
      </tbody>
    </table>
    <label>Warn when this much of the time to the due date has passed
      <span class="row"><input v-model="sla.warn_percent" type="number" min="1" max="99" required style="width:6em" /> %</span>
    </label>
    <p class="muted small">Saving moves the dates of every ticket that isn't done, except due dates set by hand.</p>
    <div class="row">
      <button>Save</button>
      <span v-if="slaMsg" class="ok">{{ slaMsg }}</span>
      <span v-if="slaError" class="error">{{ slaError }}</span>
    </div>
  </form>
</template>
