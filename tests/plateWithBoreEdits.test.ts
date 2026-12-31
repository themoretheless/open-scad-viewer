import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { DirectHistory, emptyDirectDocument } from '../src/app/directModeling'
import {
  analyzeNurbsBrep,
  booleanNurbsBrep,
  createBrepBox,
  createBrepCylinder,
  displayImportedBrep,
  editBrepDirect,
  inspectNurbsBrep,
  transformNurbsBrep,
  type NurbsBrep,
} from '../src/kernel/geometry/brep'
import { importStepForWorkbench } from '../src/kernel/cadStepRouting'
import { exportDirectStepV3, importDirectStepV3 } from '../src/kernel/cadNurbsStep'

/** The reference part M1: a plate of 80 x 50 x 12 mm with a bore of 10 mm at X = 20, Y = 25. */
const STOCK = 48000
const cylinder = (radius: number, x: number, y: number) =>
  transformNurbsBrep(createBrepCylinder(radius, 32), [
    [1, 0, 0, x],
    [0, 1, 0, y],
    [0, 0, 1, -10],
    [0, 0, 0, 1],
  ])
const plate = () => booleanNurbsBrep(createBrepBox([0, 0, 0], [80, 50, 12]), cylinder(5, 20, 25), 'difference')
const volume = (model: NurbsBrep) => {
  expect(inspectNurbsBrep(model)).toMatchObject({ topologyValid: true })
  return analyzeNurbsBrep(model).signedVolumeMm3
}
const wall = (model: NurbsBrep) => {
  const curved = model.faces.flatMap((f, i) => (f.surface.weights.flat().some(w => w !== 1) ? [i] : []))
  expect(curved.length).toBeGreaterThan(0)
  return curved[0]!
}
const move = (model: NurbsBrep, by: [number, number, number]) =>
  editBrepDirect(model, { kind: 'move', face: wall(model), vectorMm: by, scope: 'plane' }).model
const again = (model: NurbsBrep) => importDirectStepV3(exportDirectStepV3(model).text).model

it('moves a bore by five millimetres and keeps its size', () => {
  const source = plate(),
    before = JSON.stringify(source)
  for (const part of [source, again(source)]) {
    const moved = move(part, [5, 0, 0]),
      bore = 300 * Math.PI
    expect(volume(moved)).toBeCloseTo(STOCK - bore, 5)
    const centre = analyzeNurbsBrep(moved).centroid
    expect(centre[0]).toBeCloseTo((STOCK * 40 - bore * 25) / (STOCK - bore), 6)
    expect(centre[1]).toBeCloseTo(25, 6)
    expect(centre[2]).toBeCloseTo(6, 6)
  }
  expect(JSON.stringify(source)).toBe(before)
})

it('does not let a moved bore leave the plate or run into another bore', () => {
  const source = plate(),
    before = JSON.stringify(source)
  // Over the edge, touching it, and outside.
  for (const x of [-17, -15, -40]) expect(() => move(source, [x, 0, 0]), String(x)).toThrow()
  const two = booleanNurbsBrep(source, cylinder(4, 40, 25), 'difference')
  for (const x of [13, 20]) expect(() => move(two, [x, 0, 0]), String(x)).toThrow()
  expect(volume(move(two, [10, 0, 0]))).toBeCloseTo(STOCK - 12 * 41 * Math.PI, 4)
  expect(JSON.stringify(source)).toBe(before)
})

it('moves a slanted bore and keeps its material', () => {
  const model = importStepForWorkbench(readFileSync('crates/cad-step/tests/fixtures/inclined-bore-ap242.step', 'utf8'))
    .bodies[0]!.brep!
  const whole = volume(model)
  for (const by of [
    [2, 0, 0],
    [0, -2, 0],
  ] as [number, number, number][])
    expect(volume(move(model, by))).toBeCloseTo(whole, 4)
})

it('cuts a part again, across its bore and beside it, in any order and after a file', () => {
  const across = createBrepBox([-1, 23, -1], [20, 27, 13]),
    beside = createBrepBox([26, 10, -1], [36, 40, 13]),
    // Would leave a wall that is as thin as a line.
    touching = createBrepBox([25, 10, -1], [35, 40, 13])
  // The slot reaches the bore's axis: a strip of the circle is gone already.
  const strip = 2 * Math.sqrt(21) + 25 * Math.asin(2 / 5)
  const slot = 12 * (20 * 4 - strip)
  const bore = 300 * Math.PI
  const cut = (model: NurbsBrep, tool: NurbsBrep) => booleanNurbsBrep(model, tool, 'difference')
  for (const part of [plate(), again(plate())]) {
    expect(volume(cut(part, across))).toBeCloseTo(STOCK - bore - slot, 4)
    expect(volume(again(cut(part, across)))).toBeCloseTo(STOCK - bore - slot, 4)
    expect(() => cut(part, touching)).toThrow(/hold together along a/)
    const both = [cut(cut(part, across), beside), cut(cut(part, beside), across)]
    for (const model of both) expect(volume(model)).toBeCloseTo(STOCK - bore - slot - 3600, 4)
  }
  const history = new DirectHistory({
    ...emptyDirectDocument(),
    bodies: [{ id: 'plate', name: 'Plate', brep: plate(), mesh: displayImportedBrep(plate()) }],
  })
  const states = [JSON.stringify(history.document)]
  for (const tool of [across, beside]) {
    const next = history.document,
      brep = cut(next.bodies[0]!.brep!, tool)
    next.bodies[0] = { ...next.bodies[0]!, brep, mesh: displayImportedBrep(brep) }
    history.commit(next)
    states.push(JSON.stringify(history.document))
  }
  for (const state of [states[1], states[0]]) expect(JSON.stringify(history.undo())).toBe(state)
  for (const state of [states[1], states[2]]) expect(JSON.stringify(history.redo())).toBe(state)
}, 120000)

it('cuts and drills an imported part', () => {
  const model = importStepForWorkbench(readFileSync('crates/cad-step/tests/fixtures/nist-ctc-01-ap242-e1.stp', 'utf8'))
    .bodies[0]!.brep!
  const whole = volume(model)
  const ends = [0, 1, 2].map(k => {
    const along = model.vertices.map(v => v.point[k]!)
    return [Math.min(...along), Math.max(...along)] as const
  })
  const corner = createBrepBox(
    ends.map(([a, b]) => a - (b - a) * 0.1) as [number, number, number],
    ends.map(([a, b]) => a + (b - a) * 0.41) as [number, number, number],
  )
  const removed = volume(booleanNurbsBrep(model, corner, 'intersection'))
  const first = booleanNurbsBrep(model, corner, 'difference')
  expect(removed).toBeGreaterThan(0)
  expect((volume(first) + removed) / whole).toBeCloseTo(1, 7)
}, 300000)
