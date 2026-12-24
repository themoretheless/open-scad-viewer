import { describe, expect, it } from 'vitest'
import { pixelsPerUnit, selectSceneLods, type ViewerLodCamera } from '../src/render/viewerLod'

const camera = (overrides: Partial<ViewerLodCamera> = {}): ViewerLodCamera => ({
  eye: [0, 0, 10],
  distance: 10,
  eyeDistance: 10,
  fovY: Math.PI / 2,
  projection: 'perspective',
  viewportHeightPx: 1000,
  ...overrides,
})

describe('viewer LOD screen scale', () => {
  it('matches the projection at the orbit target', () => {
    // halfHeight = 10 * tan(45deg) = 10, so 1000 px span 20 units at the target.
    expect(pixelsPerUnit(camera(), [0, 0, 0], 0)).toBeCloseTo(50, 12)
  })

  it('grows toward the eye and uses the nearest sphere point', () => {
    expect(pixelsPerUnit(camera(), [0, 0, 5], 0)).toBeCloseTo(100, 12)
    expect(pixelsPerUnit(camera(), [0, 0, 0], 5)).toBeCloseTo(100, 12)
  })

  it('is depth independent in orthographic projection', () => {
    const ortho = camera({ projection: 'orthographic' })
    expect(pixelsPerUnit(ortho, [0, 0, 0], 0)).toBeCloseTo(50, 12)
    expect(pixelsPerUnit(ortho, [0, 0, -100], 3)).toBeCloseTo(50, 12)
  })

  it('stays finite when the eye is inside the bounding sphere', () => {
    const scale = pixelsPerUnit(camera(), [0, 0, 9], 5)
    expect(Number.isFinite(scale)).toBe(true)
    expect(scale).toBeGreaterThan(1000)
  })

  it('refuses invalid inputs', () => {
    expect(() => pixelsPerUnit(camera({ viewportHeightPx: 0 }), [0, 0, 0], 1)).toThrow(RangeError)
    expect(() => pixelsPerUnit(camera(), [0, 0, 0], Number.NaN)).toThrow(RangeError)
  })
})

describe('native viewer LOD selection', () => {
  const levels = [
    { triangleCount: 100, errorUpper: 0.4 },
    { triangleCount: 400, errorUpper: 0.1 },
    { triangleCount: 1600, errorUpper: 0.025 },
  ]
  const policy = { pixelBudget: 1, triangleBudget: 100_000, hysteresis: 1.5 }
  const select = (...items: [current: number | null, pixelsPerUnit: number, levels?: typeof levels][]) =>
    selectSceneLods(
      items.map(([current, pixelsPerUnit, own = levels]) => ({ levels: own, current, pixelsPerUnit })),
      policy,
    )

  it('selects through the installed kernel and holds inside the hysteresis band', () => {
    expect(select([null, 20], [1, 12], [2, 0.5])).toEqual([2, 1, 1])
    expect(select()).toEqual([])
  })

  it('takes the finest level when the view is too close for any', () => {
    expect(select([null, 1000], [0, 1000], [2, 1000])).toEqual([2, 2, 2])
  })

  it('refuses a single level without spoiling its neighbours', () => {
    expect(select([null, 20, levels.slice(0, 1)], [null, 20])).toEqual([null, 2])
  })
})
