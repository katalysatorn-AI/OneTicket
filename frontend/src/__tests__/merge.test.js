import { describe, it, expect } from 'vitest'
import { assignChanged, mergeById } from '../merge'

describe('live-update merging', () => {
  it('copies only what changed and drops removed keys', () => {
    const tags = ['a']
    const t = { title: 'x', tags, gone: 1 }
    assignChanged(t, { title: 'y', tags: ['a'] })
    expect(t).toEqual({ title: 'y', tags: ['a'] })
    expect(t.tags).toBe(tags) // equal value: the same array is kept
  })
  it('keeps existing objects and follows the new order', () => {
    const a = { id: 1, v: 1 }
    const b = { id: 2, v: 1 }
    const list = [a, b]
    mergeById(list, [{ id: 3, v: 1 }, { id: 1, v: 2 }])
    expect(list.map((x) => x.id)).toEqual([3, 1])
    expect(list[1]).toBe(a)
    expect(a.v).toBe(2)
  })
})
