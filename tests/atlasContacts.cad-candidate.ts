import { beforeAll, it, expect } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { quadraticContacts } from '../src/kernel/geometry/quadraticContacts'
import { extractNurbsBezier } from '../src/kernel/geometry/nurbsBezier'
import { evaluateNurbsDerivatives } from '../src/kernel/geometry/nurbsDerivatives'
import { exportStepSplines, importStepSplines } from '../src/kernel/cadStepSplines'
beforeAll(warmGeometryKernel)

it('keeps isolated knot contacts and Bézier batch indices consistent across WASM, STEP and sided evaluations', () => {
  const u = [1, -3, 9],
    v = [2, 1, 0, 1, 3]
  const surface = {
    degreeU: 2,
    degreeV: 2,
    knotsU: [-1, -1, -1, 3, 3, 3],
    knotsV: [0, 0, 0, 4, 4, 8, 8, 8],
    controlPoints: u.map((x, i) => v.map((y, j) => [i / 2, j / 4, x + y])),
    weights: u.map(() => v.map(() => 1)),
  }
  const request = { surface, plane: { normal: [0, 0, 1] as [number, number, number], offset: 0 } }
  const report = quadraticContacts(request)
  expect(report).toMatchObject({ status: 'resolved', branches: [], points: [{ first: [0, 4], multiplicity: 1 }] })
  const query = { kind: 'surface' as const, surface }
  const first = extractNurbsBezier(query, 0, 1)
  expect(first.next).toBe(1)
  expect(first.shape).toEqual([1, 2])
  const second = extractNurbsBezier(query, first.next!)
  expect(second.next).toBeNull()
  expect(second.v).toMatchObject([{ span: [4, 8], first: 2, index: 1 }])
  const jets = [first, second].map(page => {
    const file = exportStepSplines(page.geometry)
    expect(importStepSplines(file.text).geometry).toEqual(page.geometry)
    return evaluateNurbsDerivatives({
      kind: 'surface',
      surface: page.geometry.surfaces[0]!,
      order: 1,
      samples: [{ u: 0, v: 4 }],
    }).values[0]![0]!
  })
  expect(jets[0]![0]).toEqual(jets[1]![0])
  expect(jets[0]![1]![2]).toBe(-0.5)
  expect(jets[1]![1]![2]).toBe(0.5)
  expect(() => extractNurbsBezier(query, 2)).toThrow()
})
