import { expect, it } from 'vitest'
import { readFile } from 'node:fs/promises'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { compileRushGraph } from '../src/language/rushGraph'
import { HeadlessGeometryService } from '../src/mcp/geometryService'
import { parseOpenSCAD } from '../src/language/openscadParser'
const source = `// @rush/1
param radius = 20mm range 1mm..50mm
param height = 10mm range 1mm..30mm
expand = x => x + 1mm
body = circle(expand(radius)).extrude(height)
show body
`
it.each(['[2mm, 3mm, 4mm]', 'x: 2mm, z: 4mm', 'vector: [2, 3, 4]'])(
  'moves geometry with the same relative displacement as translate: %s',
  args => {
    const source = `// @rush/1\nshow box([1,2,3]).move(${args})`
    expect(compileRushFrontend(source).source).toBe(compileRushFrontend(source.replace('.move(', '.translate(')).source)
  },
)
it('lowers parameters, units, closures and pipelines and preserves slider spans', () => {
  const c = compileRushFrontend(source)
  expect(c.document.parameters[0]).toMatchObject({ id: 'radius', value: 20, unit: 'mm', min: 1, max: 50 })
  const p = c.customizer[0]!
  expect(source.slice(p.valueStart, p.valueEnd)).toBe('20')
  expect(source.slice(p.valueEnd, p.valueEnd + 2)).toBe('mm')
  expect(c.source).toContain('21')
})
it('builds compact source through the real parser', async () => {
  const built = await parseOpenSCAD('// @rush/1\nbody = box([2mm,3mm,4mm])\nshow body')
  expect(built.meshes.length).toBe(1)
  expect(built.meshes[0]!.provenance.every(p => p.source === null)).toBe(true)
})
it('expands repeat with lexical index and short functions', () => {
  const c = compileRushFrontend(
    '// @rush/1\nstep = x => x * 3mm\nparts = repeat(18, i => sphere(1mm).translate([step(i),0,0]))\nshow parts',
  )
  expect(c.document.nodes.some(n => n.op === 'map')).toBe(true)
})
it.each([
  'param x = 2mm range 3mm..4mm\na = sphere(x)',
  'a = unknown(2)',
  'a = sphere(1mm).box([1,2,3])',
  'a = sphere(1mm)\na = sphere(2mm)',
  'a = sphere(1mm); @',
])('rejects invalid source: %s', body => {
  expect(() => compileRushFrontend('// @rush/1\n' + body)).toThrow()
})
it('builds the documented ring pattern with parameter editing', async () => {
  const { readFileSync } = await import('node:fs')
  const text = readFileSync('examples/rush-frontend/ring-pattern.r', 'utf8')
  const compiled = compileRushFrontend(text)
  const p = compiled.customizer.find(p => p.name === 'height')!
  const edited = text.slice(0, p.valueStart) + '10' + text.slice(p.valueEnd)
  expect(compileRushFrontend(edited).document.parameters.find(p => p.id === 'height')!.value).toBe(10)
  expect((await parseOpenSCAD(text)).meshes).toHaveLength(1)
})
it('makes direct repeat-count parameters integer sliders', () => {
  const c = compileRushFrontend(
    '// @rush/1\nparam count = 3 range 1..10\nbody = repeat(count, i => sphere(1).translate([i*3,0,0]))',
  )
  expect(c.customizer[0]!.step).toBe(1)
  expect(c.document.parameters[0]!.integer).toBe(true)
})

it('accepts rect as the rectangle primitive', () => {
  const source = '// @rush/1\nshow rect([12,8]).move([2,3,0]).extrude(4)'
  expect(compileRushFrontend(source).source).toBe(compileRushFrontend(source.replace('rect(', 'rectangle(')).source)
})

it('preserves explicit authored cap correction mode from Rush', async () => {
  const { readFileSync } = await import('node:fs')
  const source = readFileSync('examples/rush/miter-periodic-moving-axis-guide-affine-hollow-authored-caps.r', 'utf8')
  const node = compileRushFrontend(source).document.nodes.find(n => n.op === 'brep_progressive_miter_sweep')!
  expect(node).toHaveProperty('cap_correction_authored_frame', true)
  expect(node).toHaveProperty('cap_correction_tolerance', 1e-9)
  expect(
    compileRushFrontend(
      source.replace('cap_correction_authored_frame: true', 'cap_correction_authored_frame: false'),
    ).document.nodes.find(n => n.op === 'brep_progressive_miter_sweep'),
  ).toHaveProperty('cap_correction_authored_frame', false)
  expect(() =>
    compileRushFrontend(source.replace('cap_correction_authored_frame: true', 'cap_correction_authored_frame: 2')),
  ).toThrow('expects true or false')
})

