import { expect, it } from 'vitest'
import type { PhotoCamera, PhotoSurface } from '../src/app/photogrammetry/kernel'
import {
  camerasAround,
  photoPlacement,
  placedSurface,
  seenTriangles,
  unseenShare,
} from '../src/app/photogrammetry/placement'
import { photoExtent } from '../src/app/photogrammetry/size'
import type { PhotoSolidReport } from '../src/app/photogrammetry/solid'

type V3 = [number, number, number]
/** Box of 30 x 20 x 10 standing on a table, in axes of a camera that saw it from above and aside. */
const TRIANGLES = [
  0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7,
]
const corners: V3[] = [0, 10].flatMap(
  z =>
    [
      [0, 0, z],
      [20, 0, z],
      [20, 30, z],
      [0, 30, z],
    ] as V3[],
)
const turn = ([x, y, z]: V3): V3 => {
  const [a, b] = [0.4, 2.1]
  const [u, v] = [x * Math.cos(a) - y * Math.sin(a), x * Math.sin(a) + y * Math.cos(a)]
  return [u + 7, v * Math.cos(b) - z * Math.sin(b) - 3, v * Math.sin(b) + z * Math.cos(b) + 40]
}
const origin = turn([0, 0, 0])
const normal = turn([0, 0, 1]).map((value, k) => value - origin[k]!)
const base = { normal, offset: normal.reduce((sum, value, k) => sum + value * origin[k]!, 0) }
const body = () =>
  ({
    positions: Float64Array.from(corners.flatMap(turn)),
    triangles: Uint32Array.from(TRIANGLES),
    colors: new Uint8Array(24),
  }) satisfies PhotoSurface

it('puts a body on the table with its longest side along X', () => {
  const placement = photoPlacement(body().positions, base)
  expect(placement.onTable).toBe(true)
  ;[30, 20, 10].forEach((side, k) => expect(placement.size[k]).toBeCloseTo(side, 9))
  const placed = placedSurface({ ...body(), documentSurface: body() }, placement)
  for (const surface of [placed, placed.documentSurface!]) {
    for (let k = 0; k < 3; k++) {
      const values = [...surface.positions].filter((_, i) => i % 3 === k)
      expect(Math.min(...values)).toBe(0)
      expect(Math.max(...values)).toBeCloseTo([30, 20, 10][k]!, 9)
    }
  }
  // The order of the corners still points out of the body.
  let volume = 0
  const p = placed.positions
  for (let i = 0; i < 36; i += 3) {
    const [a, b, c] = TRIANGLES.slice(i, i + 3).map(v => [...p.slice(v * 3, v * 3 + 3)] as V3) as [V3, V3, V3]
    volume +=
      a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
  }
  expect(volume / 6).toBeCloseTo(6000, 6)
  const back = placement.back(placement.place([1, 2, 3]))
  ;[1, 2, 3].forEach((value, k) => expect(back[k]).toBeCloseTo(value, 9))
})

it('only moves a body without a table', () => {
  const { positions } = body()
  const placement = photoPlacement(positions)
  expect(placement.onTable).toBe(false)
  const extent = photoExtent(positions)
  extent.forEach((side, k) => expect(placement.size[k]).toBeCloseTo(side, 9))
  const [a, b] = [placement.place([1, 2, 3]), placement.place([2, 4, 6])]
  ;[1, 2, 3].forEach((value, k) => expect(b[k]! - a[k]!).toBeCloseTo(value, 9))
  expect(photoPlacement([]).size).toEqual([0, 0, 0])
})

it('leaves the underside out of the share that the photos missed', () => {
  const report = { base, spacing: 0.5, filledShare: 0.9 } as PhotoSolidReport
  const solid = { ...body(), filled: Uint8Array.from([1, 1, 0, 0, 0, 0, 0, 0]), report }
  // Everything that touches the two low corners: one side and a half of each of its neighbours.
  const walls = 2 * (20 * 10 + 30 * 10) + 600
  const share = unseenShare(solid)
  expect(share).toBeGreaterThan(200 / walls)
  expect(share).toBeLessThan((200 + 600) / walls)
  expect(unseenShare({ ...solid, filled: new Uint8Array(8) })).toBe(0)
  expect(unseenShare({ ...solid, report: { ...report, base: null } })).toBe(0.9)
  const seen = seenTriangles(solid)
  expect(seen.length % 3).toBe(0)
  expect(seen.length).toBeGreaterThan(0)
  expect([...seen].every(corner => corner > 1)).toBe(true)
})

it('knows whether the cameras stand all round', () => {
  const placement = photoPlacement(body().positions, base)
  const camera = (angle: number) => {
    const center = placement.back([15 + 60 * Math.cos(angle), 10 + 60 * Math.sin(angle), 30])
    return {
      rotation: [
        [1, 0, 0],
        [0, 1, 0],
        [0, 0, 1],
      ],
      translation: center.map(value => -value),
    } as unknown as PhotoCamera
  }
  const ring = [0, 1, 2, 3, 4, 5, 6, 7].map(i => camera((i * Math.PI) / 4))
  expect(camerasAround(ring, placement)).toBe(true)
  expect(camerasAround(ring.slice(0, 6), placement)).toBe(false)
  expect(camerasAround([], placement)).toBe(false)
  expect(camerasAround(ring, photoPlacement(body().positions))).toBe(false)
})
