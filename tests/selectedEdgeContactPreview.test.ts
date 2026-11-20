import { expect, it } from 'vitest'
import type { NurbsBrep } from '../src/kernel/geometry/brep/core'
import { selectedContactRequest } from '../src/kernel/selectedEdgeContactPreview'

it('maps the same edge interval into oppositely parameterized source faces', () => {
  const surface = {
    degreeU: 1,
    degreeV: 1,
    knotsU: [-1, -1, 3, 3],
    knotsV: [0, 0, 1, 1],
    controlPoints: [
      [
        [0, 0, 0],
        [0, 1, 0],
      ],
      [
        [1, 0, 0],
        [1, 1, 0],
      ],
    ],
  }
  const model = {
    faces: [
      { surface, outer: 0, holes: [] },
      { surface, outer: 1, holes: [] },
    ],
    shells: [
      {
        closed: true,
        faces: [
          { face: 1, reversed: false },
          { face: 0, reversed: true },
        ],
      },
    ],
    loops: [false, true].map(reversed => ({
      coedges: [
        {
          edge: 0,
          reversed,
          pcurve: {
            degree: 1,
            weights: [1, 1],
            controlPoints: [
              [-1, 0],
              [3, 0],
            ],
          },
        },
      ],
    })),
    topologyIds: { edges: ['e:test'], shells: ['s:test'] },
  } as unknown as NurbsBrep
  const r = selectedContactRequest(model, 0, 1, 25, 50)
  expect(r.domains).toEqual([
    [0, 1, 0, 1],
    [1, 2, 0, 1],
  ])
  expect(r.keepUv).toBeUndefined()
  const trim = selectedContactRequest(model, 0, 1, 25, 50, true)
  expect(trim.domains).toEqual(r.domains)
  expect(trim.keepUv).toEqual([[0.5, 0.75], [1.5, 0.75]])
  expect(r.sides).toEqual([1, -1])
  expect(r.edgeId).toBe('e:test')
  expect(() => selectedContactRequest(model, 0, 1, 50, 25)).toThrow()
  expect(() => selectedContactRequest(model, 1, 1, 25, 50)).toThrow()
})
