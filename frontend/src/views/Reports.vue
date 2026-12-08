<script setup>
import { ref, computed, onMounted } from 'vue'
import { api } from '../api'
import { hours, presets, rating, responseRate, ratingRows } from '../reports'

// Open tickets by group and priority (now), and for a period: tickets
// opened and resolved, time to resolve, tickets and outages per CI, and a
// CSV of the period's tickets, and satisfaction survey answers.
const quick = presets()
const from = ref(quick[1][1])
const to = ref(quick[1][2])
const report = ref(null)
const error = ref('')
const loading = ref(false)

async function load() {
  error.value = ''
  loading.value = true
  try {
    report.value = await api.report(from.value, to.value)
  } catch (e) {
    error.value = e.message
  } finally {
    loading.value = false
  }
}
onMounted(load)
function pick([, f, t]) {
  from.value = f
  to.value = t
  load()
}
const csvUrl = computed(() => `/api/reports/tickets.csv?${new URLSearchParams({ from: from.value, to: to.value })}`)
const openTotals = computed(() => {
  const t = [0, 0, 0, 0]
  for (const r of report.value?.open_by_group ?? []) r.by_priority.forEach((n, i) => (t[i] += n))
  return t
})
const queue = (group, p) => `/search?q=${encodeURIComponent(`is:open group:"${group}" priority:${p}`)}`
</script>

<template>
  <h1>Reports</h1>
  <form class="row card report-period" @submit.prevent="load">
    <label class="inline">From <input v-model="from" type="date" required /></label>
    <label class="inline">to <input v-model="to" type="date" required /></label>
    <button :disabled="loading">Show</button>
    <span class="row small">
      <button v-for="p in quick" :key="p[0]" type="button" class="link" @click="pick(p)">{{ p[0] }}</button>
    </span>
    <a class="button secondary" :href="csvUrl" download>Export tickets (CSV)</a>
  </form>
  <p v-if="error" class="error">{{ error }}</p>

  <template v-if="report">
    <div class="report-tiles">
      <div class="card"><div class="muted small">Opened</div><div class="tile-value">{{ report.opened }}</div></div>
      <div class="card"><div class="muted small">Resolved</div><div class="tile-value">{{ report.resolved }}</div></div>
      <div class="card"><div class="muted small">Mean time to resolve</div><div class="tile-value">{{ hours(report.mean_hours) }}</div></div>
      <div class="card"><div class="muted small">Median time to resolve</div><div class="tile-value">{{ hours(report.median_hours) }}</div></div>
    </div>

    <h2>Open tickets by group and priority <span class="muted small">now</span></h2>
    <div class="table-wrap">
      <table class="tickets report-table">
        <thead><tr><th>Assignment group</th><th>P1</th><th>P2</th><th>P3</th><th>P4</th><th>Total</th></tr></thead>
        <tbody>
          <tr v-for="r in report.open_by_group" :key="r.group ?? ''">
            <td>{{ r.group ?? 'No group' }}</td>
            <td v-for="(n, i) in r.by_priority" :key="i" class="num"><RouterLink v-if="n && r.group" :to="queue(r.group, i + 1)">{{ n }}</RouterLink><template v-else-if="n">{{ n }}</template></td>
            <td class="num"><strong>{{ r.total }}</strong></td>
          </tr>
          <tr v-if="!report.open_by_group.length"><td colspan="6" class="muted">No open tickets.</td></tr>
        </tbody>
        <tfoot v-if="report.open_by_group.length">
          <tr><th>All</th><th v-for="(n, i) in openTotals" :key="i" class="num">{{ n || '' }}</th><th class="num">{{ openTotals.reduce((a, b) => a + b, 0) }}</th></tr>
        </tfoot>
      </table>
    </div>

    <h2>Time to resolve by priority <span class="muted small">resolved {{ report.from }} to {{ report.to }}</span></h2>
    <div class="table-wrap">
      <table class="tickets report-table">
        <thead><tr><th>Priority</th><th>Resolved</th><th>Mean time to resolve</th></tr></thead>
        <tbody>
          <tr v-for="r in report.by_priority" :key="r.priority">
            <td>P{{ r.priority }}</td><td class="num">{{ r.resolved }}</td><td class="num">{{ hours(r.mean_hours) }}</td>
          </tr>
          <tr v-if="!report.by_priority.length"><td colspan="3" class="muted">Nothing resolved in this period.</td></tr>
        </tbody>
      </table>
    </div>

    <h2>Satisfaction <span class="muted small">surveys sent and answered {{ report.from }} to {{ report.to }}</span></h2>
    <div class="report-tiles">
      <div class="card"><div class="muted small">Surveys sent</div><div class="tile-value">{{ report.satisfaction.sent }}</div></div>
      <div class="card"><div class="muted small">Answered</div><div class="tile-value">{{ report.satisfaction.answered }}</div></div>
      <div class="card"><div class="muted small">Response rate</div><div class="tile-value">{{ responseRate(report.satisfaction.sent, report.satisfaction.answered) }}</div></div>
      <div class="card"><div class="muted small">Average rating</div><div class="tile-value">{{ rating(report.satisfaction.average) }}</div></div>
    </div>
    <div v-if="report.satisfaction.answered" class="table-wrap">
      <table class="tickets report-table">
        <thead><tr><th>Rating</th><th>Answers</th><th></th></tr></thead>
        <tbody>
          <tr v-for="r in ratingRows(report.satisfaction.counts)" :key="r.rating">
            <td>{{ '★'.repeat(r.rating) }}</td>
            <td class="num">{{ r.count }}</td>
            <td class="rating-bar-cell"><span class="rating-bar" :style="{ width: r.percent + '%' }" /> <span class="muted small">{{ r.percent }}%</span></td>
          </tr>
        </tbody>
      </table>
    </div>
    <p v-else class="muted small">No answers in this period. Admins turn surveys on in <RouterLink to="/settings/tickets">Settings › Tickets</RouterLink>.</p>
    <template v-if="report.satisfaction.comments.length">
      <h3>Latest comments</h3>
      <div class="table-wrap">
        <table class="tickets report-table">
          <thead><tr><th>Ticket</th><th>Rating</th><th>Comment</th><th>Answered</th></tr></thead>
          <tbody>
            <tr v-for="c in report.satisfaction.comments" :key="c.ticket">
              <td><RouterLink :to="`/tickets/${c.ticket}`">{{ c.ticket }}</RouterLink> {{ c.title }}</td>
              <td class="num">{{ c.rating }}</td>
              <td class="comment-cell">{{ c.comment }}</td>
              <td class="muted small">{{ new Date(c.answered_at).toLocaleDateString() }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>

    <h2>Tickets and outages per Configuration Item <span class="muted small">opened {{ report.from }} to {{ report.to }}</span></h2>
    <p class="muted small">Outages are tickets marked as <em>down</em>, as health checks open them. The 25 busiest are shown.</p>
    <div class="table-wrap">
      <table class="tickets report-table">
        <thead><tr><th>Configuration Item</th><th>Outages</th><th>Tickets</th></tr></thead>
        <tbody>
          <tr v-for="c in report.cis" :key="c.id">
            <td><RouterLink :to="`/cis/${c.id}`">{{ c.id }}</RouterLink> {{ c.name }}</td>
            <td class="num">{{ c.outages || '' }}</td><td class="num">{{ c.tickets }}</td>
          </tr>
          <tr v-if="!report.cis.length"><td colspan="3" class="muted">No tickets with Configuration Items in this period.</td></tr>
        </tbody>
      </table>
    </div>
  </template>
</template>
