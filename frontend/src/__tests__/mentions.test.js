import { describe, it, expect } from 'vitest'
import { mentionAt, mentionMatches } from '../mentions'

describe('mentionAt', () => {
  it('finds the mention being typed', () => {
    expect(mentionAt('@')).toEqual({ from: 0, query: '' })
    expect(mentionAt('ping @al')).toEqual({ from: 5, query: 'al' })
    expect(mentionAt('(@j.doe')).toEqual({ from: 1, query: 'j.doe' })
  })

  it('ignores email addresses, @@ and finished mentions', () => {
    expect(mentionAt('mail vpn@ex')).toBeNull()
    expect(mentionAt('@@al')).toBeNull()
    expect(mentionAt('@alex ')).toBeNull()
    expect(mentionAt('no mention')).toBeNull()
  })
})

describe('mentionMatches', () => {
  const users = [
    { id: 1, username: 'alex', display_name: 'Alex Kim', is_active: true },
    { id: 2, username: 'blair', display_name: 'Blair Alexander', is_active: true },
    { id: 3, username: 'old', display_name: 'Alexis Old', is_active: false },
    { id: 4, username: 'bot', display_name: 'Alert bot', is_active: true, is_service: true },
    { id: 5, username: 'sam', display_name: null, is_active: true },
  ]

  it('lists every active person for a bare @', () => {
    expect(mentionMatches(users, '').map((u) => u.username)).toEqual(['alex', 'blair', 'sam'])
  })

  it('matches username and name, prefix matches first, without case', () => {
    expect(mentionMatches(users, 'ALEX').map((u) => u.username)).toEqual(['alex', 'blair'])
    expect(mentionMatches(users, 'lex').map((u) => u.username)).toEqual(['alex', 'blair'])
    expect(mentionMatches(users, 'kim').map((u) => u.username)).toEqual(['alex'])
  })

  it('skips inactive people and service accounts, and respects the limit', () => {
    expect(mentionMatches(users, 'al').map((u) => u.id)).not.toContain(3)
    expect(mentionMatches(users, 'al').map((u) => u.id)).not.toContain(4)
    expect(mentionMatches(users, '', 2)).toHaveLength(2)
  })
})
