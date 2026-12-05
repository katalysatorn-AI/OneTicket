import { describe, it, expect } from 'vitest'
import { homeRoute, ago } from '../home'

describe('homeRoute', () => {
  const queues = [{ id: 3 }, { id: 7 }]
  it('goes to the home queue', () => {
    expect(homeRoute(7, queues)).toEqual({ path: '/tickets', query: { queue: '7' } })
  })
  it('falls back to all tickets without one, or when it is gone', () => {
    expect(homeRoute(null, queues)).toEqual({ path: '/tickets' })
    expect(homeRoute(9, queues)).toEqual({ path: '/tickets' })
  })
})

describe('ago', () => {
  const now = Date.parse('2026-12-05T12:00:00Z')
  it('says how long ago', () => {
    expect(ago('2026-12-05T11:59:30Z', now)).toBe('just now')
    expect(ago('2026-12-05T11:55:00Z', now)).toBe('5 min ago')
    expect(ago('2026-12-05T09:00:00Z', now)).toBe('3 h ago')
    expect(ago('2026-12-01T12:00:00Z', now)).toBe('4 d ago')
    expect(ago('2026-10-01T12:00:00Z', now)).toBe('2026-10-01')
    expect(ago(null, now)).toBe('')
  })
})
