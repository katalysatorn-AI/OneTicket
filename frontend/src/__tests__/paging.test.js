import { describe, it, expect } from 'vitest'
import { pageInfo, offsetOf, toggleSort, sortMark } from '../paging'

describe('pageInfo', () => {
  it('describes a page', () => {
    expect(pageInfo(0, 50, 10041)).toEqual({ from: 1, to: 50, page: 1, pages: 201 })
    expect(pageInfo(10000, 50, 10041)).toEqual({ from: 10001, to: 10041, page: 201, pages: 201 })
  })
  it('handles no tickets', () => {
    expect(pageInfo(0, 50, 0)).toEqual({ from: 0, to: 0, page: 1, pages: 1 })
  })
})

describe('offsetOf', () => {
  it('keeps the page within range', () => {
    expect(offsetOf(3, 25, 100)).toBe(50)
    expect(offsetOf(0, 25, 100)).toBe(0)
    expect(offsetOf(99, 25, 100)).toBe(75)
    expect(offsetOf(2, 25, 0)).toBe(0)
  })
})

describe('sorting', () => {
  it('toggles a column and starts new ones the natural way round', () => {
    expect(toggleSort('-id', 'id')).toBe('id')
    expect(toggleSort('id', 'id')).toBe('-id')
    expect(toggleSort('-id', 'priority')).toBe('-priority')
    expect(toggleSort('-id', 'title')).toBe('title')
  })
  it('marks the sorted column', () => {
    expect(sortMark('title', 'title')).toBe('▲')
    expect(sortMark('-title', 'title')).toBe('▼')
    expect(sortMark('-id', 'title')).toBe('')
  })
})
