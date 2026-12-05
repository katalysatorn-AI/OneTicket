import { describe, it, expect } from 'vitest'
import { kbUrl, kbMarkdown } from '../kb'

const a = (status, audience) => ({ id: 'KB00003', title: 'Reset [VPN]', status, audience })

describe('kb links', () => {
  it('links published public articles to the portal', () => {
    expect(kbUrl(a('published', 'public'), 'https://help.example/', 'https://ot.example')).toBe('https://help.example/kb/KB00003')
  })

  it('links everything else to OneTicket', () => {
    expect(kbUrl(a('draft', 'public'), 'https://help.example', 'https://ot.example')).toBe('https://ot.example/kb/KB00003')
    expect(kbUrl(a('published', 'internal'), 'https://help.example', 'https://ot.example')).toBe('https://ot.example/kb/KB00003')
    expect(kbUrl(a('published', 'public'), null, 'https://ot.example')).toBe('https://ot.example/kb/KB00003')
  })

  it('escapes the title in markdown', () => {
    expect(kbMarkdown(a('published', 'public'), null, 'https://ot.example')).toBe('[KB00003: Reset \\[VPN\\]](https://ot.example/kb/KB00003)')
  })
})
