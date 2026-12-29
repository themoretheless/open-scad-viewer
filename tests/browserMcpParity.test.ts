import { readFileSync } from 'node:fs'
import { isDeepStrictEqual } from 'node:util'
import type { Worker } from 'node:worker_threads'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import type { GeometryQuality } from '../src/core/build'
import type { MeshData } from '../src/core/mesh'
import { sha256Hex } from '../src/core/sha256'
import { EXAMPLE_CATALOG } from '../src/data/examples'
import { geometryExecutionForError } from '../src/kernel/geometryBuildEngine'
import {
  GEOMETRY_WORKER_PROTOCOL_VERSION,
  isGeometryWorkerEvent,
  type GeometryBuildRequest,
  type GeometryWorkerEvent,
} from '../src/kernel/geometryWorkerProtocol'
import { DirectGeometrySupervisor } from '../src/mcp/directGeometrySupervisor'
import { ready, spawnWebWorker, waitForMessage } from './support/webWorker'

/**
 * The geometry worker of the app and the server of the assistant evaluate a source in separate
 * processes and answer through separate protocols. One source has one answer in both.
 */
type Outcome = Record<string, unknown>

const file = (path: string) => readFileSync(new URL(`../examples/${path}`, import.meta.url), 'utf8')
const models: [name: string, source: string, quality?: GeometryQuality][] = [
  ...EXAMPLE_CATALOG.map(({ id, source }): [string, string] => [`gallery ${id}`, source]),
  ['library model', file('skadis-box/skadis-box.scad')],
  ['Rush surface', file('rush/bilinear-patch.r')],
  ['Rush body with previews', file('rush/progressive-sweep.r')],
  ['exact hollow body', file('rush/affine-hollow-body.r')],
  ['colour with transparency', 'color("#336699cc") translate([1,2,3]) cube([2,3,4]);'],
  ['repeated part', 'module peg(x=0){translate([x,0,0]) sphere(r=1,$fn=12);} for(i=[0,2,0]) peg(i);'],
  ['cutters of a loop', 'difference(){cube(9);for(i=[0:2]) translate([3*i,0,0]) cube(i+1);}'],
  ['identity over 256 characters', 'assert(true) if(true) let(x=2) cube(x);'],
  ['flat shape with a warning', 'square([2,3]);'],
  ['nothing to build', ''],
  ['coarser preview', 'sphere(r=5,$fn=96);', 'preview'],
  ['preview as exact as the result', 'cube(1);', 'preview'],
]
const refusals: [name: string, source: string, message: string][] = [
  ['syntax', 'cube(1;\n', 'Expected , or )'],
  ['failed assertion', 'cube(1);\nassert(false, "too thin") sphere(1);', 'too thin'],
  ['unknown operation', 'cube(1);\n  hinge(3);', 'Unsupported geometry operation hinge()'],
  ['size limit', 'for(i=[0:1:100000000]) cube(i);', 'Range exceeds'],
  ['kernel refusal', 'polyhedron(points=[[0,0,0],[1,0,0],[0,1,0],[0,0,1]],faces=[[0,1,2]]);', 'olyhedron'],
  ['Rush name', '// @rush/1\nshow missing\n', 'Rush line 2: Unknown name missing'],
  ['Rush size', '// @rush/1\nshow box(10mm, 10mm, 0mm)\n', 'Box dimensions must be positive.'],
  ['Rush check', '// @rush/1\nbody = box(1mm,1mm,1mm)\nassert body.hasBodies(2)\nshow body\n', 'expected 2, got 1'],
  [
    'Rush model over the limit',
    '// @rush/1\nsegments 128\nshow repeat(64, i => sphere(1mm).translate([i*3mm,0,0]))\n',
    'Mesh exceeds the polygon resource budget.',
  ],
  [
    'Rush exact round',
    '// @rush/1\nbase = brep_box([0,0,0],[10,10,10])\nshow base.brep_fillet([0],30mm).brep_tessellate(8)\n',
    'The size runs past a face beside the edge or into an opening in it; choose a smaller one',
  ],
  ['unknown language', '// @language openscad/unknown-9\ncube(1);', 'openscad/unknown-9'],
]

