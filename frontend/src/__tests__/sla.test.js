import { describe, it, expect } from 'vitest'
import { splitMinutes, joinMinutes, relative, toLocalInput, fromLocalInput } from '../sla'

describe('sla', () => {
  it('splits and joins target minutes', () => {
    expect(splitMinutes(240)).toEqual({ value: 4, unit: 'hours' })
    expect(splitMinutes(4320)).toEqual({ value: 3, unit: 'days' })
    expect(splitMinutes(15)).toEqual({ value: 15, unit: 'minutes' })
    expect(splitMinutes(90)).toEqual({ value: 90, unit: 'minutes' })
    expect(splitMinutes(null)).toEqual({ value: '', unit: 'hours' })
    expect(joinMinutes({ value: 4, unit: 'hours' })).toBe(240)
    expect(joinMinutes({ value: '1.5', unit: 'hours' })).toBe(90)
    expect(joinMinutes({ value: '', unit: 'days' })).toBeNull()
  })

  it('describes due dates relative to now', () => {
    const now = Date.parse('2026-12-05T12:00:00Z')
    expect(relative('2026-12-05T12:45:00Z', now)).toBe('in 45 min')
    expect(relative('2026-12-05T09:00:00Z', now)).toBe('3 h ago')
    expect(relative('2026-12-10T12:00:00Z', now)).toBe('in 5 days')
  })

  it('round-trips datetime-local values', () => {
    const iso = '2026-12-31T17:00:00Z'
    expect(fromLocalInput(toLocalInput(iso))).toBe(iso)
    expect(toLocalInput(null)).toBe('')
    expect(fromLocalInput('')).toBeNull()
  })
})

describe('sla table', () => {
  it('formats durations', async () => {
    const { duration } = await import('../sla')
    expect(duration(240)).toBe('4 h')
    expect(duration(15)).toBe('15 min')
    expect(duration(3 * 1440 + 120)).toBe('3 days 2 h')
    expect(duration(1440)).toBe('1 day')
    expect(duration(0)).toBe('0 min')
  })

  it('builds response and resolution rows', async () => {
    const { slaRows } = await import('../sla')
    const now = Date.parse('2026-12-05T12:00:00Z')
    const t = {
      created_at: '2026-12-05T10:00:00Z',
      status: 'in_progress',
      respond_by: '2026-12-05T10:15:00Z',
      responded_at: '2026-12-05T10:05:00Z',
      response_sla: 'met',
      due_at: '2026-12-05T14:00:00Z',
      due_by_hand: false,
      sla: 'on_track',
    }
    const [resp, res] = slaRows(t, now)
    expect(resp).toMatchObject({ name: 'Response', target: '15 min', state: 'met', margin: '10 min early' })
    expect(res).toMatchObject({ name: 'Resolution', target: '4 h', at: null, state: 'on_track', margin: '2 h left' })
    const late = slaRows({ ...t, respond_by: null, due_at: '2026-12-05T11:00:00Z', due_by_hand: true, sla: 'overdue' }, now)
    expect(late).toHaveLength(1)
    expect(late[0]).toMatchObject({ target: 'set by hand', margin: '1 h over' })
    const done = slaRows({ ...t, respond_by: null, status: 'resolved', resolved_at: '2026-12-05T15:00:00Z', sla: 'missed' }, now)
    expect(done[0]).toMatchObject({ at: '2026-12-05T15:00:00Z', margin: '1 h late' })
  })
})
