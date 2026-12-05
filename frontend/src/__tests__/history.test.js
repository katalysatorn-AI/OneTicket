import { describe, it, expect } from 'vitest'
import { timeline, who } from '../history'

const ev = (id, at, field = 'status') => ({ id, created_at: at, field })
const note = (id, at) => ({ id, created_at: at })

describe('timeline (notes and changes in one list)', () => {
  it('merges newest first, leaving out note events', () => {
    const events = [
      ev(4, '2026-12-05T10:03:00Z', 'note'),
      ev(3, '2026-12-05T10:02:00Z'),
      ev(1, '2026-12-05T10:00:00Z', 'created'),
    ]
    const notes = [note(7, '2026-12-05T10:01:00Z'), note(8, '2026-12-05T10:03:00Z')]
    expect(timeline(notes, events).map((r) => r.key)).toEqual(['note-8', 'change-3', 'note-7', 'change-1'])
  })
  it('puts changes after notes at the same second, newest id first', () => {
    const at = '2026-12-05T10:00:00Z'
    const rows = timeline([note(2, at)], [ev(6, at), ev(5, at, 'created')])
    expect(rows.map((r) => r.key)).toEqual(['note-2', 'change-6', 'change-5'])
  })
  it('puts a note\'s email above the note at the same second', () => {
    const at = '2026-12-05T10:00:00Z'
    const rows = timeline([note(2, at)], [ev(9, at, 'email_sent'), ev(8, at)])
    expect(rows.map((r) => r.key)).toEqual(['change-9', 'note-2', 'change-8'])
  })
  it('works with only notes, or nothing loaded yet', () => {
    expect(timeline([note(1, 'x')], null).map((r) => r.key)).toEqual(['note-1'])
    expect(timeline(null, null)).toEqual([])
  })
})

describe('who', () => {
  it('names the user, how, or OneTicket', () => {
    expect(who({ actor: 'Ann', via: 'Resolve rules' })).toBe('Ann, via Resolve rules')
    expect(who({ actor: 'Ann', via: null })).toBe('Ann')
    expect(who({ actor: null, via: 'Webhook "Pangolin"' })).toBe('Webhook "Pangolin"')
    expect(who({ actor: null, via: null })).toBe('OneTicket')
  })
})