let worker: Worker
let assistant: DirectGeometrySupervisor
let jobs = 0

beforeAll(async () => {
  worker = spawnWebWorker(new URL('../src/workers/geometry.worker.ts', import.meta.url))
  assistant = new DirectGeometrySupervisor()
  await ready(worker, 60_000)
}, 60_000)
afterAll(async () => {
  await assistant.close()
  await worker.terminate()
})

/** Kernel numbers of solids count through the life of a process: only their equality means anything. */
function withOwnNumbers(meshes: readonly MeshData[]) {
  const numbers = new Map<number, number>()
  return meshes.map(mesh => ({
    ...mesh,
    provenance: mesh.provenance.map(({ source, ...run }) => {
      if (!source) return { ...run, source }
      if (!numbers.has(source.originalId)) numbers.set(source.originalId, numbers.size)
      return { ...run, source: { ...source, originalId: numbers.get(source.originalId) } }
    }),
  }))
}

const refusal = (error: unknown, execution: unknown): Outcome => {
  const { name, message, line, column, start, end } = error as Record<string, unknown>
  return { status: 'failed', name, message, line: line ?? undefined, column, start, end, execution }
}

async function inApp(source: string, quality: GeometryQuality): Promise<Outcome> {
  const jobId = ++jobs
  const request: GeometryBuildRequest = {
    protocolVersion: GEOMETRY_WORKER_PROTOCOL_VERSION,
    type: 'build',
    documentRevision: jobId,
    jobId,
    source,
    sourceSha256: sha256Hex(source),
    quality,
  }
  const answered = waitForMessage(
    worker,
    (value): value is Extract<GeometryWorkerEvent, { status: 'succeeded' | 'failed' }> =>
      isGeometryWorkerEvent(value) &&
      value.jobId === jobId &&
      (value.status === 'succeeded' || value.status === 'failed'),
    60_000,
  )
  worker.postMessage(request)
  const answer = await answered
  if (answer.status === 'failed') return refusal(answer.error, answer.execution)
  const { status, meshes, warnings, warningCodes, measurements, operations } = answer
  const { volume, surfaceArea, reduced, execution } = answer
  const summary = { warnings, warningCodes, measurements, operations, volume, surfaceArea, quality: answer.quality }
  return { status, meshes: withOwnNumbers(meshes), ...summary, reduced, execution }
}

async function inAssistant(source: string, quality: GeometryQuality): Promise<Outcome> {
  try {
    const { result, execution } = await assistant.build(source, quality, quality)
    const { timings: _timings, meshes, exactSolids: _exactSolids, ...summary } = result
    const absent = { warningCodes: undefined, measurements: undefined, operations: undefined }
    return { status: 'succeeded', meshes: withOwnNumbers(meshes), ...absent, ...summary, execution }
  } catch (error) {
    return refusal(error, geometryExecutionForError(error))
  }
}

/** Names of the parts of the two answers that differ; the meshes are too long to print. */
const differences = (a: Outcome, b: Outcome) =>
  [...new Set([...Object.keys(a), ...Object.keys(b)])].filter(key => !isDeepStrictEqual(a[key], b[key]))

describe('the app and the assistant give the same answer', () => {
  it.each(models)(
    'builds: %s',
    async (_name, source, quality = 'full') => {
      const app = await inApp(source, quality)
      expect(app).toMatchObject({ status: 'succeeded', quality, execution: { quality } })
      expect(differences(app, await inAssistant(source, quality))).toEqual([])
    },
    120_000,
  )

  it.each(refusals)(
    'refuses: %s',
    async (_name, source, message) => {
      const app = await inApp(source, 'full')
      expect(app).toMatchObject({ status: 'failed', message: expect.stringContaining(message) })
      expect(await inAssistant(source, 'full')).toEqual(app)
    },
    120_000,
  )
})
