import { describe, it, expect } from 'vitest'
import { bulkChanges, bulkSummary } from '../bulk'

describe('bulk edit', () => {
  it('sends only chosen fields', () => {
    expect(bulkChanges({})).toEqual({})
    expect(bulkChanges({ status: 'resolved', priority: '2' })).toEqual({ status: 'resolved', priority: 2 })
    expect(bulkChanges({ group: '4', assignee: 'none' })).toEqual({ assignment_group_id: 4, assignee_id: null })
    expect(bulkChanges({ group: 'none' })).toEqual({ assignment_group_id: null })
  })
  it('summarises outcomes', () => {
    expect(bulkSummary([{ id: 'TICK00001', error: null }])).toBe('Changed 1 ticket.')
    expect(bulkSummary([{ id: 'A', error: null }, { id: 'B', error: 'ticket is closed' }])).toBe('Changed 1 ticket. 1 not changed: B (ticket is closed).')
  })
})
