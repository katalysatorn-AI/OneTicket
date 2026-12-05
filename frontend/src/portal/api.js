// The service portal's API (backend portal.rs), on the portal's own port.
import { request } from '../api'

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
  reply: (id, body) => request('POST', `/portal/tickets/${id}/notes`, { body }),
  users: (q) => request('GET', `/portal/users?q=${encodeURIComponent(q)}`),
  cis: (q) => request('GET', `/portal/cis?q=${encodeURIComponent(q)}`),
  // Contacts with an emailed link (no sign-in).
  redeemContactLink: (token) => request('POST', '/portal/contact/redeem', { token }),
  contactTicket: () => request('GET', '/portal/contact/ticket'),
  contactReply: (body) => request('POST', '/portal/contact/notes', { body }),
  contactLogout: () => request('POST', '/portal/contact/logout'),
}
