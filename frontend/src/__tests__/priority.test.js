import { describe, it, expect } from 'vitest'
import { lookup, grid, fromGrid, priorityLabel, impactLabel, degradationLabel } from '../priority'

const matrix = [
  { impact: 'one', degradation: 'minor', priority: 4 },
  { impact: 'everyone', degradation: 'down', priority: 1 },
]

describe('priority', () => {
  it('looks a pair up in the matrix', () => {
    expect(lookup(matrix, 'everyone', 'down')).toBe(1)
    expect(lookup(matrix, 'team', 'down')).toBeNull()
    expect(lookup(null, 'one', 'minor')).toBeNull()
  })
  it('turns the matrix into a 4x4 grid and back', () => {
    const g = grid(matrix)
    expect(g).toHaveLength(4)
    expect(g[0].impact.value).toBe('one')
    expect(g[0].cells.map((c) => c.degradation.value)).toEqual(['minor', 'degraded', 'partial', 'down'])
    expect(g[3].cells[3].priority).toBe(1)
    g[1].cells[0].priority = '2' // a <select> gives strings
    const back = fromGrid(g)
    expect(back).toHaveLength(16)
    expect(back.find((c) => c.impact === 'team' && c.degradation === 'minor').priority).toBe(2)
  })
  it('labels', () => {
    expect(priorityLabel(2)).toBe('P2')
    expect(priorityLabel(null)).toBe('—')
    expect(impactLabel('site')).toBe('A site or department')
    expect(degradationLabel('down')).toBe('Completely down')
    expect(impactLabel('odd')).toBe('odd')
  })
})
