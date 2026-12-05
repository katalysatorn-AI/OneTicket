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
