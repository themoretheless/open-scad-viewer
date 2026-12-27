import { beforeAll, expect, it } from 'vitest'
import { sectionSvg, snapToOutline, summarizeSection } from '../src/app/sectionOutline'
import type { MeshData } from '../src/core/mesh'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { sectionScene, silhouetteScene, type SceneSection, type SectionSource } from '../src/kernel/sceneSection'
import { mainSolidExpectation, mainSolidResult, type MainSolidResponse } from '../src/kernel/mainSolidProtocol'
import { createMainSolidWorkerHandler } from '../src/kernel/mainSolidWorkerRuntime'

beforeAll(() => warmGeometryKernel())

/** A box as the renderer keeps it: every face has its own four corners. */
function box(
  min: number[],
  max: number[],
  transform = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
): SectionSource {
  const vertices: number[] = []
  const indices: number[] = []
  for (let axis = 0; axis < 3; axis++)
    for (const side of [0, 1]) {
      const [u, v] = [(axis + 1) % 3, (axis + 2) % 3]
      const base = vertices.length / 6
      for (const [a, b] of [
        [0, 0],
        [1, 0],
        [1, 1],
        [0, 1],
      ]) {
        const p = [0, 0, 0]
        p[axis] = side ? max[axis]! : min[axis]!
        p[u] = a ? max[u]! : min[u]!
        p[v] = b ? max[v]! : min[v]!
        const normal = [0, 0, 0]
        normal[axis] = side ? 1 : -1
        vertices.push(...p, ...normal)
      }
      const quad = side ? [0, 1, 2, 0, 2, 3] : [0, 2, 1, 0, 3, 2]
      indices.push(...quad.map(i => base + i))
    }
  return {
    vertices: new Float32Array(vertices),
    indices: new Uint32Array(indices),
    transform: new Float32Array(transform),
  } as Pick<MeshData, 'vertices' | 'indices' | 'transform'>
}

it('outlines placed bodies in the plane and leaves out what is not a solid', () => {
  const moved = box([0, 0, 0], [2, 3, 4], [1, 0, 0, 10, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])
  const sheet = box([0, 0, 0], [1, 1, 1])
  const section = sectionScene(
    [box([0, 0, 0], [2, 3, 4]), moved, { ...sheet, indices: sheet.indices.slice(6) }],
    'z',
    0.5,
  )
  expect(section.bodies.map(body => body && [body.areaMm2, body.perimeterMm])).toEqual([[6, 10], [6, 10], null])
  const summary = summarizeSection(section)
  expect(summary).toMatchObject({ areaMm2: 12, perimeterMm: 20, outlines: 2, holes: 0, open: 1, size: [12, 3] })
  expect(sectionScene([moved], 'x', 11).bodies[0]).toMatchObject({ areaMm2: 12 })
  expect(summarizeSection(sectionScene([moved], 'x', 5))).toMatchObject({ outlines: 0, open: 0, path: '' })
})

it('writes the drawing to scale with the second axis up', () => {
  const section = sectionScene([box([1, 2, 0], [5, 4, 9])], 'z', 3)
  const svg = sectionSvg(section)
  const [, left, top, width, height] = svg.match(/viewBox="(\S+) (\S+) (\S+) (\S+)"/)!.map(Number)
  expect(svg).toContain(`width="${width}mm" height="${height}mm"`)
  expect(left).toBeLessThan(1)
  expect(top).toBeLessThan(-4)
  const points = [...svg.match(/ d="M([^"]*)Z"/)![1]!.matchAll(/(-?[\d.]+) (-?[\d.]+)/g)].map(m => [+m[1]!, +m[2]!])
  // The side faces are two triangles each, so an outline also has points inside its straight sides.
  const drawn = points.map(p => p.join())
  for (const corner of ['1,-2', '5,-2', '5,-4', '1,-4']) expect(drawn).toContain(corner)
  for (const [x, y] of points) expect(x === 1 || x === 5 || y === -2 || y === -4).toBe(true)
})

it('passes through the worker and rejects a result of another size', async () => {
  const job = { kind: 'sceneSection' as const, meshes: [box([0, 0, 0], [2, 3, 4])], axis: 'y' as const, at: 1 }
  const replies: MainSolidResponse[] = []
  await createMainSolidWorkerHandler(message => replies.push(message as MainSolidResponse))({ version: 1, id: 1, job })
  const reply = replies.find(message => 'ok' in message)!
  if (!reply.ok) throw new Error('The section failed')
  const result = reply.result as SceneSection
  expect(result.bodies[0]!.areaMm2).toBeCloseTo(8, 9)
  expect(mainSolidResult(mainSolidExpectation(job), result)).toBe(true)
  expect(mainSolidResult(mainSolidExpectation({ ...job, meshes: [] }), result)).toBe(false)
})

it('draws the silhouette along each axis in the same coordinates as the section', () => {
  const body = box([1, 2, 3], [5, 9, 20])
  for (const axis of ['x', 'y', 'z'] as const) {
    const section = summarizeSection(sectionScene([body], axis, 4))
    const silhouette = summarizeSection(silhouetteScene([body], axis))
    expect(silhouette.viewBox).toBe(section.viewBox)
    expect(silhouette.areaMm2).toBeCloseTo(section.areaMm2, 9)
    expect(silhouette.perimeterMm).toBeCloseTo(section.perimeterMm, 9)
    expect(silhouette).toMatchObject({ outlines: 1, holes: 0, open: 0 })
  }
})

it('snaps to the corners and sides of an outline, not to the points of the mesh between them', () => {
  const section = sectionScene([box([0, 0, 0], [12, 6, 9])], 'z', 3)
  expect(section.bodies[0]!.outlines[0]!.points.length).toBeGreaterThan(4)
  expect(snapToOutline(section, [11.8, 6.1], 0.5)).toMatchObject({ kind: 'corner', point: [12, 6] })
  for (const [x, y] of section.bodies[0]!.outlines[0]!.points)
    if (x > 0 && x < 12) expect(snapToOutline(section, [x, y], 0.5)).toEqual({ kind: 'side', point: [x, y] })
  expect(snapToOutline(section, [5, -0.3], 0.5)).toEqual({ kind: 'side', point: [5, 0] })
  expect(snapToOutline(section, [5, 3], 0.5)).toBeNull()
})
