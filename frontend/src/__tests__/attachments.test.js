import { describe, it, expect } from 'vitest'
import { fileSize, tooBig } from '../attachments'

describe('attachments', () => {
  it('formats sizes', () => {
    expect(fileSize(500)).toBe('500 B')
    expect(fileSize(1536)).toBe('1.5 KB')
    expect(fileSize(1024 * 1024)).toBe('1 MB')
    expect(fileSize(25 * 1024 * 1024)).toBe('25 MB')
  })
  it('finds files over the limit', () => {
    expect(tooBig([{ name: 'a', size: 10 }, { name: 'b', size: 3 * 1024 * 1024 }], 2)).toEqual(['b'])
  })
})
