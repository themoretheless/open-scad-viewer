import { readFileSync } from 'node:fs'
import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { importDirectStepV9, importDirectStepV10 } from '../src/kernel/cadNurbsStep'
import { exportRetainedStepForWorkbench, importStepForWorkbench, inspectStepRoute } from '../src/kernel/cadStepRouting'

const file = (base: string) => readFileSync('crates/cad-step/tests/fixtures/' + base + '.step', 'utf8')
beforeAll(async () => {
  await warmGeometryKernel()
})

for (const [base, protocol] of [
  ['sphere-ap203', 'AP203'],
  ['torus-ap214', 'AP214'],
] as const) {
  it('opens ' + protocol + ' geometry and exports an editable AP242 copy without a fabricated source document', () => {
    const text = file(base).replace(
      'Open CASCADE Model',
      "O''Brien FILE_SCHEMA((''AP242_MANAGED_MODEL_BASED_3D_ENGINEERING'')); DATA;",
    )
    const route = 'retained-' + protocol.toLowerCase() + '-brep'
    expect(inspectStepRoute(text)).toBe(route)
    expect(() => importDirectStepV10(text)).toThrow()
    const part = importStepForWorkbench(text)
    expect(part.report).toMatchObject({ retained: true, route })
    expect(part.report.metadataLoss).toContain(protocol.toLowerCase() + '.geometry_only')
    expect(part.bodies[0]!.name).toContain(protocol)
    expect(part.bodies[0]!.mesh.indices.length).toBeGreaterThan(3)
    expect(part.bodies[0]!.brep).toBe(part.retainedModel)
    expect(part.retainedDocument).toBeUndefined()
    const exported = exportRetainedStepForWorkbench(part.retainedModel!, part.retainedDocument)
    const copy = importDirectStepV9(exported.text)
    expect(copy.model.topologyIds?.faces).toEqual(part.retainedModel?.topologyIds?.faces)
  })
}

it('retains a bounded AP242 elliptic cylinder section and refuses a displaced interior control', () => {
  const text = file('inclined-bore-ap242')
  const part = importStepForWorkbench(text)
  expect(part.retainedDocument?.source).toBe(text)
  expect(part.report.trimRepairs?.filter(r => r.action === 'ellipticCylinderSection')).toHaveLength(2)
  expect(part.bodies[0]!.mesh.positions.length).toBeGreaterThan(9)
  expect(() => importStepForWorkbench(text.replace('8.022837491738', '8.122837491738'))).toThrow()
})

it('routes a compact header independently of comments and refuses conflicting numbers', () => {
  const text = file('sphere-ap203')
    .replace('FILE_SCHEMA', "/* FILE_SCHEMA(('AUTOMOTIVE_DESIGN')); */ file_schema")
    .replaceAll('\n', ' ')
  expect(importStepForWorkbench(text).report.route).toBe('retained-ap203-brep')
  expect(() =>
    importStepForWorkbench(text.replace('CONFIG_CONTROL_DESIGN', 'CONFIG_CONTROL_DESIGN {1 0 10303 214 1}')),
  ).toThrow()
})
