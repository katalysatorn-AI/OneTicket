import { describe, it, expect } from 'vitest'
import { tokens, asFilter, filtersIn, wordsIn, removeToken } from '../search'

describe('search query parsing', () => {
  it('splits on spaces except inside quotes', () => {
    expect(tokens('status:open contact:"Ann Lee" vpn').map((t) => t.text)).toEqual([
      'status:open',
      'contact:"Ann Lee"',
      'vpn',
    ])
  })
  it('reads filters, negation and aliases', () => {
    expect(asFilter('-is:done')).toMatchObject({ key: 'is', value: 'done', negate: true })
    expect(asFilter('contact:"Ann Lee"')).toMatchObject({ key: 'contact', value: 'Ann Lee' })
    expect(asFilter('asset:Plex')).toMatchObject({ key: 'ci', value: 'Plex' })
    expect(asFilter('nope:x')).toBeNull()
    expect(asFilter('plain')).toBeNull()
  })
  it('separates filters from words', () => {
    const q = 'printer status:open -is:done "paper jam"'
    expect(filtersIn(q).map((f) => f.key)).toEqual(['status', 'is'])
    expect(wordsIn(q)).toEqual(['printer', 'paper jam'])
  })
  it('removes a token and tidies spaces', () => {
    const q = 'a status:open b'
    expect(removeToken(q, tokens(q)[1])).toBe('a b')
  })
})
