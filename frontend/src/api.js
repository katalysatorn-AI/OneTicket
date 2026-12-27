// Thin wrapper over fetch for the OneTicket API. The session lives in an
// HttpOnly cookie, so there's no token handling here.
export async function request(method, path, body) {
  const res = await fetch(`/api${path}`, {
    method,
    credentials: 'same-origin',
    headers: body ? { 'Content-Type': 'application/json' } : {},
    body: body ? JSON.stringify(body) : undefined,
  })
  const text = await res.text()
  const data = text ? JSON.parse(text) : null
  if (!res.ok) {
    const err = new Error(data?.error || res.statusText)
    err.status = res.status
    throw err
  }
  return data
}

// Uploads any file as the raw request body; returns the attachment.
async function uploadFile(ticketId, file, noteId) {
  const q = new URLSearchParams({ name: file.name })
  if (noteId) q.set('note_id', noteId)
  return uploadRaw(`/api/tickets/${ticketId}/attachments?${q}`, file)
}

// POSTs a file as the raw request body to `url`; returns the JSON reply.
export async function uploadRaw(url, file) {
  const res = await fetch(url, {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': file.type || 'application/octet-stream' },
    body: file,
  })
  const data = await res.json().catch(() => null)
  if (!res.ok) {
    const err = new Error(data?.error || (res.status === 413 ? `${file.name} is too large` : res.statusText))
    err.status = res.status
    throw err
  }
  return data
}

// Uploads an image as the raw request body; returns { url }.
async function uploadImage(ticketId, file) {
  const res = await fetch(`/api/tickets/${ticketId}/images`, {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': file.type },
    body: file,
  })
  const data = await res.json().catch(() => null)
  if (!res.ok) {
    const err = new Error(data?.error || (res.status === 413 ? 'the image is too large' : res.statusText))
    err.status = res.status
    throw err
  }
  return data
}

