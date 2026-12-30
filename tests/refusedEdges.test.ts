import { beforeAll, expect, it } from 'vitest'
import { toWorkerErrorInfo, validWorkerErrorEdges } from '../src/core/workerHandlerRuntime'
import { meshEdgesOf, refusedEdges } from '../src/features/directModeler/invalidSubshape'
import { presentKernelError } from '../src/i18n/kernelErrors'
import { emptyDirectDocument } from '../src/app/directModeling'
import { createBrepBox, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { decodeNurbsResult, GeometryKernelError, warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { solidBodyEdges } from '../src/kernel/solidBodyEdges'
import { solidTopology } from '../src/app/directSolidTools'

beforeAll(() => warmGeometryKernel())

const refusal = (edges?: number[]) => {
  try {
    decodeNurbsResult({ ok: false, error: { code: 'BREP_EXACT_FILLET_REFUSED', message: 'too large', edges } })
  } catch (error) {
    return error as GeometryKernelError
  }
  throw Error('expected a refusal')
}

it('carries the edges of a kernel refusal to the editor', () => {
  expect(toWorkerErrorInfo(refusal([3, 5]))).toEqual({
    name: 'GeometryKernelError',
    message: 'too large',
    code: 'BREP_EXACT_FILLET_REFUSED',
    edges: [3, 5],
  })
  // A refusal without edges: the key is left out and the whole selection is marked.
  expect(toWorkerErrorInfo(refusal())).not.toHaveProperty('edges')
  expect(refusedEdges(refusal(), [1, 3, 7])).toEqual([1, 3, 7])
  expect(refusedEdges(refusal([3, 5]), [1, 3, 7])).toEqual([3])
  expect(refusedEdges(refusal([5]), [1])).toEqual([1])
  for (const bad of [[], [-1], [0.5], ['1'], Array(65).fill(0)]) expect(validWorkerErrorEdges(bad)).toBe(false)
})

it('finds the mesh edge of a model edge by its ends, not by its number', () => {
  const brep = createBrepBox([0, 0, 0], [20, 30, 2])
  const { positions, indices } = tessellateNurbsBrep(brep, 2)
  const mesh = { positions, indices }
  const edges = solidBodyEdges({ id: 'b', name: 'b', brep, mesh })
  const topology = solidTopology(mesh)
  const all = edges.map(edge => edge.index)
  const mapped = meshEdgesOf(edges, all, topology, positions)
  expect([...mapped].sort((a, b) => a - b)).toEqual(all)
  expect(mapped).not.toEqual(all)
  const ends = (vertices: number[]) => vertices.map(v => Array.from(positions.slice(v * 3, v * 3 + 3)).join()).sort()
  for (const edge of edges) {
    const { a, b } = topology.edges[mapped[edge.index]!]!
    expect(ends([a, b])).toEqual(edge.points.map(point => point.join()).sort())
  }
  // A curved edge has no single mesh edge.
  expect(
    meshEdgesOf(
      [
        {
          index: 0,
          points: [
            [0, 0, 0],
            [1, 0, 0],
            [2, 0, 0],
          ],
        },
      ],
      [0],
      topology,
      positions,
    ),
  ).toEqual([])
})

it('keeps the kernel code of a refusal that passes through the Forma Solid module', async () => {
  const { createMainSolidWorkerHandler } = await import('../src/kernel/mainSolidWorkerRuntime')
  const brep = createBrepBox([0, 0, 0], [20, 30, 2])
  const { positions, indices } = tessellateNurbsBrep(brep, 2)
  const document = { ...emptyDirectDocument(), bodies: [{ id: 'b', name: 'b', brep, mesh: { positions, indices } }] }
  const answers: unknown[] = []
  const handle = createMainSolidWorkerHandler(message => answers.push(message))
  const options = { operation: 'chamfer', id: 'b', edges: [0], radius: 50, segments: 8, filletMode: 'constant' }
  await handle({ version: 1, id: 1, job: { kind: 'bodyEdit', document, options } })
  expect(answers).toHaveLength(1)
  expect(answers[0]).toMatchObject({
    ok: false,
    error: { name: 'GeometryKernelError', code: 'BREP_ANALYTIC_CHAMFER_REFUSED', edges: [0] },
  })
})

it.each([
  [{ operation: 'push', face: 0, distance: -5 }, 'DIRECT_PUSH_CONSUMES', 'материала не остаётся'],
  [{ operation: 'split', axis: 'x', distance: 50 }, 'DIRECT_SPLIT_MISSES', 'не пересекает тело'],
])('says what emptied the body: %o', async (edit, code, text) => {
  const { createMainSolidWorkerHandler } = await import('../src/kernel/mainSolidWorkerRuntime')
  const brep = createBrepBox([0, 0, 0], [20, 30, 2])
  const { positions, indices } = tessellateNurbsBrep(brep, 2)
  const document = { ...emptyDirectDocument(), bodies: [{ id: 'b', name: 'b', brep, mesh: { positions, indices } }] }
  const answers: { ok?: boolean; error?: { code?: string; field?: string; message: string } }[] = []
  const handle = createMainSolidWorkerHandler(message => answers.push(message as never))
  const options = { id: 'b', edges: [], openings: [], radius: 1, segments: 8, filletMode: 'constant', ...edit }
  await handle({ version: 1, id: 1, job: { kind: 'bodyEdit', document, options } })
  expect(answers[0]!.error).toMatchObject({ code, field: 'distance' })
  expect(presentKernelError(answers[0]!.error, 'ru').message).toContain(text)
})
