// API tokens (backend tokens.rs).

export const EXPIRY_CHOICES = [
  [30, '30 days'],
  [90, '90 days'],
  [180, '6 months'],
  [365, '1 year'],
  [730, '2 years'],
]

// "active", "expired" or "revoked".
export function tokenState(t, now = Date.now()) {
  if (t.revoked_at) return 'revoked'
  return new Date(t.expires_at) > now ? 'active' : 'expired'
}

// A curl example for a new token.
export function curlExample(origin, token) {
  return `curl -H "Authorization: Bearer ${token}" ${origin}/api/tickets?limit=5`
}
