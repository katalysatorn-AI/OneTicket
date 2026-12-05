import { describe, it, expect } from 'vitest'
import { tokenState, curlExample } from '../tokens'

describe('tokens', () => {
  it('works out a token state', () => {
    const now = Date.parse('2026-12-05T12:00:00Z')
    expect(tokenState({ expires_at: '2027-01-01T00:00:00Z' }, now)).toBe('active')
    expect(tokenState({ expires_at: '2026-01-01T00:00:00Z' }, now)).toBe('expired')
    expect(tokenState({ expires_at: '2027-01-01T00:00:00Z', revoked_at: '2026-12-01T00:00:00Z' }, now)).toBe('revoked')
  })
  it('shows how to use a token', () => {
    expect(curlExample('https://t.example', 'ot_x')).toBe('curl -H "Authorization: Bearer ot_x" https://t.example/api/tickets?limit=5')
  })
})
