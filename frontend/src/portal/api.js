// The service portal's API (backend portal.rs), on the portal's own port.
import { request, uploadRaw } from '../api'

export const portalApi = {
  branding: () => request('GET', '/branding'),
  providers: () => request('GET', '/auth/providers'),
  me: () => request('GET', '/auth/me'),
  login: (username, password) => request('POST', '/auth/local/login', { username, password }),
  logout: () => request('POST', '/auth/logout'),
  // [{ id, name, description, category, variables: [{ key, label, kind, required, options, help }] }]
  forms: () => request('GET', '/portal/forms'),
  // { form_id, values } for a form; { title, description, impact, degradation } for a general request.
  raise: (req) => request('POST', '/portal/tickets', req),
  // show: open, done or all
  tickets: (show = 'all') => request('GET', `/portal/tickets?show=${show}`),
  ticket: (id) => request('GET', `/portal/tickets/${id}`),
  // attachmentIds: files uploaded for the reply with uploadFile.
  reply: (id, body, attachmentIds = []) => request('POST', `/portal/tickets/${id}/notes`, { body, attachment_ids: attachmentIds }),
  // Uploads a file for a reply; returns { id, filename, size }.
  uploadFile: (id, file) => uploadRaw(`/api/portal/tickets/${id}/files?${new URLSearchParams({ name: file.name })}`, file),
  // Files on public notes: notes[].files = [{ id, filename, size }].
  fileUrl: (id, fileId) => `/api/portal/tickets/${id}/files/${fileId}`,
  contactFileUrl: (fileId) => `/api/portal/contact/files/${fileId}`,
  users: (q) => request('GET', `/portal/users?q=${encodeURIComponent(q)}`),
  cis: (q) => request('GET', `/portal/cis?q=${encodeURIComponent(q)}`),
  // Help articles: published, public knowledge base articles.
  kbArticles: (q = '', limit = 50) => request('GET', `/portal/kb?${new URLSearchParams({ q, limit })}`),
  kbArticle: (id) => request('GET', `/portal/kb/${id}`),
  kbTree: () => request('GET', '/portal/kb/tree'),
  // Contacts with an emailed link (no sign-in).
  redeemContactLink: (token) => request('POST', '/portal/contact/redeem', { token }),
  contactTicket: () => request('GET', '/portal/contact/ticket'),
  contactReply: (body) => request('POST', '/portal/contact/notes', { body }),
  contactLogout: () => request('POST', '/portal/contact/logout'),
  // Satisfaction survey from an emailed link (no sign-in).
  survey: (token) => request('GET', `/portal/survey/${encodeURIComponent(token)}`),
  answerSurvey: (token, rating, comment) => request('PUT', `/portal/survey/${encodeURIComponent(token)}`, { rating, comment }),
}
