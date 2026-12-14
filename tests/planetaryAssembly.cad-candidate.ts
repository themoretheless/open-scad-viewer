import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { beforeAll, it, expect } from 'vitest'
import { parseOpenSCAD } from '../src/language/openscadParser'
import { buildExactSolidBodies, exactSolidDocumentText } from '../src/kernel/solid/brepBuild'
import { parseDirectDocument, serializeDirectDocument, type DirectBody } from '../src/app/directModeling'
import { directHistory } from '../src/kernel/geometry/brep'
import { directEditPreview } from '../src/kernel/directEditPreview'
import { validDirectEdit } from '../src/kernel/mainSolidProtocol/results/directEdit'
import { initialEdit } from '../src/features/directModeler/directEditForm'
import { exportSolidStepAssembly } from '../src/kernel/solidStepAssembly'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'

const source = readFileSync('examples/rush/planetary-spinner.r', 'utf8')
const folder = process.env.CAD_SPINNER_QUALIFICATION
const now = () => performance.now()
beforeAll(async () => {
  await warmGeometryKernel()
})

function compareBodies(a: DirectBody[], b: DirectBody[]) {
  let worst = 0,
    coords = 0
  function compare(x: ArrayLike<number>, y: ArrayLike<number>) {
    if (x.length !== y.length) throw Error('Length mismatch')
    coords += x.length
    for (let j = 0; j < x.length; j++) worst = Math.max(worst, Math.abs(x[j]! - y[j]!))
  }
  expect(a).toHaveLength(20)
  a.forEach((body, i) => {
    const target = b[i]!,
      left = body.brep!,
      right = target.brep!
    expect(body.name).toBe(target.name)
    expect(left.faces.length).toEqual(right.faces.length)
    expect(left.edges.length).toEqual(right.edges.length)
    expect(left.vertices.length).toEqual(right.vertices.length)
    expect(left.topologyIds).toEqual(right.topologyIds)
    left.vertices.forEach((v, i) => compare(v.point, right.vertices[i]!.point))
    left.edges.forEach((v, i) =>
      v.curve.controlPoints.forEach((p, k) => compare(p, right.edges[i]!.curve.controlPoints[k]!)),
    )
    left.faces.forEach((v, i) =>
      v.surface.controlPoints.forEach((row, k) =>
        row.forEach((p, t) => compare(p, right.faces[i]!.surface.controlPoints[k]![t]!)),
      ),
    )
  })
  expect(worst).toBeLessThan(1e-10)
  return { worstMm: worst, coordinates: coords }
}

async function open(text: string) {
  const start = now()
  const r = await parseOpenSCAD(text, { recordExactSolids: true })
  const { nodes, roots } = r.exactSolids!
  expect(roots).toHaveLength(20)
  const parsed = now()
  const wire = exactSolidDocumentText(nodes, roots)
  const built = now()
  const document = parseDirectDocument(wire)
  const opened = now()
  const entries = JSON.parse(wire).bodies as Partial<DirectBody>[]
  expect(entries.filter(b => b.brep && b.mesh)).toHaveLength(3)
  expect(entries.slice(3).every(b => !b.brep && !b.mesh && b.instance?.sourceId === entries[2]!.id)).toBe(true)
  expect(document.bodies.length).toBe(20)
  const select = document.bodies[0]!
  expect(select.gearRecipe).toMatchObject({ kind: 'gear', module: 1.5, helixAngle: -35, herringbone: true, bore: 44 })
  expect(document.bodies[1]!.gearRecipe).toMatchObject({ kind: 'gear', internal: true })
  const metrics = {
    sourceMs: parsed - start,
    buildMs: built - parsed,
    openMs: opened - built,
    nodes: nodes.length,
    roots: roots.length,
    bytes: Buffer.byteLength(wire),
    meshObjects: r.meshes.length,
    sourceVertices: r.meshes.reduce((sum, m) => sum + m.vertices.length / 6, 0),
    sourceTriangles: r.meshes.reduce((sum, m) => sum + m.indices.length / 3, 0),
  }
  return { document, nodes, roots, metrics }
}

