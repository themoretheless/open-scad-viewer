import { beforeAll, expect, it } from 'vitest'
import { createSSRApp, h, renderToString } from 'svet'
import BodyCheckPanel from '../src/components/BodyCheckPanel.svt'
import type { DirectDocument } from '../src/app/directModeling'
import { createBrepBox, type NurbsBrep } from '../src/kernel/geometry/brep'
import { checkBody, type BodyCheck } from '../src/kernel/geometry/brep/checkBody'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { mainSolidExpectation, mainSolidResult } from '../src/kernel/mainSolidProtocol'
import { applySolidBrepTool } from '../src/kernel/solidBrepTool'

beforeAll(async () => {
  await warmGeometryKernel()
}, 120_000)

/** A box whose top hangs through its floor: every edge still has two faces. */
function sagging(): NurbsBrep {
  const box = createBrepBox([0, 0, 0], [10, 8, 6])
  const top = box.faces.find(f => f.surface.controlPoints.flat().every(p => p[2] === 6))!
  const { surface } = top
  const [[a, b], [c, d]] = surface.controlPoints as [[number[], number[]], [number[], number[]]]
  const mid = (p: number[], q: number[]) => p.map((x, i) => (x + q[i]!) / 2)
  const center = mid(mid(a, b), mid(c, d))
  surface.controlPoints = [
    [a, mid(a, b), b],
    [mid(a, c), [center[0]!, center[1]!, 6 - 4 * 8], mid(b, d)],
    [c, mid(c, d), d],
  ]
  surface.degreeU = surface.degreeV = 2
  const knots = (own: readonly number[]) => [own[0]!, ...own, own.at(-1)!]
  surface.knotsU = knots(surface.knotsU)
  surface.knotsV = knots(surface.knotsV)
  surface.weights = surface.controlPoints.map(row => row.map(() => 1))
  return box
}

it('finds a top that hangs through the floor and lets a sound box pass', () => {
  expect(checkBody(createBrepBox([0, 0, 0], [10, 8, 6]))).toMatchObject({ meetings: [], undecided: [], audit: null })
  const found = checkBody(sagging()).meetings
  expect(found).toHaveLength(1)
  expect(found[0]!.how).toBe('through')
  expect(found[0]!.point[2]).toBeCloseTo(0, 5)
}, 120_000)

it('hands the answer to the editor', () => {
  const body = { id: 'b', name: 'b', brep: sagging(), mesh: { positions: [], indices: [] } }
  const source = { version: 1, sketches: [], bodies: [body] } as unknown as DirectDocument
  const options = { kind: 'check', id: 'b' } as const
  const result = applySolidBrepTool(source, options)
  const expected = mainSolidExpectation({ kind: 'brepTool', document: source, options })
  expect(mainSolidResult(expected, result)).toBe(true)
  if (result.kind !== 'check') throw Error('Expected the check')
  const broken = { ...result, check: { ...result.check, undecided: [[0]] } }
  expect(mainSolidResult(expected, broken)).toBe(false)
}, 120_000)

it('says in words what was found and what was not decided', async () => {
  const said = async (check: BodyCheck) =>
    (
      await renderToString(
        createSSRApp({ render: () => h(BodyCheckPanel, { check, chosen: 0, busy: false, ru: true }) }),
      )
    ).replace(/<[^>]*>/g, '')
  const sound: BodyCheck = { meetings: [], checkedPairs: 12, undecided: [], audit: null }
  expect(await said(sound)).toContain('Тело замкнуто')
  expect(await said({ ...sound, undecided: [[2, 4]] })).toContain('Не решено для пар граней: 3 / 5')
  expect(await said({ ...sound, audit: 'x' })).toContain('Это не замкнутое тело')
  const at = { faces: [0, 5], point: [1, 2.00049, 0], how: 'through' } as const
  const through = await said({ ...sound, meetings: [{ ...at, faces: [0, 5], point: [1, 2.00049, 0] }] })
  expect(through).toContain('Грани 1 / 6: проходят друг сквозь друга [1, 2, 0]')
})
