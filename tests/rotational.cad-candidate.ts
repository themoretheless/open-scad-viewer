import { readFileSync } from 'node:fs'
import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { warmLanguageKernel } from '../src/language/languages/kernel'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { buildOwnNurbs } from '../src/language/rushGraphNurbsKernel'

beforeAll(async () => {
  await Promise.all([warmLanguageKernel(), warmGeometryKernel()])
})
const example = (name: string) => readFileSync('examples/rush/' + name + '.r', 'utf8')
function display(src: string) {
  const doc = compileRushFrontend(src).document
  const built = buildOwnNurbs(doc, { action: 'build' })
  if (!('mesh' in built) || !built.mesh) throw Error('Expected wall geometry')
  expect(built.mesh.indices.length).toBeGreaterThan(0)
  const { construction } = built.report as {
    construction: Record<string, { measurement?: { operation: string; report: unknown } }>
  }
  function report(op: string) {
    const matching = Object.values(construction).filter(entry => entry.measurement?.operation === op)
    expect(matching).toHaveLength(1)
    return matching[0]!.measurement!.report
  }
  return { doc, report }
}

it('reduces a noisy rational wall in native UV coordinates', () => {
  display(example('reduce-revolved-surface'))
})
it('recharts a cone inside a solid journal and exports the result', () => {
  const { doc, report } = display(example('rechart-conical-wall'))
  expect(report('brep_replace_surface')).toMatchObject({
    targetKind: 'cone',
    reauthoredEdges: 0,
    retrimmedVertices: 0,
    recomputedPcurves: 4,
  })
  const file = buildOwnNurbs(doc, { action: 'export', format: 'step' })
  if (!('artifact' in file) || !file.artifact || !('text' in file.artifact)) throw Error('Expected STEP')
  expect(file.artifact.text.match(/MANIFOLD_SOLID_BREP\(/g)).toHaveLength(1)
})
it('leaves an already minimal cylindrical body intact', () => {
  const { report } = display(`// @rush/1
stock = brep_cylinder(3mm,5mm)
simple = stock.brep_simplify(tolerance_mm:0.0001mm,simplify_planes:false,max_replacements:2)
show simple.brep_tessellate(8)`)
  expect(report('brep_simplify')).toMatchObject({
    removedPoles: 0,
    sourceFaces: 6,
    resultFaces: 6,
  })
})
it('records analytic faces and leaves minimal patches untouched during healing', () => {
  const { report } = display(`// @rush/1
stock = brep_frustum(3mm,1mm,5mm)
healed = stock.brep_canonicalize(tolerance_mm:0.001mm,area_delta_cap_mm2:0.000001)
show healed.brep_tessellate(8)`)
  expect(report('brep_canonicalize')).toMatchObject({
    converted: 0,
    healing: {
      stages: expect.arrayContaining([expect.objectContaining({ stage: 'analyticRecognition', skipped: 4 })]),
    },
  })
})

it('carries both loops of a tube cap to independent output intervals', () => {
  const { report } = display(example('rechart-tube-cap'))
  expect(report('brep_rechart_face')).toMatchObject({
    targetKind: 'rechart',
    roundedUvPoles: 0,
    recomputedPcurves: 8,
    reauthoredEdges: 0,
  })
})
