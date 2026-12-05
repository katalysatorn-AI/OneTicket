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

import { buildTree, folderOptions, folderTrail } from '../kb'

const folders = [
  { id: 1, name: 'Using', parent_id: null },
  { id: 2, name: 'Tickets', parent_id: 1 },
  { id: 3, name: 'Help', parent_id: null },
]
const articles = [
  { id: 'KB00001', title: 'Basics', folder_id: 2 },
  { id: 'KB00002', title: 'Loose', folder_id: null },
  { id: 'KB00003', title: 'Raise', folder_id: 3 },
]

describe('kb tree', () => {
  it('nests folders and articles', () => {
    const t = buildTree(folders, articles)
    expect(t.folders.map((f) => f.name)).toEqual(['Using', 'Help'])
    expect(t.folders[0].folders[0].articles.map((a) => a.id)).toEqual(['KB00001'])
    expect(t.articles.map((a) => a.id)).toEqual(['KB00002'])
  })

  it('lists folders for a select, leaving out a folder and what is inside it', () => {
    expect(folderOptions(folders).map((f) => [f.name, f.depth])).toEqual([['Using', 0], ['Tickets', 1], ['Help', 0]])
    expect(folderOptions(folders, 1).map((f) => f.name)).toEqual(['Help'])
  })

  it('finds the way up from a folder', () => {
    expect(folderTrail(folders, 2)).toEqual([2, 1])
    expect(folderTrail(folders, null)).toEqual([])
  })
})
