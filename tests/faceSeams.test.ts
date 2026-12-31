import { readFileSync } from 'node:fs'
import { beforeAll, expect, it } from 'vitest'
import { createRenderer, h } from 'svet'
import { shownSeams } from '../src/app/bodySeams'
import BodySeamsPanel from '../src/components/BodySeamsPanel.svt'
import type { DirectDocument } from '../src/app/directModeling'
import { importStepForWorkbench } from '../src/kernel/cadStepRouting'
import { faceSeams, type FaceSeam } from '../src/kernel/geometry/brep/faceSeams'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { mainSolidExpectation, mainSolidResult } from '../src/kernel/mainSolidProtocol'
import { applySolidBrepTool } from '../src/kernel/solidBrepTool'
import { SEAM_LIMITS } from '../src/kernel/surfaceShape'

beforeAll(async () => {
  await warmGeometryKernel()
}, 120_000)

/** The pairs M3 of docs/qualification/nurbs-brep-2026-12-13/references/models.py, written by OCCT. */
const read = (name: string) => {
  const text = readFileSync(new URL(`./fixtures/step-occt/M3-${name}.step`, import.meta.url), 'utf8')
  return importStepForWorkbench(text).bodies[0]!
}
/** Only the straight edge in the middle is common to both sheets. */
const middle = (name: string): FaceSeam => {
  const seams = faceSeams(read(name).brep!, 0.5)
  expect(seams).toHaveLength(1)
  return seams[0]!
}

it('tells a smooth seam, a gap, an angle and a step of the curvature apart', () => {
  expect(middle('smooth')).toMatchObject({ continuity: 'G2' })
  const gap = middle('gap')
  expect(gap.continuity).toBe('none')
  expect(gap.maxGapMm).toBeCloseTo(0.1, 6)
  const angle = middle('angle')
  expect(angle.continuity).toBe('G0')
  expect(angle.maxAngleDeg).toBeCloseTo(3, 6)
  const curvature = middle('curvature')
  expect(curvature.continuity).toBe('G1')
  expect(curvature.maxCurvatureStep).toBeCloseTo(1 / 60, 6)
}, 120_000)

it('hands the seams of a body to the editor and leaves sharp edges out', () => {
  const { brep } = read('angle')
  const document = {
    version: 1,
    sketches: [],
    bodies: [{ id: 'm3', name: 'M3', brep, mesh: { positions: [], indices: [] } }],
  }
  const source = document as unknown as DirectDocument
  const options = { kind: 'seams', id: 'm3', reachMm: 0.5, limits: { ...SEAM_LIMITS, maxAngleDeg: 5 } } as const
  const result = applySolidBrepTool(source, options)
  if (result.kind !== 'seams') throw Error('Expected the seams')
  expect(result.seams[0]!.continuity).toBe('G2')
  const expected = mainSolidExpectation({ kind: 'brepTool', document: source, options })
  expect(mainSolidResult(expected, result)).toBe(true)
  const sharp = faceSeams(brep!, 0.5)
  expect(shownSeams(sharp, 20)).toHaveLength(1)
  expect(shownSeams(sharp, 2)).toHaveLength(0)
}, 120_000)

interface Ui {
  text: string
  props: Record<string, unknown>
  children: Ui[]
}
it('counts the kinds of seams in words and asks with the limits', async () => {
  const node = (): Ui => ({ text: '', props: {}, children: [] })
  const write = (n: Ui, text: string) => {
    n.text = text
  }
  const { createApp } = createRenderer<Ui, Ui>({
    createElement: node,
    createComment: node,
    createText: text => ({ ...node(), text }),
    setText: write,
    setElementText: write,
    parentNode: () => null,
    nextSibling: () => null,
    insert: (n, parent) => {
      parent.children.push(n)
    },
    remove: () => {},
    patchProp: (n, key, _, value) => {
      n.props[key] = value
    },
  })
  const seam = (continuity: FaceSeam['continuity'], maxAngleDeg: number) => ({ continuity, maxAngleDeg }) as FaceSeam
  const asked: unknown[] = []
  const root = node()
  const seams = [seam('G2', 0), seam('G0', 3), seam('G0', 90)]
  createApp({
    render: () =>
      h(BodySeamsPanel, { seams, busy: false, ru: false, sharp: 20, onShow: (value: unknown) => asked.push(value) }),
  }).mount(root)
  const all = (n: Ui): Ui[] => [n, ...n.children.flatMap(all)]
  const texts = (kind: string) =>
    all(all(root).find(n => n.props['data-continuity'] === kind)!)
      .map(n => n.text)
      .join('')
  expect(texts('G0')).toContain('Crease (G0): 1 · largest 3°')
  expect(texts('G2')).toContain('Smooth (G2): 1')
  const show = all(root).find(n => 'data-seam-show' in n.props)!
  ;(show.props['onClick'] as () => void)()
  expect(asked).toEqual([{ reachMm: 0.5, limits: SEAM_LIMITS }])
})
