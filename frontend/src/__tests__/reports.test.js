import { describe, it, expect } from 'vitest'
import { hours, presets, rating, responseRate, ratingRows } from '../reports'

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

describe('satisfaction', () => {
  it('formats the average rating', () => {
    expect(rating(null)).toBe('–')
    expect(rating(4)).toBe('4.0 / 5')
    expect(rating(11 / 3)).toBe('3.7 / 5')
  })
  it('gives the response rate', () => {
    expect(responseRate(0, 0)).toBe('–')
    expect(responseRate(4, 3)).toBe('75%')
    expect(responseRate(3, 1)).toBe('33%')
  })
  it('lists ratings from 5 down with their share', () => {
    expect(ratingRows([0, 1, 0, 1, 2])).toEqual([
      { rating: 5, count: 2, percent: 50 },
      { rating: 4, count: 1, percent: 25 },
      { rating: 3, count: 0, percent: 0 },
      { rating: 2, count: 1, percent: 25 },
      { rating: 1, count: 0, percent: 0 },
    ])
    expect(ratingRows([0, 0, 0, 0, 0]).every((r) => r.percent === 0)).toBe(true)
  })
})
