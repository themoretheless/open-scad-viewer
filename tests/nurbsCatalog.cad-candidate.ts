import { beforeAll, expect, it, vi } from 'vitest'
import { execFileSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { constructionIds, referenceIds, referenceCases, digest } from '../scripts/nurbs-qualification.mjs'
import * as kernel from '../src/kernel/geometry/kernel'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { compileRushGraphNurbs } from '../src/language/rushGraphNurbsCompiler'
import { buildOwnNurbs } from '../src/language/rushGraphNurbsKernel'
import { importStepSplines, exportStepSplines, type StepSplineSet } from '../src/kernel/cadStepSplines'
import { evaluateNurbsCurve, type NurbsCurve } from '../src/kernel/nurbsCurve'
import { evaluateNurbsSurface, type NurbsSurface } from '../src/kernel/nurbsSurface'

const out = process.env.CAD_NURBS_QUALIFICATION
beforeAll(async () => {
  await kernel.warmGeometryKernel()
})

type Basis =
  ({ kind: 'curve' } & NurbsCurve) | ({ kind: 'surface' } & NurbsSurface) | { kind: 'patches'; patches: NurbsSurface[] }
function geometryOf(b: Basis): StepSplineSet {
  if (b.kind === 'patches') return { kind: 'surfaces', surfaces: b.patches }
  if (b.kind === 'curve') {
    const { degree, knots, weights, controlPoints, periodic = false } = b
    return { kind: 'curves', curves: [{ degree, knots, weights, controlPoints, periodic }] }
  }
  const { degreeU, degreeV, knotsU, knotsV, weights, controlPoints, periodicU = false, periodicV = false } = b
  return {
    kind: 'surfaces',
    surfaces: [{ degreeU, degreeV, knotsU, knotsV, weights, controlPoints, periodicU, periodicV }],
  }
}

function native<T>(op: string, args: object): T {
  const reply = JSON.parse(
    execFileSync(resolve('crates/target/debug/examples/inspect-request'), {
      input: JSON.stringify({ op, ...args }),
      encoding: 'utf8',
      timeout: 60000,
      maxBuffer: 8 * 1024 * 1024,
    }),
  )
  if (!reply.ok) throw Error(op + ' ' + JSON.stringify(reply.error))
  return reply.value
}

function saved(doc: unknown, format: 'step' | 'json') {
  const built = buildOwnNurbs(doc, { action: 'export', format })
  if (!('artifact' in built) || !built.artifact || !('text' in built.artifact)) throw new Error('Missing ' + format)
  expect(built.artifact.format).toBe(format)
  return built.artifact.text
}
const canonical = (obj: unknown) => JSON.parse(JSON.stringify(obj))

// Compare every scalar, including all weights and knots, even when wasm
// and native libm round a transcendental evaluation in different directions.
function checkNative(expected: unknown, actual: unknown, path = 'basis'): number {
  if (typeof expected === 'number') {
    if (typeof actual !== 'number' || !Number.isFinite(actual) || !Number.isFinite(expected))
      throw Error(path + ' invalid scalar')
    const d = Math.abs(actual - expected) / Math.max(1, Math.abs(expected))
    if (d > 2e-12) throw Error(path + ' ' + d)
    return d
  }
  if (expected && typeof expected === 'object') {
    if (!actual || typeof actual !== 'object' || Array.isArray(actual) !== Array.isArray(expected))
      throw Error(path + ' invalid node')
    expect(Object.keys(actual).sort()).toEqual(Object.keys(expected).sort())
    return Math.max(
      0,
      ...Object.entries(expected).map(([key, v]) => checkNative(v, Reflect.get(actual, key), path + '.' + key)),
    )
  }
  expect(actual).toEqual(expected)
  return 0
}

function sampled(g: StepSplineSet) {
  const params = (knots: number[], p: number) => {
    const a = knots[p]!,
      b = knots[knots.length - p - 1]!
    return [a, a + 0.25 * (b - a), a + 0.5 * (b - a), a + 0.75 * (b - a), b]
  }
  if (g.kind === 'curves')
    return g.curves.flatMap(c => params(c.knots, c.degree).map(u => evaluateNurbsCurve(c, u).point))
  return g.surfaces.flatMap(s =>
    params(s.knotsU, s.degreeU).flatMap(u => params(s.knotsV, s.degreeV).map(v => evaluateNurbsSurface(s, u, v).point)),
  )
}

const series = process.env.OSV_NURBS_SERIES
const cases =
  series === 'construction'
    ? constructionIds
    : series === 'reference' || out
      ? referenceIds
      : [...referenceIds, ...constructionIds]
for (const f of referenceCases(cases)) {
  it(f.key + ' builds its authored basis and reopens its AP242 geometry', () => {
    const g = compileRushFrontend(f.source)
    expect(g.execution_target).toBe('own-nurbs')
    const doc = JSON.parse(saved(g.document, 'json'))
    expect(compileRushGraphNurbs(doc).document_sha256).toEqual(g.document_sha256)
    const spy = vi.spyOn(kernel, 'callGeometryRust')
    let built, calls
    try {
      built = buildOwnNurbs(doc, { action: 'build' })
      calls = spy.mock.calls.map(([op, args], i) => ({ op, args, result: spy.mock.results[i]?.value }))
    } finally {
      spy.mockRestore()
    }
    if (!('mesh' in built) || !built.mesh) throw Error('No rendered mesh')
    const triangles = built.mesh.indices.length / 3
    expect(triangles).toBeGreaterThan(0)
    expect(built.mesh.positions.every(Number.isFinite)).toBe(true)
    const defs = Object.entries(built.report.definitions) as [string, Basis][]
    const entry = defs.findLast(([, x]) =>
      f.curve ? x.kind === 'curve' : x.kind === 'surface' || x.kind === 'patches',
    )
    if (!entry) throw Error('Missing authored definition')
    const [id, basis] = entry
    const geometry = geometryOf(basis)
    const at = doc.nodes.findIndex((x: { id: string }) => x.id === id)
    expect(at).toBeGreaterThanOrEqual(0)
    const exact = { ...doc, root: id, nodes: doc.nodes.slice(0, at + 1) }
    const step = saved(exact, 'step')
    const written = exportStepSplines(geometry)
    expect(step).toBe(written.text)
    const reopened = importStepSplines(step)
    expect(canonical(reopened.geometry)).toEqual(canonical(geometry))
    expect(reopened.report).toEqual(written.report)
    const points = sampled(reopened.geometry)
    expect(points.flat().every(Number.isFinite)).toBe(true)
    expect(canonical(points)).toEqual(canonical(sampled(geometry)))
    const scene = saved(doc, 'step')
    if (!f.curve) expect(scene).toEqual(step)
    else expect(importStepSplines(scene).report.kind).toEqual('surfaces')
    // Some constructors return a surface inside a fit or sweep report.
    // Find the exact reference in the native result. Comparing top-level
    // control counts would also match unrelated operands.
    function produced(x: unknown, target: unknown, depth = 0): boolean {
      if (x === target) return true
      if (!x || depth >= 6 || typeof x !== 'object') return false
      return Object.values(x).some(y => produced(y, target, depth + 1))
    }
    const producer = (target: unknown) => calls.find(({ result }) => produced(result, target))
    const direct = producer(basis.kind === 'patches' ? basis.patches : basis.controlPoints)
    const owners = direct ? [direct] : basis.kind === 'patches' ? basis.patches.map(p => producer(p.controlPoints)) : []
    if (!owners.length || owners.some(x => !x))
      throw Error('Missing native operation among ' + calls.map(x => x.op).join(','))
    if (!out) return
    // A profile can generate a set of separately extruded patches. Replay
    // the profile and every contributing extrusion, including nested arrays.
    const verified = new Set(owners)
    if (!direct) for (const op of calls) if (op.op === 'radial_cam_profile') verified.add(op)
    let nativeDelta = 0
    const operations = new Set<string>()
    for (const owner of verified) {
      if (!owner) throw Error('Missing construction operation')
      const nativeBasis = native<Basis>(owner.op, owner.args)
      nativeDelta = Math.max(nativeDelta, checkNative(canonical(owner.result), nativeBasis))
      operations.add(owner.op)
    }
    const nativeWritten = native('nurbs_export_step_splines', { geometry, units: 'mm', toleranceMm: 1e-7 })
    expect(nativeWritten).toEqual(written)
    expect(native('nurbs_import_step_splines', { text: step })).toEqual(canonical(reopened))
    const dir = resolve(out, f.key)
    const data = JSON.stringify(geometry) + '\n'
    const stats = {
      id: f.id,
      key: f.key,
      file: f.file,
      source: f.sha256,
      document: g.document_sha256,
      operation: Array.from(operations).join('+'),
      root: doc.nodes[at].op,
      triangles,
      nativeDelta,
      geometry: digest(data),
      step: digest(step),
      samples: points.length,
      report: written.report,
    }
    mkdirSync(dir, { recursive: true })
    writeFileSync(resolve(dir, 'geometry.json'), data)
    writeFileSync(resolve(dir, 'model.step'), step)
    writeFileSync(resolve(dir, 'metrics.json'), JSON.stringify(stats, null, 2) + '\n')
  })
}
