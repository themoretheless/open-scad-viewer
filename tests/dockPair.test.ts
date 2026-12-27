import { describe, expect, it } from 'vitest'
import { dockArrangement } from '../src/app/dockPair'

describe('Scene and Inspect in one panel', () => {
  it('stand side by side where the model keeps its room, else one above the other', () => {
    expect(dockArrangement(true, 'scene', 1440, 820)).toBe('columns')
    expect(dockArrangement(true, 'inspect', 1160, 820)).toBe('columns')
    // The open code editor takes its part of the window.
    expect(dockArrangement(true, 'scene', 1000, 820)).toBe('rows')
    expect(dockArrangement(true, 'inspect', 375, 700)).toBe('rows')
  })

  it('take turns when they were not asked for together, or do not fit', () => {
    expect(dockArrangement(false, 'scene', 1440, 820)).toBe('single')
    expect(dockArrangement(true, 'scene', 800, 360)).toBe('single')
    for (const tab of ['parameters', 'svg', 'photo', 'perf'] as const)
      expect(dockArrangement(true, tab, 1440, 820)).toBe('single')
  })
})