export const api = {
  // { close_after_days }: resolved tickets close by themselves after this.
  // { title, saved_title, default_title, locked }: the instance's title.
  branding: () => request('GET', '/branding'),
  updateBranding: (b) => request('PUT', '/branding', b),
  // Admin: {public, internal, change}, each '#rrggbb' or null for the default.
  updateHistoryColours: (c) => request('PUT', '/branding/history-colours', c),
  uploadLogo: async (file) => {
    const res = await fetch('/api/branding/logo', {
      method: 'PUT',
      credentials: 'same-origin',
      headers: { 'Content-Type': file.type || 'application/octet-stream' },
      body: file,
    })
    const data = await res.json().catch(() => null)
    if (!res.ok) throw new Error(data?.error || (res.status === 413 ? 'the logo can be up to 1 MB' : res.statusText))
    return data
  },
  deleteLogo: () => request('DELETE', '/branding/logo'),
  // { unread, notifications: [{ id, ticket, ticket_title, kind, actor, detail, created_at, read }] }
  notifications: (params = {}) => request('GET', `/notifications?${new URLSearchParams(params)}`),
  // { ids?, ticket?, all? } -> { unread }
  readNotifications: (which) => request('POST', '/notifications/read', which),
  // Every change to a ticket, newest first: [{ id, field, old_value, new_value, actor, via, created_at }].
  ticketHistory: (ticketId) => request('GET', `/tickets/${ticketId}/history`),
  // The webhook service a "Create a CI for ..." task ticket is about, or null.
  ciTask: (ticketId) => request('GET', `/tickets/${ticketId}/ci-task`),
  // Settle it: link the service to ciId ("CI00003"), or null for no CI (admin).
  doCiTask: (ticketId, ciId) => request('POST', `/tickets/${ticketId}/ci-task`, { ci_id: ciId }),
  ticketSettings: () => request('GET', '/ticket-settings'),
  // { mode: 'automatic' | 'suggested', matrix: [{ impact, degradation, priority }] }
  priority: () => request('GET', '/priority'),
  // { encrypted, can_encrypt, prompt, key_source }
  encryption: () => request('GET', '/encryption'),
  // Admin: "Encrypt now". OneTicket restarts to do it (202).
  encryptNow: () => request('POST', '/encryption'),
  // Admin: 'never' (don't ask again) or 'ask'.
  setEncryptionPrompt: (prompt) => request('PUT', '/encryption/prompt', { prompt }),
  // Admin. In automatic mode, every ticket that isn't closed follows the matrix.
  savePriority: (settings) => request('PUT', '/priority', settings),
  // { warn_percent, targets: [{ priority, response_minutes, resolve_minutes }] }
  sla: () => request('GET', '/sla'),
  // Service portal forms (admin). A form: { name, description, category, title_template,
  // description_template, note_template, assignment_group_id, impact, degradation, enabled,
  // position, group_ids, ci_ids, variables: [{ key, label, kind, required, options, help }] }
  portalForms: () => request('GET', '/portal-forms'),
  // API tokens: yours, or every token for admins (all = true).
  tokens: (all = false) => request('GET', `/tokens${all ? '?all=true' : ''}`),
  // { name, expires_in_days, service_account_id? } -> { token (shown once), ...info }
  createToken: (t) => request('POST', '/tokens', t),
  revokeToken: (id) => request('DELETE', `/tokens/${id}`),
  serviceAccounts: () => request('GET', '/service-accounts'),
  createServiceAccount: (a) => request('POST', '/service-accounts', a),
  // { url, port }: where the service portal is (url null without PORTAL_PUBLIC_URL).
  portalInfo: () => request('GET', '/portal-forms/info'),
  createPortalForm: (f) => request('POST', '/portal-forms', f),
  updatePortalForm: (id, f) => request('PUT', `/portal-forms/${id}`, f),
  deletePortalForm: (id) => request('DELETE', `/portal-forms/${id}`),
  saveSla: (settings) => request('PUT', '/sla', settings),
  updateTicketSettings: (s) => request('PUT', '/ticket-settings', s),
  // Queues: saved ticket queries, shared with users and groups.
  queues: () => request('GET', '/queues'),
  queue: (id) => request('GET', `/queues/${id}`),
  // One page: { tickets, total, limit, offset, sort, warnings }.
  queueTickets: (id, params = {}) => request('GET', `/queues/${id}/tickets?${new URLSearchParams(params)}`),
  previewQueue: (q) => request('GET', `/queues/preview?${new URLSearchParams({ q, limit: 1 })}`),
  createQueue: (q) => request('POST', '/queues', q),
  updateQueue: (id, patch) => request('PATCH', `/queues/${id}`, patch),
  deleteQueue: (id) => request('DELETE', `/queues/${id}`),
  // Who else is viewing or writing on a ticket, and this tab's own report:
  // { tab, activity: 'viewing' | 'writing' | 'gone', field?: 'description' | 'note' }.
  presence: (id) => request('GET', `/presence/${id}`),
  reportPresence: (id, report) => request('POST', `/presence/${id}`, report),
  uploadImage,
  providers: () => request('GET', '/auth/providers'),
  me: () => request('GET', '/auth/me'),
  login: (username, password) => request('POST', '/auth/local/login', { username, password }),
  logout: () => request('POST', '/auth/logout'),
  preferences: () => request('GET', '/preferences'),
  updatePreferences: (changes) => request('PATCH', '/preferences', changes),
  users: () => request('GET', '/users'),
  user: (id) => request('GET', `/users/${id}`),
  createUser: (u) => request('POST', '/users', u),
  updateUser: (id, patch) => request('PATCH', `/users/${id}`, patch),
  deleteUser: (id) => request('DELETE', `/users/${id}`),
  setPassword: (id, body) => request('PUT', `/users/${id}/password`, body),
  clearPassword: (id) => request('DELETE', `/users/${id}/password`),
  unlinkIdentity: (id, identityId) => request('DELETE', `/users/${id}/identities/${identityId}`),
  accountSettings: () => request('GET', '/account-settings'),
  updateAccountSettings: (s) => request('PUT', '/account-settings', s),
  // Configuration items (CIs). params: { q, kind_id, status, owner_group_id, parent }
  cis: (params = {}) => {
    const qs = new URLSearchParams(Object.entries(params).filter(([, v]) => v !== '' && v != null)).toString()
    return request('GET', `/cis${qs ? `?${qs}` : ''}`)
  },
  ci: (id) => request('GET', `/cis/${id}`),
  createCi: (c) => request('POST', '/cis', c),
  updateCi: (id, c) => request('PUT', `/cis/${id}`, c),
  deleteCi: (id) => request('DELETE', `/cis/${id}`),
  addCiNote: (id, body) => request('POST', `/cis/${id}/notes`, { body }),
  reactivateCi: (id) => request('POST', `/cis/${id}/reactivate`),
  // Every change to a CI, newest first (same shape as ticketHistory).
  ciHistory: (id) => request('GET', `/cis/${id}/history`),
  ciKinds: () => request('GET', '/ci-kinds'),
  createCiKind: (name) => request('POST', '/ci-kinds', { name }),
  renameCiKind: (id, name) => request('PUT', `/ci-kinds/${id}`, { name }),
  deleteCiKind: (id) => request('DELETE', `/ci-kinds/${id}`),
  groups: () => request('GET', '/groups'),
  group: (id) => request('GET', `/groups/${id}`),
  createGroup: (g) => request('POST', '/groups', g),
  updateGroup: (id, patch) => request('PATCH', `/groups/${id}`, patch),
  deleteGroup: (id) => request('DELETE', `/groups/${id}`),
  addMember: (id, userId) => request('PUT', `/groups/${id}/members/${userId}`),
  removeMember: (id, userId) => request('DELETE', `/groups/${id}/members/${userId}`),
  addMapping: (id, m) => request('POST', `/groups/${id}/oidc-mappings`, m),
  removeMapping: (id, mappingId) => request('DELETE', `/groups/${id}/oidc-mappings/${mappingId}`),
  oidcProviders: () => request('GET', '/oidc-providers'),
  oidcProvider: (id) => request('GET', `/oidc-providers/${id}`),
  createOidcProvider: (p) => request('POST', '/oidc-providers', p),
  updateOidcProvider: (id, p) => request('PATCH', `/oidc-providers/${id}`, p),
  deleteOidcProvider: (id) => request('DELETE', `/oidc-providers/${id}`),
  testOidcProvider: (id) => request('POST', `/oidc-providers/${id}/test`),
  smtp: () => request('GET', '/smtp'),
  updateSmtp: (s) => request('PUT', '/smtp', s),
  testSmtp: (to) => request('POST', '/smtp/test', { to }),
  // Email in (admin): the IMAP mailbox read for new tickets and replies, with the latest emails read.
  mailIn: () => request('GET', '/mail-in'),
  updateMailIn: (s) => request('PUT', '/mail-in', s),
  // Check the mailbox now: { handled, error }.
  checkMailIn: () => request('POST', '/mail-in/check'),
  // Knowledge base: [{ id, title, folder, status, audience, excerpt, updated_at }], best matches first.
  kbArticles: (q = '', status = '') => request('GET', `/kb?${new URLSearchParams({ q, ...(status ? { status } : {}) })}`),
  // { id, title, body, folder_id, folder (its path), status ('draft' | 'published'), audience ('public' | 'internal'), created_by, updated_by, ... }
  kbArticle: (id) => request('GET', `/kb/${id}`),
  createKbArticle: (a) => request('POST', '/kb', a),
  updateKbArticle: (id, a) => request('PUT', `/kb/${id}`, a),
  deleteKbArticle: (id) => request('DELETE', `/kb/${id}`),
  // { folders: [{ id, name, parent_id }], articles: [{ id, title, folder_id, status, audience }] }
  kbTree: () => request('GET', '/kb/tree'),
  createKbFolder: (f) => request('POST', '/kb-folders', f),
  updateKbFolder: (id, f) => request('PUT', `/kb-folders/${id}`, f),
  deleteKbFolder: (id) => request('DELETE', `/kb-folders/${id}`),
  // Outgoing webhooks (admin): [{ id, name, enabled, format, url_hint, has_secret, events, group_id, max_priority,
  // last_sent_at, last_status, last_error }]. url and secret are write-only.
  outgoingWebhooks: () => request('GET', '/outgoing-webhooks'),
  createOutgoingWebhook: (h) => request('POST', '/outgoing-webhooks', h),
  updateOutgoingWebhook: (id, h) => request('PUT', `/outgoing-webhooks/${id}`, h),
  deleteOutgoingWebhook: (id) => request('DELETE', `/outgoing-webhooks/${id}`),
  // Sends a made-up event once: { ok, status, error }.
  testOutgoingWebhook: (id) => request('POST', `/outgoing-webhooks/${id}/test`),
  contacts: (q = '') => request('GET', `/contacts${q ? `?${new URLSearchParams({ q })}` : ''}`),
  contact: (id) => request('GET', `/contacts/${id}`),
  createContact: (c) => request('POST', '/contacts', c),
  updateContact: (id, c) => request('PUT', `/contacts/${id}`, c),
  deleteContact: (id) => request('DELETE', `/contacts/${id}`),
  search: (q, { limit = 20, offset = 0 } = {}) => request('GET', `/search?${new URLSearchParams({ q, limit, offset })}`),
  // One page of tickets: { tickets, total, limit, offset, sort, warnings }.
  // params: status, priority (comma lists), parent, q (search syntax), sort,
  // limit, offset.
  tickets: (params = {}) => request('GET', `/tickets?${new URLSearchParams(params)}`),
  ticket: (id) => request('GET', `/tickets/${id}`),
  createTicket: (t) => request('POST', '/tickets', t),
  updateTicket: (id, patch) => request('PATCH', `/tickets/${id}`, patch),
  createParent: (id, t) => request('POST', `/tickets/${id}/parent`, t),
  notes: (id) => request('GET', `/tickets/${id}/notes`),
  addNote: (id, note) => request('POST', `/tickets/${id}/notes`, note),
  // File attachments: the ticket's files; upload one (on a note with noteId); remove one.
  attachments: (id) => request('GET', `/tickets/${id}/attachments`),
  uploadAttachment: (id, file, noteId) => uploadFile(id, file, noteId),
  deleteAttachment: (aid) => request('DELETE', `/attachments/${aid}`),
  // Watchers: [{ id, username, name }]; watch / unwatch return the new list.
  watchers: (id) => request('GET', `/tickets/${id}/watchers`),
  watch: (id) => request('PUT', `/tickets/${id}/watch`),
  unwatch: (id) => request('DELETE', `/tickets/${id}/watch`),
  // Canned responses: shared ones and mine; { name, body, shared }.
  cannedResponses: () => request('GET', '/canned-responses'),
  createCannedResponse: (c) => request('POST', '/canned-responses', c),
  updateCannedResponse: (id, c) => request('PUT', `/canned-responses/${id}`, c),
  deleteCannedResponse: (id) => request('DELETE', `/canned-responses/${id}`),
  // Recurring tickets (admin): templates with { schedule }; run opens one now.
  recurringTickets: () => request('GET', '/recurring-tickets'),
  createRecurringTicket: (r) => request('POST', '/recurring-tickets', r),
  updateRecurringTicket: (id, r) => request('PUT', `/recurring-tickets/${id}`, r),
  deleteRecurringTicket: (id) => request('DELETE', `/recurring-tickets/${id}`),
  runRecurringTicket: (id) => request('POST', `/recurring-tickets/${id}/run`),
  // Reports for a period (dates, both included); CSV at /api/reports/tickets.csv.
  // A ticket's satisfaction survey, or null if none was sent.
  ticketSatisfaction: (id) => request('GET', `/tickets/${id}/satisfaction`),
  report: (from, to) => request('GET', `/reports?${new URLSearchParams({ from, to })}`),
  // Bulk edit: the same change (status, priority, assignment_group_id, assignee_id) to many tickets; [{ id, error }].
  bulkEditTickets: (ids, changes) => request('POST', '/tickets/bulk', { ids, changes }),
  // Emails a contact on the ticket a single-use link to see it and reply; { to, expires_at }.
  sendContactLink: (id, contactId) => request('POST', `/tickets/${id}/contact-access`, { contact_id: contactId }),
  noteEmail: () => request('GET', '/note-email'),
  updateNoteEmail: (s) => request('PUT', '/note-email', s),
  monitors: () => request('GET', '/monitors'),
  createMonitors: (m) => request('POST', '/monitors', m),
  updateMonitor: (id, m) => request('PATCH', `/monitors/${id}`, m),
  deleteMonitor: (id) => request('DELETE', `/monitors/${id}`),
  checkMonitor: (id) => request('POST', `/monitors/${id}/check`),
  webhookChecks: () => request('GET', '/webhook-checks'),
  createWebhookCheck: (w) => request('POST', '/webhook-checks', w),
  updateWebhookCheck: (id, w) => request('PATCH', `/webhook-checks/${id}`, w),
  deleteWebhookCheck: (id) => request('DELETE', `/webhook-checks/${id}`),
  forgetWebhookService: (id, serviceId) => request('DELETE', `/webhook-checks/${id}/services/${serviceId}`),
  // { ci_id: 'CI00003' | null } links (or never links) a service; { match_by_name: true } undoes that.
  setWebhookServiceCi: (id, serviceId, body) => request('PATCH', `/webhook-checks/${id}/services/${serviceId}`, body),
}

