import { expect, it } from 'vitest'
import { formatEnclosure } from '../src/app/provenInterval'

it('prints a value and error that enclose the whole proven interval', () => {
  expect(formatEnclosure({ lower: 14642822.662683899, upper: 14642824.380646478 })).toBe('14642823.52 ± 0.87')
  expect(formatEnclosure({ lower: 5, upper: 5 })).toBe('5.000000000')
  for (let i = 1; i < 400; i++) {
    const lower = Math.sin(i) * 10 ** (i % 9),
      upper = lower + Math.abs(Math.cos(i * 7)) * 10 ** ((i % 13) - 8)
    const [value, error] = formatEnclosure({ lower, upper }).split(' ± ').map(Number)
    const slack = Math.abs(lower) * 1e-15
    expect(value! - (error ?? 0)).toBeLessThanOrEqual(lower + slack)
    expect(value! + (error ?? 0)).toBeGreaterThanOrEqual(upper - slack)
  }
})
