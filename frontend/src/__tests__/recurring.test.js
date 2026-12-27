import { describe as group, it, expect } from 'vitest'
import { describe, blank, toForm, toBody } from '../recurring'

const base = { every: 1, weekdays: [], month_day: null, start_on: '2026-01-01', at_time: '09:00', timezone: 'Europe/London' }

group('recurring tickets', () => {
  it('describes schedules', () => {
    expect(describe({ ...base, unit: 'day' })).toBe('Every day at 09:00')
    expect(describe({ ...base, unit: 'week', every: 2, weekdays: [1, 5] })).toBe('Every 2 weeks on Mon, Fri at 09:00')
    const on = (month_day) => describe({ ...base, unit: 'month', month_day })
    expect([1, 2, 3, 11, 22, 31].map(on).map((s) => s.match(/the (\w+)/)[1])).toEqual(['1st', '2nd', '3rd', '11th', '22nd', '31st'])
  })
  it('starts from today', () => {
    const f = blank(new Date(2026, 0, 4), 'UTC') // a Sunday
    expect(f).toMatchObject({ start_on: '2026-01-04', month_day: 4, weekdays: [7], timezone: 'UTC' })
  })
  it('goes from the API to the form and back', () => {
    const saved = {
      id: 3, title: 'Patching', description: 'd', impact: 'team', degradation: 'minor', assignment_group_id: null, enabled: false,
      contacts: [{ id: 1, name: 'Ann' }], cis: [{ id: 'CI00001', name: 'web' }],
      schedule: { ...base, unit: 'week', weekdays: [2, 4] },
    }
    const f = toForm(saved)
    expect(f.group).toBe('')
    expect(f.month_day).toBeGreaterThan(0)
    expect(toBody(f)).toEqual({
      title: 'Patching', description: 'd', impact: 'team', degradation: 'minor', assignment_group_id: null, enabled: false,
      contact_ids: [1], ci_ids: ['CI00001'], schedule: saved.schedule,
    })
  })
})
