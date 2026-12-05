import { describe, it, expect } from 'vitest'
import { byCategory, emptyValues, missing, matches } from '../portal/forms'

const forms = [
  { id: 1, name: 'VPN not working', description: 'Remote access', category: 'Network', variables: [] },
  { id: 2, name: 'Password reset', description: '', category: 'Accounts', variables: [] },
  { id: 3, name: 'Other thing', description: '', category: '', variables: [] },
  {
    id: 4,
    name: 'New starter',
    description: 'Accounts and a laptop',
    category: 'Accounts',
    variables: [
      { key: 'name', label: 'Name', required: true },
      { key: 'start', label: 'Start date', required: true },
      { key: 'notes', label: 'Notes', required: false },
    ],
  },
]

describe('portal forms', () => {
  it('groups by category, uncategorised first', () => {
    expect(byCategory(forms).map((g) => [g.category, g.forms.map((f) => f.id)])).toEqual([
      ['', [3]],
      ['Accounts', [2, 4]],
      ['Network', [1]],
    ])
  })

  it('tracks required values', () => {
    const v = emptyValues(forms[3])
    expect(v).toEqual({ name: '', start: '', notes: '' })
    expect(missing(forms[3], v)).toEqual(['Name', 'Start date'])
    expect(missing(forms[3], { ...v, name: 'Sam', start: '2026-12-24' })).toEqual([])
    expect(missing(forms[3], { ...v, name: '  ' })).toEqual(['Name', 'Start date'])
  })

  it('searches the catalogue', () => {
    expect(forms.filter((f) => matches(f, 'vpn')).map((f) => f.id)).toEqual([1])
    expect(forms.filter((f) => matches(f, 'accounts laptop')).map((f) => f.id)).toEqual([4])
    expect(forms.filter((f) => matches(f, '')).length).toBe(4)
  })
})
