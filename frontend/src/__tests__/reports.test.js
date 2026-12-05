import { describe, it, expect } from 'vitest'
import { hours, presets } from '../reports'

describe('reports', () => {
  it('formats durations', () => {
    expect(hours(null)).toBe('–')
    expect(hours(0.5)).toBe('30 min')
    expect(hours(2)).toBe('2 h')
    expect(hours(3.25)).toBe('3.3 h')
    expect(hours(72)).toBe('3 days')
  })
  it('makes periods', () => {
    const p = Object.fromEntries(presets(new Date('2026-03-15T12:00:00Z')).map(([l, f, t]) => [l, [f, t]]))
    expect(p['Last 7 days']).toEqual(['2026-03-09', '2026-03-15'])
    expect(p['This month']).toEqual(['2026-03-01', '2026-03-15'])
    expect(p['Last month']).toEqual(['2026-02-01', '2026-02-28'])
  })
})
