import { beforeAll, describe, expect, it } from 'vitest'
import { createDrawingSheets } from '../src/app/drawingSheets'
import {
  createBrepCylinder,
  createBrepSphere,
  createBrepTorus,
  tessellateNurbsBrep,
  transformNurbsBrep,
  type NurbsBrep,
} from '../src/kernel/geometry/brep'
import { callGeometryRust, warmGeometryKernel } from '../src/kernel/geometry/kernel'

const body = (brep: NurbsBrep) => {
  const { positions, indices } = tessellateNurbsBrep(brep, 8)
  return { id: 'body', name: 'Body', brep, mesh: { positions, indices } }
}
/** Spun about its own axis and then tilted, so no seam falls on an outline. */
const turned = (model: NurbsBrep, a = 0.5) => {
  const b = 0.3
  const [ca, sa, cb, sb] = [Math.cos(a), Math.sin(a), Math.cos(b), Math.sin(b)]
  return transformNurbsBrep(model, [
    [ca * cb, -ca * sb, sa, 0],
    [sb, cb, 0, 0],
    [-sa * cb, sa * sb, ca, 0],
    [0, 0, 0, 1],
  ])
}
const projected = (model: NurbsBrep, view: string) =>
  callGeometryRust<{
    paths: { d: string; hidden: boolean; outline?: boolean }[]
    bounds: [number, number, number, number]
    approximate: boolean
  }>('cad_drawing_project', { bodies: [body(model)], view, hidden: 'dash', occlusion: 'brep', dimensions: [] })

describe('outlines of curved bodies on a drawing', () => {
  beforeAll(async () => {
    await warmGeometryKernel()
  })

  it('draws both sides of a tilted cylinder as exact lines', () => {
    for (const view of ['top', 'front', 'right']) {
      const drawing = projected(turned(createBrepCylinder(5, 30)), view)
      const sides = drawing.paths.filter(path => path.outline && !path.hidden)
      expect(sides.length, view).toBeGreaterThanOrEqual(2)
      expect(drawing.approximate, view).toBe(false)
    }
  })

  it('bounds a ball by its outline', () => {
    const { bounds, approximate } = projected(turned(createBrepSphere(4)), 'top')
    expect(bounds[2] - bounds[0]).toBeCloseTo(8, 6)
    expect(bounds[3] - bounds[1]).toBeCloseTo(8, 6)
    expect(approximate).toBe(false)
  })

  it('says that the outline of a tilted ring is fitted', () => {
    const drawing = projected(turned(createBrepTorus(10, 3), 1.1), 'top')
    expect(drawing.approximate).toBe(true)
    expect(drawing.paths.some(path => path.outline && path.hidden)).toBe(true)
  })

  it('puts the outlines on the sheet', () => {
    const [sheet] = createDrawingSheets([body(turned(createBrepCylinder(5, 30)))] as never, {
      template: 'A4',
      scale: 1,
      fit: true,
      title: 'Pin',
      author: '',
      perBody: false,
      occlusion: 'brep',
    })
    expect(sheet!.svg).toMatch(/Точные кривые|Retained B-rep curves/)
  })
})