it('cuts the corners of an offset profile', async () => {
  const area = async (offset: string) => {
    const source = `// @rush/1\nshow rectangle([10mm, 10mm]).${offset}.extrude(1mm)`
    const { document } = compileRushFrontend(source)
    const built = await new HeadlessGeometryService().compile(compileRushGraph(document).source)
    return built.analysis.volume
  }
  const sharp = await area('offset(delta: 1mm)')
  const cut = await area('offset(delta: 1mm, chamfer: true)')
  expect(sharp).toBeCloseTo(144, 4)
  // Each corner is cut across at the offset distance from the old one.
  expect(cut).toBeCloseTo(144 - 4 * (Math.SQRT2 - 1) ** 2, 4)
})

it('builds the documented four-bar linkage from text', async () => {
  const guide = await readFile(new URL('../docs/design/rush-frontend-1.md', import.meta.url), 'utf8')
  const source = /```rush\n(\/\/ @rush\/1\nparam crank[^`]*)```/.exec(guide)![1]!
  const { document } = compileRushFrontend(source)
  const compiled = compileRushGraph(document)
  expect(compiled.mechanisms).toHaveLength(1)
  expect(compiled.mechanisms![0]).toMatchObject({ status: 'solved', remaining_freedom: 0 })
  expect(compiled.mechanisms![0]!.joints.map(joint => joint.component)).toEqual(['coupler', 'rocker'])
  const [drive] = compiled.mechanisms![0]!.drives
  expect(drive).toMatchObject({ component: 'crank', status: 'moves' })
  expect(drive!.rates.map(rate => rate.component)).toEqual(['coupler', 'rocker'])
  const end = (component: string) => {
    const matrix = compiled.assembly_components
      .find(item => item.id === component)!
      .anchors.find(item => item.id === 'far')!.matrix
    return [matrix[3]!, matrix[7]!, matrix[11]!]
  }
  end('coupler').forEach((value, i) => expect(value).toBeCloseTo(end('rocker')[i]!, 5))
  const built = await new HeadlessGeometryService().compile(compiled.source)
  expect(built.meshes).toHaveLength(4)
})
it('builds a sketch written as text', async () => {
  const { document } = compileRushFrontend(`// @rush/1
param width = 20mm range 5mm..50mm
show sketch(
  points: {a: [0mm, 0mm], b: [19mm, 1mm], c: [21mm, 9mm], d: [-1mm, 11mm]},
  rules: [{fix: "a", at: [0mm, 0mm]}, {horizontal: ["a", "b"]}, {vertical: ["b", "c"]}, {horizontal: ["c", "d"]},
    {vertical: ["d", "a"]}, {distance: ["a", "b"], value: width}, {distance: ["b", "c"], value: 10mm}]
).extrude(3mm)`)
  const built = await new HeadlessGeometryService().compile(compileRushGraph(document).source)
  expect(built.analysis.volume).toBeCloseTo(600, 3)
})

it('says what a loaded arm asks of its joint', () => {
  const { document } = compileRushFrontend(`// @rush/1
bar = box([100mm, 4mm, 4mm])
show assembly(
  base: {part: bar, anchors: {pin: {at: [0mm, 0mm, 0mm], turn: [90deg, 0deg, 0deg]}}},
  arm: {part: bar, on: "base.pin", by: "end", hinge: 60deg, limits: [0deg, 90deg], friction: 5,
    mass: {grams: 200, center: [50mm, 0mm, 0mm]}, anchors: {end: {}}}
)`)
  const compiled = compileRushGraph(document)
  const { load } = compiled.mechanisms![0]!.drives[0]!
  expect(load!.inertia).toBeCloseTo(200 * 50 ** 2, 1)
  expect(load!.holding).toBeCloseTo(0.2 * 9.80665 * 25, 4)
  expect(load).toMatchObject({ inertia_change: 0, friction: 5 })
})
