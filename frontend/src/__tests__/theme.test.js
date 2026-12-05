import { describe, it, expect } from 'vitest'
import { normalizeHex, textOn } from '../theme'

describe('normalizeHex', () => {
  it('accepts short and long hex, with or without #, any case', () => {
    expect(normalizeHex('#ABC')).toBe('#aabbcc')
    expect(normalizeHex('abc')).toBe('#aabbcc')
    expect(normalizeHex(' #1E90ff ')).toBe('#1e90ff')
  })
  it('rejects anything else', () => {
    for (const bad of ['', null, undefined, '#abcd', 'red', '#ggg', '#1234567']) expect(normalizeHex(bad)).toBeNull()
  })
})

describe('textOn', () => {
  it('picks the colour with the better contrast', () => {
    expect(textOn('#000000')).toBe('#fff')
    expect(textOn('#ffffff')).toBe('#000')
    expect(textOn('#1e3a8a')).toBe('#fff')
    expect(textOn('#fde047')).toBe('#000')
  })
})
