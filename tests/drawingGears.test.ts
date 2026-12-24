import { readFileSync } from 'node:fs'
import { beforeAll, describe, expect, it } from 'vitest'
import { tessellateNurbsBrep, type NurbsBrep } from '../src/kernel/geometry/brep'
import { callGeometryRust } from '../src/kernel/geometry/kernel'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { buildTextNurbsScene } from '../src/language/rushFrontendScene'

interface Drawing {
  paths: { d: string; hidden: boolean; outline?: boolean }[]
  bounds: [number, number, number, number]
}
/** A spur gear with 32 teeth: its flanks are curves of degree five, for which SVG has no command. */
let brep: NurbsBrep
let mesh: { positions: number[]; indices: number[] }
const draw = (view: string, occlusion: string, hidden: string) =>
  callGeometryRust<Drawing>('cad_drawing_project', {
    bodies: [{ id: 'gear', name: 'Gear', brep, mesh }],
    view,
    hidden,
    occlusion,
    dimensions: [],
  })

describe('a gear on a drawing', () => {
  beforeAll(async () => {
    const source = readFileSync('examples/rush/gear-span-inspection.r', 'utf8')
    const scene = await buildTextNurbsScene(compileRushFrontend(source).document)
    brep = JSON.parse(scene.meshes[0]!.nativeGeometry!.geometryJson).geometry
    const { positions, indices } = tessellateNurbsBrep(brep, 8)
    mesh = { positions: [...positions], indices: [...indices] }
  })

  it.each([
    ['top', 'mesh'],
    ['front', 'mesh'],
    ['right', 'mesh'],
    ['top', 'brep'],
    ['front', 'brep'],
    ['right', 'brep'],
  ])('is drawn from the %s with lines hidden by its %s', (view, occlusion) => {
    const shown = draw(view, occlusion, 'show')
    const dashed = draw(view, occlusion, 'dash')
    const hiding = draw(view, occlusion, 'hide')
    expect(shown.paths.every(path => !path.hidden)).toBe(true)
    expect(hiding.paths.length).toBe(dashed.paths.filter(path => !path.hidden).length)
    expect(dashed.bounds).toEqual(shown.bounds)
    expect(shown.paths.length).toBeLessThan(6000)
  })

  it('keeps every flank a curve and hides nothing of a plain gear seen from its end', () => {
    const { paths, bounds } = draw('top', 'brep', 'dash')
    expect(paths.filter(path => path.hidden)).toEqual([])
    expect(paths.filter(path => path.d.includes('C')).length).toBeGreaterThan(128)
    expect(bounds[2] - bounds[0]).toBeCloseTo(bounds[3] - bounds[1], 3)
  })

  it('hides the far side of the teeth when seen from the side', () => {
    const { paths } = draw('front', 'brep', 'dash')
    expect(paths.some(path => path.hidden)).toBe(true)
    expect(paths.some(path => !path.hidden)).toBe(true)
  })
})
