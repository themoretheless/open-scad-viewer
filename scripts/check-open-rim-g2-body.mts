import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { ensureRawSourceLoader } from '../src/mcp/ensureRawSourceLoader'
import type { DirectDocument } from '../src/app/directModeling'
import type { SolidBodyEditOptions } from '../src/kernel/solidBodyEdit'

ensureRawSourceLoader()
const { applySolidBodyEdit } = await import('../src/kernel/solidBodyEdit')
const [file, bodyId, edgeIndex] = process.argv.slice(2)
if (!file || !bodyId || !edgeIndex) throw Error('Pass the post-Boolean bracket document, body ID and edge index.')
const source: DirectDocument = JSON.parse(readFileSync(file, 'utf8'))
const original = source.bodies.find(b => b.id === bodyId)
assert.ok(original?.brep)
const snapshot = JSON.stringify(source)
const options: SolidBodyEditOptions = {
  operation: 'edge-fillet',
  filletMode: 'open-rim-g2-body',
  id: bodyId,
  edges: [Number(edgeIndex)],
  radius: 1,
  endRadius: 1.5,
  face: 0,
  openings: [],
  segments: 12,
  distance: 0,
  axis: 'z',
}
const result = applySolidBodyEdit(source, options)
const edited = result.bodies.find(b => b.id === bodyId)
assert.ok(edited?.brep)
assert.equal(edited.brep.faces.length, original.brep.faces.length + 1)
assert.equal(result.bodies.length, source.bodies.length)
assert.equal(result.surfaces?.length ?? 0, source.surfaces?.length ?? 0)
assert.ok(edited.mesh.positions.length > 0)
assert.throws(() => applySolidBodyEdit(source, { ...options, endRadius: 1000 }), /adjacent vertex/i)
assert.equal(JSON.stringify(source), snapshot)
console.log('Bracket G2 body and display mesh returned with original body ID. Excessive setback refused.')