export const STATUSES = ['open', 'in_progress', 'blocked', 'resolved', 'closed']
// The ones a person can pick: tickets close by themselves some days after
// being resolved (Settings › Tickets), and closed tickets are read-only.
export const SETTABLE_STATUSES = STATUSES.filter((s) => s !== 'closed')
export const statusLabel = (s) => s.replace('_', ' ')

// Default profile fields shown for every user.
export const PROFILE_FIELDS = [
  { key: 'display_name', label: 'Name' },
  { key: 'email', label: 'Email', type: 'email' },
  { key: 'job_title', label: 'Job title' },
  { key: 'department', label: 'Department' },
  { key: 'phone', label: 'Phone', type: 'tel' },
]
// Profile fields that can't be edited, as { key: reason }. Fields an identity
// provider manages are locked for everyone, admins included.
export const managedFields = (u) => {
  const out = {}
  if (u?.managed_name) out.display_name = `Managed by ${u.managed_by}`
  if (u?.managed_email) out.email = `Managed by ${u.managed_by}`
  return out
}
export const displayName = (u) => u?.display_name || u?.username
export const sourceLabel = (src, providers = []) => {
  if (!src || src === 'manual') return 'manual'
  const id = Number(src.split(':')[1])
  return `synced from ${providers.find((p) => p.id === id)?.name || 'SSO'}`
}
