import { describe, it, expect } from 'vitest'
import { initialFor, historyColourVars } from '../branding'

describe('initialFor (the default logo letter)', () => {
  it('uses the base domain', () => {
    expect(initialFor('ticket.nonprod.katalysatorn.xyz', 'OneTicket')).toBe('K')
    expect(initialFor('katalysatorn.xyz', 'OneTicket')).toBe('K')
    expect(initialFor('tickets.example.co.uk', 'OneTicket')).toBe('E')
    expect(initialFor('localhost', 'OneTicket')).toBe('L')
  })
  it('falls back to the title for IP addresses', () => {
    expect(initialFor('192.168.1.5', 'Helpdesk')).toBe('H')
    expect(initialFor('::1', 'helpdesk')).toBe('H')
    expect(initialFor('', '')).toBe('O')
  })
})

describe('historyColourVars', () => {
  it('sets saved colours and clears defaults', () => {
    expect(historyColourVars({ public: null, internal: '#aa0000', change: '' })).toEqual({
      '--note-public': null,
      '--note-internal': '#aa0000',
      '--note-change': null,
    })
    expect(historyColourVars(undefined)['--note-change']).toBe(null)
  })
})
