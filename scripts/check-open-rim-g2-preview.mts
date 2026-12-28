import assert from 'node:assert/strict'
import { readFileSync, writeFileSync } from 'node:fs'
import { importDirectStepV10 } from '../src/kernel/cadNurbsStep'
import { tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import type { SolidBodyEditOptions } from '../src/kernel/solidBodyEdit'
import { stringifyMeshJson } from '../src/exchange/meshJson'

import { ensureRawSourceLoader } from '../src/mcp/ensureRawSourceLoader'

ensureRawSourceLoader()
const { applySolidBodyEdit } = await import('../src/kernel/solidBodyEdit')
const { model } = importDirectStepV10(readFileSync('crates/cad-step/tests/fixtures/curved-bracket-ap242.step', 'utf8'))
const edge = model.edges.findIndex(e => e.curve.degree === 3 && e.curve.controlPoints.every(p => p[2] === 26))
assert.ok(edge >= 0)
const document = {
  version: 1 as const,
  sketches: [],
  bodies: [
    {
      id: 'bracket',
      name: 'Curved bracket',
      brep: model,
      mesh: tessellateNurbsBrep(model, 12),
    },
  ],
}
const source = stringifyMeshJson(document)
const options: SolidBodyEditOptions = {
  id: 'bracket',
  previewSurfaceId: 'open-rim-preview',
  operation: 'edge-fillet',
  face: 0,
  edges: [edge],
  openings: [],
  radius: 1,
  distance: 0,
  endRadius: 1,
  segments: 12,
  axis: 'z',
  filletMode: 'open-rim-g2-preview',
}
const preview = applySolidBodyEdit(document, options)
assert.equal(preview.surfaces?.length, 1)
const strip = preview.surfaces![0]!.surface
assert.deepEqual([strip.degreeU, strip.degreeV], [5, 3])
assert.deepEqual(
  strip.controlPoints[0],
  model.edges[edge]!.curve.controlPoints.map(([x, y, z]) => [x, y, z! - 1]),
)
assert.deepEqual(
  strip.controlPoints.at(-1),
  model.edges[edge]!.curve.controlPoints.map(([x, y, z]) => [x, y! + 1, z]),
)
assert.equal(stringifyMeshJson(document), source)
assert.throws(() => applySolidBodyEdit(document, { ...options, radius: 5 }), /adjacent vertex/)
if (process.argv[2]) writeFileSync(process.argv[2], source)
console.log('Open rim preview produced both contact rails and rejected a setback reaching the end vertex.')
