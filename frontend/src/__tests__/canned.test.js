import { describe, it, expect } from 'vitest'
import { fill, insert } from '../canned'

const ticket = { id: 'TICK00042', title: 'VPN down', status: 'in_progress', assignee: 'Alex', assignment_group: 'Network', contacts: [{ name: 'Sam' }, { name: 'Kim' }] }

describe('canned responses', () => {
  it('fills placeholders', () => {
    expect(fill('Hi {contact}, {ticket} ({title}) is {status}. {assignee} in {group}. – {me}', ticket, { display_name: 'Claude' }))
      .toBe('Hi Sam, TICK00042 (VPN down) is in progress. Alex in Network. – Claude')
    expect(fill('{contacts}', ticket, null)).toBe('Sam, Kim')
  })
  it('keeps unknown placeholders and falls back for missing contacts', () => {
    expect(fill('Hi {contact} {unknown}', { contacts: [] }, { username: 'c' })).toBe('Hi there {unknown}')
  })
  it('inserts after existing text', () => {
    expect(insert('', 'x')).toBe('x')
    expect(insert('Hello\n', 'x')).toBe('Hello\n\nx')
  })
})