async function exchange(label: string, bodies: DirectBody[], metrics: object) {
  const start = now()
  const step = await exportSolidStepAssembly({
    version: 1,
    sketches: [],
    bodies: bodies.map((body, i) => ({
      ...body,
      group: i < 2 ? 'Central gears' : 'Planets',
      material: i % 2 ? { name: 'Red PLA', color: '#ff0000' } : { name: 'Blue PLA', color: '#0000ff' },
    })),
  })
  const elapsed = now() - start
  expect(step.match(/=MANIFOLD_SOLID_BREP\(/g)).toHaveLength(3)
  expect(step.match(/=NEXT_ASSEMBLY_USAGE_OCCURRENCE\(/g)).toHaveLength(22)
  expect(step.match(/=PRESENTATION_STYLE_BY_CONTEXT\(/g)).toHaveLength(20)
  const totals = { vertices: 0, edges: 0, faces: 0, meshVertices: 0, triangles: 0 }
  const manifest = bodies.map(({ id, name, brep, mesh }, i) => {
    const m = brep!
    const topology = { vertices: m.vertices.length, edges: m.edges.length, faces: m.faces.length }
    totals.vertices += topology.vertices
    totals.edges += topology.edges
    totals.faces += topology.faces
    totals.meshVertices += mesh.positions.length / 3
    totals.triangles += mesh.indices.length / 3
    const points = m.vertices.map(v => v.point)
    const flanks =
      i === 0
        ? m.edges
            .filter(e => e.curve.degree === 5 && e.curve.controlPoints.every(p => p[2] === 0))
            .map(e => e.curve.controlPoints)
        : undefined
    return { id, name, colour: i % 2 ? 'red' : 'blue', xyz: points[0], points, topology, flanks }
  })
  expect(manifest[0]!.flanks).toHaveLength(bodies[0]!.gearRecipe!.teeth * 2)
  const results = {
    ...metrics,
    ...totals,
    exportMs: elapsed,
    stepBytes: Buffer.byteLength(step),
    stepEntities: step.match(/^#\d+=/gm)?.length,
  }
  console.info('Planetary assembly', label, JSON.stringify(results))
  if (folder) {
    const path = join(folder, label)
    mkdirSync(path, { recursive: true })
    writeFileSync(join(path, 'spinner.step'), step)
    writeFileSync(join(path, 'bodies.json'), JSON.stringify(manifest))
    writeFileSync(join(path, 'metrics.json'), JSON.stringify(results, null, 2) + '\n')
  }
}

it('retains three shared definitions across the 32/4/40 and 40/5/50 tooth layouts', async () => {
  const larger = source
    .replace('sun_teeth = 32', 'sun_teeth = 40')
    .replace('planet_teeth = 4', 'planet_teeth = 5')
    .replace('ring_teeth = 40', 'ring_teeth = 50')
    .replace('param outer_radius = 32mm', 'param outer_radius = 41mm')
  for (const [label, text, teeth] of [
    ['stock', source, 32],
    ['recount', larger, 40],
  ] as const) {
    const { document, nodes, roots, metrics } = await open(text)
    expect(document.bodies[0]!.gearRecipe!.teeth).toBe(teeth)
    expect(document.bodies[1]!.gearRecipe!.teeth).toBe(teeth * 1.25)
    const start = now()
    const separate = roots.map(root => buildExactSolidBodies(nodes, [root])[0]!)
    const individualMs = now() - start
    const comparison = compareBodies(document.bodies, separate)
    expect(comparison.coordinates).toBeGreaterThan(300000)
    const expandedBytes = Buffer.byteLength(serializeDirectDocument({ version: 1, bodies: separate, sketches: [] }))
    expect(metrics.bytes).toBeLessThan(expandedBytes * 0.5)
    await exchange(label, document.bodies, { ...metrics, ...comparison, individualMs, expandedBytes })
  }
}, 900000)

it('changes one saved sun flank while preserving all other profiles and planet references', async () => {
  const { document, metrics } = await open(source)
  const sun = document.bodies[0]!,
    model = sun.brep!
  const edit = initialEdit('tooth', model, 31 * 6 + 1, sun)
  expect(edit).toMatchObject({ kind: 'tooth', sector: 31, flank: 0, pole: 2 })
  if (edit.kind !== 'tooth') throw Error('Expected retained profile')
  edit.offsetMm = [0.001, -0.0005]
  const request = {
    action: 'edit',
    id: sun.id,
    model,
    command: { action: 'commit', change: { type: 'append', id: 'flank', edit } },
  } as const
  const start = now()
  const preview = directEditPreview(request)
  const editMs = now() - start
  expect(validDirectEdit(request, preview)).toBe(true)
  const report = preview.steps[0]!.report!
  const changed = model.topologyIds!.edges.indexOf(report.bottomEdgeId!)
  const other = preview.model
  expect(other.topologyIds).toEqual(model.topologyIds)
  expect(other.vertices).toEqual(model.vertices)
  const bottom = (model.faces.length - 2) / 2
  const changes = Array.from({ length: bottom }, (_, i) => i).filter(
    i => JSON.stringify(model.edges[i]) !== JSON.stringify(other.edges[i]),
  )
  expect(changes).toEqual([changed])
  expect(changed).toBe(31 * 6 + 1)
  expect(report).toMatchObject({
    closed: true,
    tangentControlsPreserved: true,
    nominalInvoluteCertified: false,
    winding: [1, -1],
  })
  document.bodies[0] = { ...sun, mesh: preview.mesh, brep: other, directJournal: preview.document }
  const saved = serializeDirectDocument(document),
    reopened = parseDirectDocument(saved)
  const restored = reopened.bodies[0]!
  expect(
    directHistory({ action: 'replay', document: restored.directJournal!, current: restored.brep! }).resultHash,
  ).toBe(preview.resultHash)
  expect(compareBodies(document.bodies, reopened.bodies).worstMm).toBe(0)
  expect(reopened.bodies.slice(3).every(b => b.instance?.sourceId === reopened.bodies[2]!.id)).toBe(true)
  await exchange('edited', reopened.bodies, {
    ...metrics,
    editMs,
    savedBytes: Buffer.byteLength(saved),
    changed,
    beforeMm: report.controlBeforeMm,
    afterMm: report.controlAfterMm,
    residualBytesBefore: report.residualBytesBefore,
    residualBytesAfter: report.residualBytesAfter,
  })
}, 900000)
