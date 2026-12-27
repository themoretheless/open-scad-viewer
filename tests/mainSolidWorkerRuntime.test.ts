import { expect, it } from 'vitest'
import { createMainSolidWorkerHandler } from '../src/kernel/mainSolidWorkerRuntime'
import type {
  MainSolidExpectation,
  MainSolidJob,
  MainSolidResponse,
  MainSolidResults,
} from '../src/kernel/mainSolidProtocol'
import type { TrussModel } from '../src/kernel/trussAnalysis'

/** Result payload of a worker reply, typed by the job kind it answers. */
function resultOf<K extends keyof MainSolidResults>(message: MainSolidResponse | undefined, _kind: K) {
  return (message as { result?: unknown }).result as MainSolidResults[K]
}

it('rejects overlapping requests during initialization and recovers after typed errors', async () => {
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  const model: TrussModel = {
    nodesMm: [
      [0, 0, 0],
      [10, 0, 0],
    ],
    members: [{ nodes: [0, 1], youngMpa: 2000, areaMm2: 2 }],
    restrained: [
      [true, true, true],
      [false, true, true],
    ],
    forcesN: [
      [0, 0, 0],
      [100, 0, 0],
    ],
  }
  const first = handle({ version: 1, id: 1, job: { kind: 'truss', model } })
  await handle({ version: 1, id: 2, job: { kind: 'truss', model } })
  expect(messages[0]).toMatchObject({ version: 1, id: 2, kind: 'truss', ok: false, error: { code: 'CAD_BUSY' } })
  await first
  expect(messages[1]).toMatchObject({ version: 1, id: 1, kind: 'truss', ok: true, result: { freeDofs: 1 } })
  const unstable = {
    ...model,
    restrained: [
      [true, true, true],
      [false, false, false],
    ],
  }
  await handle({ version: 1, id: 3, job: { kind: 'truss', model: unstable } })
  expect(messages[2]).toMatchObject({
    id: 3,
    ok: false,
    error: { name: 'GeometryKernelError', code: 'TRUSS_SINGULAR' },
  })
  await handle({ version: 1, id: 4, job: { kind: 'truss', model } })
  expect(messages[3]).toMatchObject({ id: 4, ok: true, result: { freeDofs: 1 } })
  for (const malformed of [
    null,
    {},
    { version: 2, id: 5, job: { kind: 'truss', model } },
    { version: 1, id: -1, job: { kind: 'truss', model } },
    { version: 1, id: 5, job: { kind: 'unknown' } },
  ])
    await handle(malformed)
  expect(messages).toHaveLength(4)
})

it('runs contact inspection through the worker handler and warmed WASM', async () => {
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  const mesh = {
    positions: new Float64Array([0, 0, 0, 2, 0, 0, 0, 2, 0]),
    indices: new Uint32Array([0, 1, 2, 0, 1, 2]),
  }
  await handle({ version: 1, id: 1, job: { kind: 'meshContacts', mesh } })
  expect(messages[0]).toMatchObject({
    ok: true,
    kind: 'meshContacts',
    result: { contact: { triangles: [0, 1] }, scope: 'display-mesh-all-contacts', complete: true },
  })
  expect(mesh.indices.byteLength).toBe(24)
})

it('checks a mesh batch with per-object progress and strict report validation', async () => {
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const { createBoxMesh } = await import('../src/kernel/meshEditing')
  const messages: MainSolidResponse[] = [],
    progress: import('../src/kernel/mainSolidProtocol').MainSolidProgressMessage[] = []
  const handle = createMainSolidWorkerHandler(
    message => messages.push(message),
    message => progress.push(message),
  )
  const open = {
    positions: new Float64Array([0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 2]),
    indices: new Uint32Array([0, 2, 1, 0, 1, 3, 1, 2, 3]),
  }
  const box = createBoxMesh([2, 2, 2]),
    before = structuredClone({ open, box })
  const job = {
    kind: 'meshManifold' as const,
    objects: [
      { id: 'open', mesh: open },
      { id: 'box', mesh: box },
    ],
  }
  await handle({ version: 1, id: 1, job })
  expect(progress.map(message => message.progress)).toEqual([
    { phase: 'check', completed: 0, total: 2 },
    { phase: 'check', completed: 1, total: 2 },
  ])
  expect(messages).toHaveLength(1)
  expect(messages[0]).toMatchObject({
    ok: true,
    kind: 'meshManifold',
    result: [
      { id: 'open', report: { isManifold: false } },
      { id: 'box', report: { isManifold: true } },
    ],
  })
  if (messages[0].ok) {
    const expectation = mainSolidExpectation(job)
    expect(mainSolidResult(expectation, messages[0].result)).toBe(true)
    const malformed = structuredClone(
      messages[0].result,
    ) as import('../src/kernel/meshManifoldDefects').MeshManifoldEntry[]
    malformed[0].id = 'stale'
    expect(mainSolidResult(expectation, malformed)).toBe(false)
  }
  expect({ open, box }).toEqual(before)
  expect(open.indices.byteLength).toBe(36)
  expect(box.indices.byteLength).toBeGreaterThan(0)
})

it('runs staged Full mesh repair with protocol validation and immutable input', async () => {
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const messages: MainSolidResponse[] = [],
    progress: import('../src/kernel/mainSolidProtocol').MainSolidProgressMessage[] = []
  const handle = createMainSolidWorkerHandler(
    message => messages.push(message),
    message => progress.push(message),
  )
  const mesh = {
    positions: new Float64Array([0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 2]),
    indices: new Uint32Array([0, 2, 1, 0, 1, 3, 1, 2, 3]),
  }
  const before = structuredClone(mesh),
    job = { kind: 'meshRepair' as const, mesh }
  await handle({ version: 1, id: 1, job })
  expect(progress.map(message => message.progress)).toEqual([
    { phase: 'check', completed: 0, total: 3 },
    { phase: 'repair', completed: 1, total: 3 },
    { phase: 'verify', completed: 2, total: 3 },
  ])
  expect(messages).toHaveLength(1)
  expect(messages[0]).toMatchObject({
    ok: true,
    kind: 'meshRepair',
    result: { repair: { filledHoles: 1 }, after: { isManifold: true } },
  })
  if (messages[0].ok) expect(mainSolidResult(mainSolidExpectation(job), messages[0].result)).toBe(true)
  expect(mesh).toEqual(before)
  expect(mesh.positions.byteLength).toBe(96)
  expect(mesh.indices.byteLength).toBe(36)
})

it('runs manifold mesh Boolean with honest progress and strict result validation', async () => {
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const { createBoxMesh, transformMesh } = await import('../src/kernel/meshEditing')
  const messages: MainSolidResponse[] = [],
    progress: import('../src/kernel/mainSolidProtocol').MainSolidProgressMessage[] = []
  const handle = createMainSolidWorkerHandler(
    message => messages.push(message),
    message => progress.push(message),
  )
  const a = createBoxMesh([2, 2, 2]),
    b = transformMesh(createBoxMesh([2, 2, 2]), [1, 0, 0], 0, 1)
  const beforeA = structuredClone(a),
    beforeB = structuredClone(b),
    job = {
      kind: 'meshBoolean' as const,
      a,
      b,
      operation: 'union' as const,
      options: { weldEpsilonMm: 1e-4, relativeTolerance: 1e-7 },
    }
  await handle({ version: 1, id: 1, job })
  expect(progress.map(message => message.progress)).toEqual([{ phase: 'boolean', completed: 0, total: 1 }])
  expect(messages).toHaveLength(1)
  expect(messages[0]).toMatchObject({
    ok: true,
    kind: 'meshBoolean',
    result: {
      report: {
        operation: 'union',
        isManifold: true,
        weldEpsilonMm: 1e-4,
        relativeTolerance: 1e-7,
        toleranceMm: 3e-7,
        inputTriangles: [a.indices.length / 3, b.indices.length / 3],
      },
    },
  })
  if (messages[0].ok) {
    const expectation = mainSolidExpectation(job)
    expect(mainSolidResult(expectation, messages[0].result)).toBe(true)
    const malformed = structuredClone(messages[0].result) as import('../src/kernel/meshEditing').MeshBooleanResult
    malformed.report.outputTriangles++
    expect(mainSolidResult(expectation, malformed)).toBe(false)
  }
  expect(a).toEqual(beforeA)
  expect(b).toEqual(beforeB)
  expect(a.indices.byteLength).toBeGreaterThan(0)
  expect(b.indices.byteLength).toBeGreaterThan(0)
})

it('imports and Fully repairs a mesh in the worker with staged progress', async () => {
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const messages: MainSolidResponse[] = [],
    progress: import('../src/kernel/mainSolidProtocol').MainSolidProgressMessage[] = []
  const handle = createMainSolidWorkerHandler(
    message => messages.push(message),
    message => progress.push(message),
  )
  const source = ['v 0 0 0', 'v 1 0 0', 'v 0 1 0', 'v 0 0 1', 'f 1 3 2', 'f 1 2 4', 'f 2 3 4'].join('\n')
  const input = new TextEncoder().encode(source),
    before = input.slice(),
    job = { kind: 'meshImport' as const, fileName: 'open.obj', input, options: { weld: 1e-4, repair: 'full' as const } }
  await handle({ version: 1, id: 1, job })
  expect(progress.map(message => message.progress)).toEqual([
    { phase: 'decode', completed: 0, total: 5 },
    { phase: 'finalize', completed: 1, total: 5 },
    { phase: 'check', completed: 2, total: 5 },
    { phase: 'repair', completed: 3, total: 5 },
    { phase: 'verify', completed: 4, total: 5 },
  ])
  expect(messages).toHaveLength(1)
  expect(messages[0]).toMatchObject({
    ok: true,
    kind: 'meshImport',
    result: {
      format: 'obj',
      triangleCount: 4,
      manifold: { mode: 'full', repair: { filledHoles: 1 }, after: { isManifold: true } },
    },
  })
  if (messages[0].ok) {
    const expectation = mainSolidExpectation(job)
    expect(mainSolidResult(expectation, messages[0].result)).toBe(true)
    const malformed = structuredClone(messages[0].result) as import('../src/exchange/meshImport').ImportedMesh
    expect(mainSolidResult(expectation, { ...malformed, triangleCount: 3 })).toBe(false)
  }
  expect(input).toEqual(before)
  expect(input.byteLength).toBeGreaterThan(0)
})

it('converts a complete mesh in the worker with seven-stage progress and strict output validation', async () => {
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const messages: MainSolidResponse[] = [],
    progress: import('../src/kernel/mainSolidProtocol').MainSolidProgressMessage[] = []
  const handle = createMainSolidWorkerHandler(
    message => messages.push(message),
    message => progress.push(message),
  )
  const source = ['v 0 0 0', 'v 1 0 0', 'v 0 1 0', 'v 0 0 1', 'f 1 3 2', 'f 1 2 4', 'f 2 3 4'].join('\n')
  const input = new TextEncoder().encode(source),
    before = input.slice()
  const job = {
    kind: 'meshConvert' as const,
    fileName: 'open.obj',
    input,
    target: 'ply' as const,
    options: { weld: 1e-4, repair: 'full' as const },
  }
  await handle({ version: 1, id: 1, job })
  expect(progress.map(message => message.progress)).toEqual([
    { phase: 'decode', completed: 0, total: 7 },
    { phase: 'finalize', completed: 1, total: 7 },
    { phase: 'check', completed: 2, total: 7 },
    { phase: 'repair', completed: 3, total: 7 },
    { phase: 'verify', completed: 4, total: 7 },
    { phase: 'inspect', completed: 5, total: 7 },
    { phase: 'export', completed: 6, total: 7 },
  ])
  expect(messages).toHaveLength(1)
  expect(messages[0]).toMatchObject({
    ok: true,
    kind: 'meshConvert',
    result: {
      fileName: 'open.ply',
      format: 'ply',
      source: { fileName: 'open.obj', format: 'obj', byteLength: input.byteLength, triangleCount: 4 },
    },
  })
  if (messages[0].ok) {
    const expectation = mainSolidExpectation(job),
      result = messages[0].result as import('../src/exchange/meshConvert').MeshConvertResult
    expect(mainSolidResult(expectation, result)).toBe(true)
    expect(mainSolidResult(expectation, { ...result, fileName: 'stale.ply' })).toBe(false)
    expect(mainSolidResult(expectation, { ...result, source: { ...result.source, byteLength: 0 } })).toBe(false)
    expect(mainSolidResult(expectation, { ...result, data: new Uint8Array() })).toBe(false)
  }
  expect(input).toEqual(before)
  expect(input.byteLength).toBeGreaterThan(0)
})

it('exports an existing mesh in the worker with staged progress and strict validation', async () => {
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const { createBoxMesh } = await import('../src/kernel/meshEditing')
  const messages: MainSolidResponse[] = [],
    progress: import('../src/kernel/mainSolidProtocol').MainSolidProgressMessage[] = []
  const handle = createMainSolidWorkerHandler(
    message => messages.push(message),
    message => progress.push(message),
  )
  const mesh = createBoxMesh([2, 2, 2]),
    before = structuredClone(mesh)
  const job = { kind: 'meshExport' as const, mesh, target: 'ply' as const, options: {} }
  await handle({ version: 1, id: 1, job })
  expect(progress.map(message => message.progress)).toEqual([
    { phase: 'inspect', completed: 0, total: 2 },
    { phase: 'export', completed: 1, total: 2 },
  ])
  expect(messages).toHaveLength(1)
  expect(messages[0]).toMatchObject({
    ok: true,
    kind: 'meshExport',
    result: { extension: 'ply', mimeType: 'application/octet-stream' },
  })
  if (messages[0].ok) {
    const expectation = mainSolidExpectation(job),
      result = messages[0].result as import('../src/exchange/meshConvert').MeshExportArtifact
    expect(mainSolidResult(expectation, result)).toBe(true)
    expect(mainSolidResult(expectation, { ...result, extension: 'obj' })).toBe(false)
    expect(mainSolidResult(expectation, { ...result, data: new Uint8Array() })).toBe(false)
  }
  expect(mesh).toEqual(before)
  expect(mesh.indices.byteLength).toBeGreaterThan(0)
})

it('exports a complete scene through the same mesh job without detaching source buffers', async () => {
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const scene = {
    vertices: new Float32Array([0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 1]),
    indices: new Uint32Array([0, 1, 2]),
    transform: new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
  } as import('../src/core/mesh').MeshData
  const before = structuredClone(scene),
    messages: MainSolidResponse[] = []
  const handle = createMainSolidWorkerHandler(message => messages.push(message))
  const job = { kind: 'meshExport' as const, mesh: [scene], target: 'obj' as const, options: {} }
  await handle({ version: 1, id: 1, job })
  expect(messages).toHaveLength(1)
  expect(messages[0]).toMatchObject({ ok: true, kind: 'meshExport', result: { extension: 'obj' } })
  if (messages[0].ok) {
    const expectation = mainSolidExpectation(job)
    expect(expectation).toMatchObject({ vertices: 3, triangles: 1 })
    expect(mainSolidResult(expectation, messages[0].result)).toBe(true)
  }
  expect(scene).toEqual(before)
  expect(scene.vertices.byteLength).toBeGreaterThan(0)
  expect(scene.indices.byteLength).toBeGreaterThan(0)
})

it('extrudes a document in the worker without mutating its source', async () => {
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  const document = {
    version: 1 as const,
    sketches: [
      {
        id: 'profile',
        name: 'Profile',
        closed: true,
        points: [
          [0, 0],
          [10, 0],
          [10, 10],
          [0, 10],
        ],
      },
    ],
    bodies: [],
  }
  const before = JSON.stringify(document)
  await handle({
    version: 1,
    id: 1,
    job: {
      kind: 'extrusion',
      document,
      options: { sketchIds: ['profile'], height: 23, offset: 0, operation: 'new', targetId: '', id: 'created' },
    },
  })
  expect(messages[0]).toMatchObject({ ok: true, kind: 'extrusion', result: { bodies: [{ id: 'created' }] } })
  expect(JSON.stringify(document)).toBe(before)
})

it('uses the same exact revolve result for new, union and complete subtraction', async () => {
  const { inspectPolygonMesh } = await import('../src/kernel/geometry/polygon')
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  const document = {
    version: 1 as const,
    sketches: [
      {
        id: 'profile',
        name: 'Profile',
        closed: true,
        points: [
          [0, 0],
          [10, 0],
          [10, 10],
          [0, 10],
        ],
      },
    ],
    bodies: [],
  }
  const options = {
    sketchId: 'profile',
    axis: 'y' as const,
    offset: 0,
    angle: 360,
    segments: 32,
    geometry: 'exact' as const,
    operation: 'new' as const,
    targetId: '',
    id: 'revolved',
    name: 'Exact revolve',
    tessellation: 8,
  }
  await handle({ version: 1, id: 1, job: { kind: 'revolve', document, options } })
  expect(messages[0]).toMatchObject({ ok: true, kind: 'revolve' })
  const built = resultOf(messages[0], 'revolve')
  expect(built.bodies).toHaveLength(1)
  expect(inspectPolygonMesh(built.bodies[0].mesh).closed).toBe(true)
  const before = JSON.stringify(built)
  await handle({
    version: 1,
    id: 2,
    job: { kind: 'revolve', document: built, options: { ...options, operation: 'union', targetId: 'revolved' } },
  })
  expect(messages[1]).toMatchObject({ ok: true, result: { bodies: [{ id: 'revolved' }] } })
  await handle({
    version: 1,
    id: 3,
    job: { kind: 'revolve', document: built, options: { ...options, operation: 'difference', targetId: 'revolved' } },
  })
  expect(messages[2]).toMatchObject({ ok: true, result: { bodies: [] } })
  expect(JSON.stringify(built)).toBe(before)
})

it('splits a body in the worker, retaining its identity and source snapshot', async () => {
  const { extrudeDirectSketch } = await import('../src/app/directModeling')
  const { inspectPolygonMesh } = await import('../src/kernel/geometry/polygon')
  const sketch = {
    id: 's',
    name: 'Square',
    closed: true,
    points: [
      [0, 0],
      [10, 0],
      [10, 10],
      [0, 10],
    ] as [number, number][],
  }
  const document = { version: 1 as const, sketches: [sketch], bodies: [extrudeDirectSketch(sketch, 10, 'stock')] }
  const before = JSON.stringify(document),
    messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  await handle({
    version: 1,
    id: 1,
    job: {
      kind: 'bodyEdit',
      document,
      options: {
        operation: 'split',
        id: 'stock',
        face: 0,
        edges: [0],
        openings: [0],
        segments: 12,
        distance: 5,
        radius: 1,
        endRadius: 2,
        filletMode: 'constant',
        axis: 'z',
      },
    },
  })
  expect(messages[0]).toMatchObject({
    ok: true,
    kind: 'bodyEdit',
    result: { bodies: [{ id: 'stock' }, { id: 'preview-split' }] },
  })
  expect(resultOf(messages[0], 'bodyEdit').bodies.map(b => inspectPolygonMesh(b.mesh).signedVolumeMm3)).toEqual([
    500, 500,
  ])
  expect(JSON.stringify(document)).toBe(before)
})

it('computes profile difference and retained offset in the worker with holes and stable IDs', async () => {
  const { sampleCurve } = await import('../src/app/directSketchGeometry')
  const circle = { kind: 'circle' as const, center: [4, 3] as [number, number], radius: 1, start: 0, sweep: 360 }
  const document = {
    version: 1 as const,
    sketches: [
      {
        id: 'plate',
        name: 'Plate',
        closed: true,
        points: [
          [0, 0],
          [8, 0],
          [8, 6],
          [0, 6],
        ],
      },
      { id: 'hole', name: 'Hole', closed: true, analytic: circle, points: sampleCurve(circle) },
    ],
    bodies: [],
  }
  const options = {
    operation: 'profile-difference',
    id: 'plate',
    inputs: ['plate', 'hole'],
    distance: 0.5,
    end: 'end',
    cx: 0,
    cy: 0,
    radius: 1,
    start: 0,
    sweep: 360,
  }
  const before = JSON.stringify(document),
    messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  await handle({ version: 1, id: 1, job: { kind: 'profileEdit', document, options } })
  expect(messages[0]).toMatchObject({ ok: true, kind: 'profileEdit' })
  const result = resultOf(messages[0], 'profileEdit')
  expect(result.sketches).toHaveLength(1)
  expect(result.sketches[0].id).toBe('plate')
  expect(result.sketches[0].retainedProfile.loops).toHaveLength(2)
  expect(result.sketches[0].retainedProfile.areaMm2).toBeCloseTo(48 - Math.PI, 9)
  await handle({
    version: 1,
    id: 2,
    job: { kind: 'profileEdit', document: result, options: { ...options, operation: 'offset' } },
  })
  expect(messages[1]).toMatchObject({ ok: true })
  expect(resultOf(messages[1], 'profileEdit').sketches[0].retainedProfile.areaMm2).toBeCloseTo(62, 9)
  expect(JSON.stringify(document)).toBe(before)
})

it('returns profile gap diagnostics and the accepted contour through the worker protocol', async () => {
  const { mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const document = {
    version: 1 as const,
    sketches: [
      {
        id: 'a',
        name: 'A',
        closed: false,
        points: [
          [0, 0],
          [10, 0],
          [10, 10],
        ],
      },
      {
        id: 'b',
        name: 'B',
        closed: false,
        points: [
          [10, 10],
          [0, 10],
          [0, 0.005],
        ],
      },
    ],
    bodies: [],
  }
  const before = JSON.stringify(document),
    messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  for (const [i, tolerance] of [0.001, 0.01].entries())
    await handle({ version: 1, id: i + 1, job: { kind: 'profilePrepare', document, ids: ['a', 'b'], tolerance } })
  expect(messages[0]).toMatchObject({
    ok: true,
    kind: 'profilePrepare',
    result: { report: { accepted: false, reason: 'endpoint-topology' } },
  })
  expect(messages[1]).toMatchObject({
    ok: true,
    result: { report: { accepted: true, reason: 'accepted' }, document: { sketches: [{ id: 'a', closed: true }] } },
  })
  for (const response of messages) {
    expect(response.ok).toBe(true)
    if (response.ok) expect(mainSolidResult({ kind: 'profilePrepare' }, response.result)).toBe(true)
  }
  expect(JSON.stringify(document)).toBe(before)
})

it('returns validated NURBS refit certificates for curve and surface edits', async () => {
  const { createSolidNurbsCurve } = await import('../src/kernel/solidNurbs')
  const { mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const curve = createSolidNurbsCurve('curve')
  curve.curve.controlPoints = [
    [0, 0, 0],
    [1, 0, 0],
    [2, 0, 0],
    [3, 0, 0],
  ]
  const surface = {
    id: 'surface',
    name: 'Plane',
    segmentsU: 4,
    segmentsV: 4,
    surface: {
      degreeU: 2,
      degreeV: 2,
      knotsU: [0, 0, 0, 1, 1, 1],
      knotsV: [0, 0, 0, 1, 1, 1],
      controlPoints: Array.from({ length: 3 }, (_, i) => Array.from({ length: 3 }, (_, j) => [i, j, 0])),
      weights: Array.from({ length: 3 }, () => [1, 1, 1]),
    },
  }
  const document = { version: 1 as const, sketches: [], bodies: [], curves: [curve], surfaces: [surface] },
    before = JSON.stringify(document)
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  for (const [index, operation] of [
    'nurbs-reduce',
    'nurbs-rebuild',
    'nurbs-surface-reduce',
    'nurbs-surface-rebuild',
  ].entries()) {
    await handle({
      version: 1,
      id: index + 1,
      job: {
        kind: 'nurbsRefit',
        document,
        options: {
          operation,
          id: operation.includes('surface') ? 'surface' : 'curve',
          axis: 'v',
          degree: 1,
          controlCount: 6,
          maxError: 0.1,
        },
      },
    })
    const response = messages.at(-1)!
    expect(response).toMatchObject({ ok: true, result: { certificate: { accepted: true, rolledBack: false } } })
    if (response.ok) expect(mainSolidResult({ kind: 'nurbsRefit' }, response.result)).toBe(true)
  }
  expect(JSON.stringify(document)).toBe(before)
})

it('preserves the sweep refinement report on worker refusal and success', async () => {
  const { mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const curves = [
    {
      id: 'p',
      name: 'Profile',
      curve: {
        degree: 1,
        controlPoints: [
          [1, 0, 0],
          [1.2, 0, 0],
        ],
        weights: [1, 1],
        knots: [0, 0, 1, 1],
      },
    },
    {
      id: 'q',
      name: 'Path',
      curve: {
        degree: 2,
        controlPoints: [
          [1, 0, 0],
          [1, 1, 0],
          [0, 1, 0],
        ],
        weights: [1, Math.SQRT1_2, 1],
        knots: [0, 0, 0, 1, 1, 1],
      },
    },
  ]
  const document = { version: 1, sketches: [], bodies: [], curves },
    before = JSON.stringify(document)
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  for (const [i, sections] of [3, 32].entries()) {
    await handle({
      version: 1,
      id: i + 1,
      job: {
        kind: 'surfaceBuild',
        document,
        options: {
          kind: 'nurbs-sweep',
          ids: ['p', 'q'],
          id: 'surface',
          reversed: [],
          sweep: { mode: 'framed', normal: [0, 0, 1], sections, maxDeviation: 0.01 },
        },
      },
    })
    const response = messages.at(-1)!
    expect(response.ok).toBe(true)
    if (response.ok) {
      expect(mainSolidResult({ kind: 'surfaceBuild' }, response.result)).toBe(true)
      expect(resultOf(response, 'surfaceBuild').report.accepted).toBe(i === 1)
    }
  }
  expect(resultOf(messages[0], 'surfaceBuild').document).toBe(null)
  expect(resultOf(messages[1], 'surfaceBuild').document.surfaces[0].id).toBe('surface')
  expect(JSON.stringify(document)).toBe(before)
})

it('carries curve, surface and seam proof reports through the actual worker protocol', async () => {
  const { createSolidNurbsCurve } = await import('../src/kernel/solidNurbs')
  const { mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const a = createSolidNurbsCurve('a'),
    b = createSolidNurbsCurve('b')
  b.curve.controlPoints.forEach(p => (p[0] += 50))
  const surface = {
    degreeU: 3,
    degreeV: 3,
    knotsU: [0, 0, 0, 0, 1, 1, 1, 1],
    knotsV: [0, 0, 0, 0, 1, 1, 1, 1],
    controlPoints: Array.from({ length: 4 }, (_, i) =>
      Array.from({ length: 4 }, (_, j) => [i, j, 0.15 * i * i + 0.1 * i * j + 0.2 * j * j]),
    ),
    weights: Array.from({ length: 4 }, (_, i) =>
      Array.from({ length: 4 }, (_, j) => 1 + 0.03 * i + 0.02 * j + 0.01 * i * j),
    ),
  }
  const sa = { id: 'sa', name: 'A', surface, segmentsU: 4, segmentsV: 4 },
    sb = structuredClone(sa)
  sb.id = 'sb'
  sb.surface.controlPoints.forEach(row => row.forEach(p => (p[0] += 5)))
  const document = { version: 1, sketches: [], bodies: [], curves: [a, b], surfaces: [sa, sb] },
    before = JSON.stringify(document)
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  const options = {
    referenceBoundary: 'uMax',
    editedBoundary: 'uMin',
    order: 2,
    scale: 1,
    reverse: false,
    maxError: 1e-6,
  }
  const jobs = [
    { kind: 'curveMatch', args: [document, 'a', 'b', 'end', 'start', 1e-6] },
    { kind: 'surfaceMatch', args: [document, 'sa', 'sb', options] },
    { kind: 'seamPrepare', args: [document, 'sa', 'sb', options] },
  ]
  for (const [index, job] of jobs.entries()) {
    await handle({ version: 1, id: index + 1, job })
    const response = messages.at(-1)!
    expect(response).toMatchObject({ ok: true, result: { report: { accepted: true } } })
    if (response.ok) expect(mainSolidResult({ kind: job.kind } as MainSolidExpectation, response.result)).toBe(true)
  }
  expect(JSON.stringify(document)).toBe(before)
})

it('updates linked geometry in the scene worker preview without changing its source snapshot', async () => {
  const { extrudeDirectSketch } = await import('../src/app/directModeling')
  const sketch = {
    id: 's',
    name: 'Square',
    closed: true,
    points: [
      [0, 0],
      [10, 0],
      [10, 10],
      [0, 10],
    ] as [number, number][],
  }
  const document = { version: 1 as const, sketches: [sketch], bodies: [extrudeDirectSketch(sketch, 10, 'source')] },
    before = JSON.stringify(document)
  const options = {
    operation: 'instance-create',
    id: 'source',
    ids: ['source'],
    createdId: 'linked',
    x: 20,
    y: 0,
    z: 0,
    axis: 'z',
    angle: 0,
    scale: 1,
  }
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  await handle({ version: 1, id: 1, job: { kind: 'sceneEdit', document, options } })
  expect(messages[0]).toMatchObject({
    ok: true,
    result: { bodies: [{ id: 'source' }, { id: 'linked', instance: { sourceId: 'source' } }] },
  })
  const linked = resultOf(messages[0], 'sceneEdit'),
    original = JSON.stringify(linked)
  await handle({
    version: 1,
    id: 2,
    job: { kind: 'sceneEdit', document: linked, options: { ...options, operation: 'transform', x: 5 } },
  })
  const next = resultOf(messages[1], 'sceneEdit')
  const minX = (body: { mesh: { positions: ArrayLike<number> } }) =>
    Math.min(...Array.from(body.mesh.positions as ArrayLike<number>).filter((_, i) => i % 3 === 0))
  expect(minX(next.bodies[0])).toBeCloseTo(5)
  expect(minX(next.bodies[1])).toBeCloseTo(25)
  expect(next.bodies[1].instance.matrix[0][3]).toBe(20)
  expect(JSON.stringify(linked)).toBe(original)
  expect(JSON.stringify(document)).toBe(before)
})

it('builds a ruled solid loft in the worker with its requested identity', async () => {
  const { analyzeNurbsBrep } = await import('../src/kernel/geometry/brep')
  const points = [
    [0, 0],
    [10, 0],
    [10, 10],
    [0, 10],
  ]
  const document = {
      version: 1,
      sketches: [
        { id: 'a', name: 'A', closed: true, points },
        { id: 'b', name: 'B', closed: true, points, plane: { origin: [0, 0, 5], u: [1, 0, 0], v: [0, 1, 0] } },
      ],
      bodies: [],
    },
    before = JSON.stringify(document)
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  await handle({
    version: 1,
    id: 1,
    job: {
      kind: 'sceneEdit',
      document,
      options: {
        operation: 'loft',
        id: 'a',
        ids: ['a', 'b'],
        createdId: 'loft',
        x: 0,
        y: 0,
        z: 0,
        axis: 'z',
        angle: 0,
        scale: 1,
      },
    },
  })
  expect(messages[0]).toMatchObject({ ok: true, result: { bodies: [{ id: 'loft' }] } })
  expect(analyzeNurbsBrep(resultOf(messages[0], 'sceneEdit').bodies[0].brep).signedVolumeMm3).toBeCloseTo(500, 8)
  expect(JSON.stringify(document)).toBe(before)
})

it('returns Boolean documents already validated by the history parser, with linked instances resolved', async () => {
  const { createBrepBox, tessellateNurbsBrep } = await import('../src/kernel/geometry/brep')
  const { parseDirectDocument, serializeDirectDocument } = await import('../src/app/directModeling')
  const body = (id: string, min: number, max: number) => {
    const brep = createBrepBox([min, 0, 0], [max, 10, 10]),
      mesh = tessellateNurbsBrep(brep, 4)
    return { id, name: id, brep, mesh: { positions: mesh.positions, indices: mesh.indices } }
  }
  const link = {
    id: 'L',
    name: 'L',
    mesh: { positions: [], indices: [] },
    instance: {
      sourceId: 'C',
      matrix: [
        [1, 0, 0, 0],
        [0, 1, 0, 20],
        [0, 0, 1, 0],
        [0, 0, 0, 1],
      ],
    },
  }
  const document = parseDirectDocument(
    serializeDirectDocument({
      version: 1,
      sketches: [],
      bodies: [body('A', 0, 10), body('B', 5, 15), body('C', 30, 35), link],
    }),
  )
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  await handle({
    version: 1,
    id: 1,
    job: { kind: 'boolean', document, options: { operation: 'union', a: ['A'], b: ['B'], segments: 4, ru: false } },
  })
  const result = (messages[0] as Extract<MainSolidResponse, { ok: true }>).result as {
    document: import('../src/app/directModeling').DirectDocument
  }
  // The UI commits this through commitAsync without parsing it again on the main thread.
  expect(serializeDirectDocument(result.document)).toBe(
    serializeDirectDocument(parseDirectDocument(serializeDirectDocument(result.document))),
  )
  expect(result.document.bodies.find(b => b.id === 'L')!.mesh.positions.length).toBeGreaterThan(0)
})

it('runs exact Boolean groups in a worker with one anchor ID, empty results and immutable inputs', async () => {
  const { createBrepBox, tessellateNurbsBrep, analyzeNurbsBrep } = await import('../src/kernel/geometry/brep')
  const { mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const body = (id: string, min: number, max: number) => {
    const brep = createBrepBox([min, 0, 0], [max, 10, 10]),
      mesh = tessellateNurbsBrep(brep, 4)
    return { id, name: id, brep, mesh: { positions: mesh.positions, indices: mesh.indices } }
  }
  const document = {
    version: 1 as const,
    sketches: [],
    bodies: [body('A', 0, 10), body('B', 5, 15), body('C', 15, 20)],
  }
  const before = JSON.stringify(document),
    messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  const options = { operation: 'difference' as const, a: ['A'], b: ['B', 'C'], segments: 4, ru: false }
  await handle({ version: 1, id: 1, job: { kind: 'boolean', document, options } })
  expect(messages[0]).toMatchObject({
    ok: true,
    result: { resultId: 'A', exact: true, toleranceMm: 0, document: { bodies: [{ id: 'A' }] } },
  })
  const result = resultOf(messages[0], 'boolean')
  expect(result.document.bodies).toHaveLength(1)
  expect(analyzeNurbsBrep(result.document.bodies[0].brep).signedVolumeMm3).toBeCloseTo(500)
  expect(mainSolidResult({ kind: 'boolean' }, result)).toBe(true)
  expect(mainSolidResult({ kind: 'boolean' }, { ...result, resultId: 'missing' })).toBe(false)
  expect(mainSolidResult({ kind: 'boolean' }, { ...result, toleranceMm: NaN })).toBe(false)
  await handle({
    version: 1,
    id: 2,
    job: { kind: 'boolean', document, options: { ...options, operation: 'intersection', a: ['A'], b: ['C'] } },
  })
  expect(messages[1]).toMatchObject({ ok: true, result: { resultId: null, document: { bodies: [{ id: 'B' }] } } })
  expect(resultOf(messages[1], 'boolean').document.bodies).toHaveLength(1)
  await handle({ version: 1, id: 3, job: { kind: 'boolean', document, options: { ...options, b: ['A'] } } })
  expect(messages[2]).toMatchObject({ ok: false, error: { message: 'Each body must occur once, in either A or B.' } })
  expect(JSON.stringify(document)).toBe(before)
})

it('builds sketch corners and circular copies with stable IDs without mutating the request', async () => {
  const document = {
    version: 1 as const,
    sketches: [
      {
        id: 's',
        name: 'Square',
        closed: true,
        points: [
          [0, 0],
          [10, 0],
          [10, 10],
          [0, 10],
        ],
      },
    ],
    bodies: [],
  }
  const before = JSON.stringify(document),
    messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  const options = {
    operation: 'fillet' as const,
    id: 's',
    vertex: 0,
    radius: 2,
    count: 4,
    center: [0, 0] as [number, number],
    sweep: 360,
    copyIds: ['c1', 'c2', 'c3'],
  }
  await handle({ version: 1, id: 1, job: { kind: 'sketchEdit', document, options } })
  expect(messages[0]).toMatchObject({ ok: true, result: { sketches: [{ id: 's' }] } })
  const points = resultOf(messages[0], 'sketchEdit').sketches[0].points
  expect(points[0][0]).toBeCloseTo(0)
  expect(points[0][1]).toBeCloseTo(2)
  expect(points.at(-4)[0]).toBeCloseTo(2)
  expect(points.at(-4)[1]).toBeCloseTo(0)
  expect(points.length).toBeGreaterThan(4)
  await handle({
    version: 1,
    id: 2,
    job: { kind: 'sketchEdit', document, options: { ...options, operation: 'dogear' } },
  })
  expect(messages[1]).toMatchObject({ ok: true })
  await handle({
    version: 1,
    id: 3,
    job: { kind: 'sketchEdit', document, options: { ...options, operation: 'array' } },
  })
  const copies = resultOf(messages[2], 'sketchEdit').sketches
  expect(copies.map((s: { id: string }) => s.id)).toEqual(['s', 'c1', 'c2', 'c3'])
  expect(copies[1].points[1][0]).toBeCloseTo(0)
  expect(copies[1].points[1][1]).toBeCloseTo(10)
  await handle({ version: 1, id: 4, job: { kind: 'sketchEdit', document, options: { ...options, radius: 20 } } })
  expect(messages[3]).toMatchObject({
    ok: false,
    error: { message: 'Radius exceeds the adjacent edges. Use a smaller radius.' },
  })
  expect(JSON.stringify(document)).toBe(before)
})

it('keeps numeric sketch transforms in the support plane in the worker', async () => {
  const plane = { origin: [7, 8, 9], u: [0, 1, 0], v: [0, 0, 1] }
  const document = {
    version: 1 as const,
    sketches: [
      {
        id: 's',
        name: 'Sketch',
        closed: true,
        plane,
        points: [
          [0, 0],
          [10, 0],
          [10, 10],
          [0, 10],
        ],
      },
    ],
    bodies: [],
  }
  const before = JSON.stringify(document),
    messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  await handle({
    version: 1,
    id: 1,
    job: {
      kind: 'sceneEdit',
      document,
      options: {
        operation: 'sketch-transform',
        id: 's',
        ids: ['s'],
        createdId: '',
        x: 3,
        y: 4,
        z: 100,
        axis: 'z',
        angle: 0,
        scale: 1,
      },
    },
  })
  expect(messages[0]).toMatchObject({
    ok: true,
    result: {
      sketches: [
        {
          id: 's',
          plane,
          points: [
            [3, 4],
            [13, 4],
            [13, 14],
            [3, 14],
          ],
        },
      ],
    },
  })
  expect(JSON.stringify(document)).toBe(before)
})

it('edits a CV and its dependent bridge, and moves mesh vertices without changing the source', async () => {
  const { createSolidNurbsCurve } = await import('../src/kernel/solidNurbs')
  const { bridgeNurbsCurves } = await import('../src/app/directDimensions')
  const a = createSolidNurbsCurve('a'),
    b = createSolidNurbsCurve('b')
  b.curve.controlPoints = b.curve.controlPoints.map(p => [p[0] + 50, p[1], p[2]])
  const bridge = {
    id: 'bridge',
    name: 'Bridge',
    bridge: { sourceA: 'a', sourceB: 'b', endA: 'end' as const, endB: 'start' as const, tension: 1 },
    curve: bridgeNurbsCurves(a.curve, b.curve, 'end', 'start', 1),
  }
  const document = {
    version: 1 as const,
    sketches: [],
    bodies: [{ id: 'mesh', name: 'Mesh', mesh: { positions: [0, 0, 0, 1, 0, 0, 0, 1, 0], indices: [0, 1, 2] } }],
    curves: [a, b, bridge],
  }
  const before = JSON.stringify(document),
    messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message)),
    u = a.curve.controlPoints.length - 1
  const point: [number, number, number] = [31, 2, 3]
  await handle({
    version: 1,
    id: 1,
    job: { kind: 'pointEdit', document, options: { kind: 'cv', id: 'a', u, v: 0, point } },
  })
  expect(messages[0]).toMatchObject({ ok: true })
  const result = resultOf(messages[0], 'pointEdit')
  expect(result.curves[0].curve.controlPoints[u]).toEqual(point)
  expect(result.curves[2].curve.controlPoints[0]).toEqual(point)
  expect(result.curves[2].bridge).toEqual(bridge.bridge)
  await handle({
    version: 1,
    id: 2,
    job: {
      kind: 'pointEdit',
      document,
      options: { kind: 'vertices', id: 'mesh', indices: [0, 0, 2], delta: [2, 3, 4] },
    },
  })
  expect(messages[1]).toMatchObject({
    ok: true,
    result: { bodies: [{ id: 'mesh', mesh: { positions: [2, 3, 4, 1, 0, 0, 2, 4, 4] } }] },
  })
  expect(JSON.stringify(document)).toBe(before)
})

it('edits analytic circle/arc handles and sketch vertices in isolated worker snapshots', async () => {
  const { sampleCurve } = await import('../src/app/directSketchGeometry')
  const analytic = { kind: 'arc' as const, center: [2, 3] as [number, number], radius: 4, start: 0, sweep: 180 }
  const document = {
    version: 1 as const,
    sketches: [
      { id: 'arc', name: 'Arc', closed: false, analytic, points: sampleCurve(analytic) },
      {
        id: 'poly',
        name: 'Polyline',
        closed: false,
        points: [
          [0, 0],
          [10, 0],
        ],
      },
    ],
    bodies: [],
  }
  const before = JSON.stringify(document),
    messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  for (const [i, option] of [
    { kind: 'analytic-handle', id: 'arc', handle: 'radius', point: [2, 9] },
    { kind: 'analytic-handle', id: 'arc', handle: 'center', point: [5, 6] },
    { kind: 'analytic-handle', id: 'arc', handle: 'start', point: [2, 7] },
    { kind: 'analytic-handle', id: 'arc', handle: 'end', point: [2, -1] },
    { kind: 'sketch-vertex', id: 'poly', index: 1, point: [7, 8] },
  ].entries())
    await handle({ version: 1, id: i + 1, job: { kind: 'pointEdit', document, options: option } })
  expect(messages.every(m => m.ok)).toBe(true)
  const result = (i: number) => resultOf(messages[i], 'pointEdit')
  expect(result(0).sketches[0].analytic.radius).toBe(6)
  expect(result(1).sketches[0].analytic.center).toEqual([5, 6])
  expect(result(2).sketches[0].analytic).toMatchObject({ start: 90, sweep: 90 })
  expect(result(3).sketches[0].analytic.sweep).toBe(270)
  expect(result(4).sketches[1].points).toEqual([
    [0, 0],
    [7, 8],
  ])
  expect(JSON.stringify(document)).toBe(before)
})

it('runs native NURBS commands with stable identities and preserved knot/elevation geometry', async () => {
  const { createSolidNurbsCurve, createSolidNurbsSurface } = await import('../src/kernel/solidNurbs')
  const { evaluateNurbsCurve } = await import('../src/kernel/nurbsCurve')
  const { evaluateNurbsSurface } = await import('../src/kernel/nurbsSurface')
  const source = {
    version: 1 as const,
    sketches: [],
    bodies: [],
    curves: [createSolidNurbsCurve('curve')],
    surfaces: [createSolidNurbsSurface('surface')],
  }
  const snapshot = JSON.stringify(source),
    messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(m => messages.push(m))
  async function edit(options: Extract<MainSolidJob, { kind: 'nurbsEdit' }>['options']) {
    await handle({ version: 1, id: messages.length + 1, job: { kind: 'nurbsEdit', document: source, options } })
    const reply = messages.at(-1)!
    expect(reply.ok).toBe(true)
    return resultOf(reply, 'nurbsEdit')
  }
  for (const kind of ['knot', 'elevate']) {
    const d = await edit({ kind, id: 'curve', axis: 'curve', value: 0.4 })
    expect(d.curves[0].id).toBe('curve')
    for (const u of [0, 0.13, 0.4, 0.83, 1])
      evaluateNurbsCurve(d.curves[0].curve, u).point.forEach((x, i) =>
        expect(x).toBeCloseTo(evaluateNurbsCurve(source.curves[0].curve, u).point[i], 9),
      )
    for (const axis of ['u', 'v']) {
      const surface = await edit({ kind, id: 'surface', axis, value: 0.4 })
      for (const [u, v] of [
        [0, 0],
        [0.13, 0.72],
        [0.4, 0.4],
        [1, 1],
      ])
        evaluateNurbsSurface(surface.surfaces[0].surface, u, v).point.forEach((x, i) =>
          expect(x).toBeCloseTo(evaluateNurbsSurface(source.surfaces[0].surface, u, v).point[i], 9),
        )
    }
  }
  const extruded = await edit({ kind: 'extrude', id: 'curve', createdId: 'extruded' })
  expect(extruded.surfaces[1].id).toBe('extruded')
  expect(extruded.curves).toEqual(source.curves)
  const iso = await edit({ kind: 'iso', id: 'surface', axis: 'u', value: 0.4, createdId: 'iso' })
  expect(iso.curves[1].id).toBe('iso')
  for (const t of [0, 0.3, 1])
    evaluateNurbsCurve(iso.curves[1].curve, t).point.forEach((x, i) =>
      expect(x).toBeCloseTo(evaluateNurbsSurface(source.surfaces[0].surface, 0.4, t).point[i], 9),
    )
  const trimmed = await edit({ kind: 'trim', id: 'surface', bounds: [0.2, 0.8, 0.1, 0.9] })
  expect(trimmed.surfaces[0].id).toBe('surface')
  expect(evaluateNurbsSurface(trimmed.surfaces[0].surface, 0.2, 0.9)).toMatchObject({
    domainU: [0.2, 0.8],
    domainV: [0.1, 0.9],
  })
  for (const [u, v] of [
    [0.2, 0.1],
    [0.45, 0.65],
    [0.8, 0.9],
  ])
    evaluateNurbsSurface(trimmed.surfaces[0].surface, u, v).point.forEach((x, i) =>
      expect(x).toBeCloseTo(evaluateNurbsSurface(source.surfaces[0].surface, u, v).point[i], 9),
    )
  for (const id of ['curve', 'surface']) {
    const baked = await edit({ kind: 'bake', id, createdId: 'baked' })
    expect((id === 'curve' ? baked.sketches : baked.bodies)[0].id).toBe('baked')
  }
  await handle({
    version: 1,
    id: 99,
    job: { kind: 'nurbsEdit', document: source, options: { kind: 'extrude', id: 'curve', createdId: 'surface' } },
  })
  expect(messages.at(-1)).toMatchObject({
    ok: false,
    error: { message: 'A new NURBS result needs a unique identity.' },
  })
  expect(JSON.stringify(source)).toBe(snapshot)
})

it('creates a dependent bridge and runs B-rep properties/detail in the worker', async () => {
  const { createSolidNurbsCurve } = await import('../src/kernel/solidNurbs')
  const { evaluateNurbsCurve } = await import('../src/kernel/nurbsCurve')
  const { createBrepBox, tessellateNurbsBrep } = await import('../src/kernel/geometry/brep')
  const { mainSolidResult, mainSolidExpectation } = await import('../src/kernel/mainSolidProtocol')
  const a = createSolidNurbsCurve('a'),
    b = createSolidNurbsCurve('b')
  b.curve.controlPoints.forEach(p => (p[0] += 60))
  const brep = createBrepBox([0, 0, 0], [10, 20, 30]),
    mesh = tessellateNurbsBrep(brep, 2)
  const source = {
    version: 1 as const,
    curves: [a, b],
    sketches: [],
    bodies: [{ id: 'box', name: 'Box', brep, mesh: { positions: mesh.positions, indices: mesh.indices } }],
  }
  const snapshot = JSON.stringify(source),
    messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(m => messages.push(m))
  await handle({
    version: 1,
    id: 1,
    job: {
      kind: 'nurbsEdit',
      document: source,
      options: { kind: 'bridge', id: 'a', otherId: 'b', endA: 'end', endB: 'start', tension: 1, createdId: 'bridge' },
    },
  })
  expect(messages[0]).toMatchObject({
    ok: true,
    result: { curves: [{ id: 'a' }, { id: 'b' }, { id: 'bridge', bridge: { sourceA: 'a', sourceB: 'b' } }] },
  })
  const bridge = resultOf(messages[0], 'nurbsEdit').curves[2].curve
  expect(evaluateNurbsCurve(bridge, 0).point).toEqual(evaluateNurbsCurve(a.curve, 1).point)
  expect(evaluateNurbsCurve(bridge, 1).point).toEqual(evaluateNurbsCurve(b.curve, 0).point)
  const job = { kind: 'brepTool' as const, document: source, options: { kind: 'mass' as const, id: 'box' } }
  await handle({ version: 1, id: 2, job })
  expect(messages[1]).toMatchObject({ ok: true, result: { kind: 'mass', id: 'box' } })
  expect(resultOf(messages[1], 'brepTool').mass.signedVolumeMm3).toBeCloseTo(6000, 7)
  expect(resultOf(messages[1], 'brepTool').mass.surfaceAreaMm2).toBeCloseTo(2200, 7)
  const result = resultOf(messages[1], 'brepTool'),
    expectation = mainSolidExpectation(job)
  expect(mainSolidResult(expectation, result)).toBe(true)
  expect(mainSolidResult(expectation, { ...result, id: 'wrong' })).toBe(false)
  expect(mainSolidResult(expectation, { ...result, mass: { ...result.mass, centroid: [NaN, 0, 0] } })).toBe(false)
  const boundsJob = { ...job, options: { kind: 'massBounds' as const, id: 'box' } }
  await handle({ version: 1, id: 5, job: boundsJob })
  const proven = resultOf(messages[2], 'brepTool')
  if (proven.kind !== 'massBounds') throw Error('Expected proven mass bounds')
  const { signedVolumeMm3: volume, surfaceAreaMm2: area } = proven.bounds
  expect(proven.bounds).toMatchObject({ withinTolerance: true, joints: 0, audit: { selfIntersectionComplete: false } })
  expect(volume.lower <= 6000 && 6000 <= volume.upper && area.lower <= 2200 && 2200 <= area.upper).toBe(true)
  const boundsExpectation = mainSolidExpectation(boundsJob)
  expect(mainSolidResult(boundsExpectation, proven)).toBe(true)
  const swapped = { ...proven.bounds, signedVolumeMm3: { lower: 2, upper: 1 } }
  expect(mainSolidResult(boundsExpectation, { ...proven, bounds: swapped })).toBe(false)
  await handle({ version: 1, id: 3, job: { ...job, options: { kind: 'mesh', id: 'box', segments: 8 } } })
  expect(messages[3]).toMatchObject({ ok: true, result: { kind: 'mesh', document: { bodies: [{ id: 'box', brep }] } } })
  const displayJob = { ...job, options: { kind: 'display' as const, id: 'box', offset: 5, normal: [0, 0, 1] } }
  await handle({ version: 1, id: 4, job: displayJob })
  expect(messages[4]).toMatchObject({
    ok: true,
    result: { kind: 'display', diagnostics: { report: { boundaryEdges: 0, nonManifoldEdges: 0 } } },
  })
  expect(mainSolidResult(mainSolidExpectation(displayJob), resultOf(messages[4], 'brepTool'))).toBe(true)
  expect(resultOf(messages[4], 'brepTool').diagnostics.section.contours.length).toBeGreaterThan(0)
  expect(JSON.stringify(source)).toBe(snapshot)
})

it('restores compact linked geometry through the authoritative document parser', async () => {
  const { emptyDirectDocument, serializeDirectDocument, parseDirectDocument } =
    await import('../src/app/directModeling')
  const { createSolidInstance } = await import('../src/kernel/solidInstances')
  const { createBrepBox, tessellateNurbsBrep } = await import('../src/kernel/geometry/brep')
  const { stringifyMeshJson } = await import('../src/exchange/meshJson')
  const source = emptyDirectDocument(),
    brep = createBrepBox([0, 0, 0], [2, 3, 4])
  source.bodies.push({ id: 'source', name: 'Source', brep, mesh: tessellateNurbsBrep(brep, 1) })
  const doc = createSolidInstance(source, 'source', 'linked', [
    [1, 0, 0, 10],
    [0, 1, 0, 0],
    [0, 0, 1, 0],
    [0, 0, 0, 1],
  ])
  const text = serializeDirectDocument(doc),
    messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  await handle({ version: 1, id: 1, job: { kind: 'restoreDocument', text } })
  const response = messages.at(-1)!
  expect(response.ok).toBe(true)
  if (response.ok) expect(stringifyMeshJson(response.result)).toBe(stringifyMeshJson(parseDirectDocument(text)))
  await handle({ version: 1, id: 2, job: { kind: 'restoreDocument', text: '{"version":1,"bodies":[{}]}' } })
  expect(messages.at(-1)).toMatchObject({ id: 2, kind: 'restoreDocument', ok: false })
})

it('answers consecutive restores from the resident base with the same documents as a cold parse', async () => {
  const { emptyDirectDocument, serializeDirectDocument, parseDirectDocument } =
    await import('../src/app/directModeling')
  const { createSolidInstance } = await import('../src/kernel/solidInstances')
  const { createBrepBox, tessellateNurbsBrep } = await import('../src/kernel/geometry/brep')
  const { applyDirectDocumentDelta, isDirectDocumentDelta } = await import('../src/kernel/directDocumentDelta')
  const { stringifyMeshJson } = await import('../src/exchange/meshJson')
  const seed = emptyDirectDocument(),
    brep = createBrepBox([0, 0, 0], [2, 3, 4])
  seed.bodies.push({ id: 'source', name: 'Source', brep, mesh: tessellateNurbsBrep(brep, 1) })
  const a = parseDirectDocument(
    serializeDirectDocument(
      createSolidInstance(seed, 'source', 'linked', [
        [1, 0, 0, 10],
        [0, 1, 0, 0],
        [0, 0, 1, 0],
        [0, 0, 0, 1],
      ]),
    ),
  )
  const renamed = structuredClone(a)
  renamed.bodies[0]!.name = 'Renamed'
  const moved = structuredClone(a)
  moved.bodies[1]!.instance!.matrix[1]![3] = 7
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  let published = a,
    id = 1
  for (const target of [renamed, a, moved, a]) {
    const text = serializeDirectDocument(target),
      base = serializeDirectDocument(published)
    await handle({ version: 1, id: id++, job: { kind: 'restoreDocument', text, base } })
    const response = messages.at(-1)!
    expect(response.ok).toBe(true)
    if (!response.ok) return
    const wire = structuredClone(response.result) as unknown
    published = isDirectDocumentDelta(wire) ? applyDirectDocumentDelta(published, wire)! : (wire as typeof a)
    expect(stringifyMeshJson(published)).toBe(stringifyMeshJson(parseDirectDocument(text)))
  }
})

it('answers worker commits against the published state as deltas equal to a cold parse', async () => {
  const { emptyDirectDocument, serializeDirectDocument, parseDirectDocument } =
    await import('../src/app/directModeling')
  const { createSolidInstance } = await import('../src/kernel/solidInstances')
  const { createBrepBox, tessellateNurbsBrep } = await import('../src/kernel/geometry/brep')
  const { applyDirectDocumentDelta, isDirectDocumentDelta } = await import('../src/kernel/directDocumentDelta')
  const { stringifyMeshJson } = await import('../src/exchange/meshJson')
  const seed = emptyDirectDocument(),
    brep = createBrepBox([0, 0, 0], [2, 3, 4])
  seed.bodies.push({ id: 'source', name: 'Source', brep, mesh: tessellateNurbsBrep(brep, 1) })
  const a = parseDirectDocument(
    serializeDirectDocument(
      createSolidInstance(
        createSolidInstance(seed, 'source', 'one', [
          [1, 0, 0, 10],
          [0, 1, 0, 0],
          [0, 0, 1, 0],
          [0, 0, 0, 1],
        ]),
        'source',
        'two',
        [
          [1, 0, 0, 20],
          [0, 1, 0, 0],
          [0, 0, 1, 0],
          [0, 0, 0, 1],
        ],
      ),
    ),
  )
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  let published = a,
    id = 1
  // Like `DirectHistory.commitPayload`, a payload keeps the geometry of an instance it cannot vouch
  // for (here the moved one), so it is not the canonical snapshot text; the next commit names the
  // canonical text of the published result as its base.
  for (const [edit, keep] of [
    [
      (d: typeof a) => {
        d.bodies[0]!.name = 'Renamed'
      },
      '',
    ],
    [
      (d: typeof a) => {
        d.bodies[2]!.instance!.matrix[1]![3] = 5
      },
      'two',
    ],
    [
      (d: typeof a) => {
        d.bodies[1]!.name = 'One'
      },
      '',
    ],
  ] as const) {
    const next = structuredClone(published)
    edit(next)
    const text = stringifyMeshJson({
        ...next,
        bodies: next.bodies.map(body => {
          if (!body.instance || body.id === keep) return body
          const { mesh: _m, brep: _b, ...linked } = body
          return linked
        }),
      }),
      base = serializeDirectDocument(published)
    await handle({ version: 1, id: id++, job: { kind: 'restoreDocument', text, base } })
    const response = messages.at(-1)!
    expect(response.ok).toBe(true)
    if (!response.ok) return
    const wire = structuredClone(response.result) as unknown
    expect(isDirectDocumentDelta(wire)).toBe(true)
    const rebuilt = applyDirectDocumentDelta(published, wire)!
    expect(stringifyMeshJson(rebuilt)).toBe(stringifyMeshJson(parseDirectDocument(text)))
    // Unchanged objects are the published ones.
    for (const body of rebuilt.bodies) {
      const before = published.bodies.find(b => b.id === body.id)!
      if (stringifyMeshJson(before) === stringifyMeshJson(body)) expect(body).toBe(before)
    }
    published = rebuilt
  }
})

it('prepares transferable display buffers without detaching request geometry', async () => {
  const mesh = { positions: new Float64Array([0, 0, 0, 1, 0, 0, 0, 1, 0]), indices: new Uint32Array([0, 1, 2]) }
  let received: MainSolidResponse | undefined,
    transferred = 0
  const handle = createMainSolidWorkerHandler((message, buffers = []) => {
    transferred = buffers.length
    received = structuredClone(message, { transfer: buffers })
  })
  await handle({ version: 1, id: 1, job: { kind: 'displayMesh', mesh, segments: 12 } })
  expect(received).toMatchObject({ kind: 'displayMesh', ok: true, result: { map: null, normals: [[0, 0, 1]] } })
  expect(transferred).toBe(2)
  expect(mesh.positions.byteLength).toBe(72)
  expect(mesh.indices.byteLength).toBe(12)
})

it('imports RushGraph definitions into a validated document without mutating or detaching its source', async () => {
  const { readFileSync } = await import('node:fs')
  const { emptyDirectDocument, extrudeDirectSketch } = await import('../src/app/directModeling')
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const document = emptyDirectDocument(),
    text = readFileSync('tests/fixtures/solid-rush-import.json', 'utf8')
  document.bodies.push(
    extrudeDirectSketch(
      {
        id: 'profile',
        name: 'Profile',
        closed: true,
        points: [
          [0, 0],
          [2, 0],
          [2, 3],
          [0, 3],
        ],
      },
      4,
      'existing',
    ),
  )
  const snapshot = JSON.stringify(document),
    messages: MainSolidResponse[] = []
  const handle = createMainSolidWorkerHandler((message, buffers = []) =>
    messages.push(structuredClone(message, { transfer: buffers })),
  )
  const job = { kind: 'rushGraphImport' as const, document, text, group: 'Imported' }
  await handle({ version: 1, id: 1, job })
  const response = messages[0]
  expect(response.ok).toBe(true)
  if (response.ok) {
    expect(mainSolidResult(mainSolidExpectation(job), response.result)).toBe(true)
    expect(response.result).toMatchObject({
      curves: [{ name: 'path', group: 'Imported' }],
      surfaces: [{ name: 'skin', group: 'Imported' }],
    })
  }
  expect(JSON.stringify(document)).toBe(snapshot)
  expect(document.bodies[0].mesh.positions.byteLength).toBeGreaterThan(0)
  await handle({ version: 1, id: 2, job: { ...job, text: '{"language":"rush/nurbs-1"}' } })
  expect(messages[1]).toMatchObject({ ok: false, kind: 'rushGraphImport' })
})

it('measures vertices and curvature in the worker and validates numeric response shapes', async () => {
  const { createBrepCylinder, tessellateNurbsBrep } = await import('../src/kernel/geometry/brep')
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const brep = createBrepCylinder(3, 5),
    body = { id: 'c', name: 'Cylinder', brep, mesh: tessellateNurbsBrep(brep, 2) }
  const edge = brep.edges.findIndex(e => e.curve.degree === 2),
    messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(m => messages.push(m))
  const vertexJob = { kind: 'measureVertices' as const, a: body, indexA: 0, b: body, indexB: 0 },
    edgeJob = { kind: 'measureEdge' as const, body, edge, parameter: 0.25 }
  await handle({ version: 1, id: 1, job: vertexJob })
  await handle({ version: 1, id: 2, job: edgeJob })
  expect(messages[0]).toMatchObject({ ok: true, result: { distanceMm: 0 } })
  expect(messages[1].ok).toBe(true)
  if (messages[1].ok) {
    const r = messages[1].result as import('../src/kernel/solidMeasurements').CurveMeasurement
    expect(r.radiusMm).toBeCloseTo(3, 8)
    expect(mainSolidResult(mainSolidExpectation(edgeJob), r)).toBe(true)
    expect(mainSolidResult(mainSolidExpectation(edgeJob), { ...r, radiusMm: -1 })).toBe(false)
  }
  expect(
    mainSolidResult(mainSolidExpectation(vertexJob), {
      a: [0, 0, 0],
      b: [1, 0, 0],
      deltaMm: [1, 0, 0],
      distanceMm: NaN,
    }),
  ).toBe(false)
  await handle({ version: 1, id: 3, job: { ...vertexJob, indexA: 999 } })
  expect(messages[2]).toMatchObject({ ok: false })
})

it('returns validated manifold metrics through the worker protocol', async () => {
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const mesh = {
    positions: new Float64Array([0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]),
    indices: new Uint32Array([0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3]),
  }
  const job = { kind: 'manifoldMetrics' as const, mesh },
    messages: MainSolidResponse[] = []
  await createMainSolidWorkerHandler(message => messages.push(message))({ version: 1, id: 1, job })
  expect(messages[0]).toMatchObject({
    ok: true,
    kind: 'manifoldMetrics',
    result: {
      vertexCount: 4,
      triangleCount: 4,
      edgeCount: 6,
      eulerCharacteristic: 2,
      componentCount: 1,
      watertight: true,
    },
  })
  if (!messages[0].ok) throw Error('Manifold metrics failed')
  const result = messages[0].result as import('../src/kernel/geometry/manifoldAnalysis').KernelManifoldMetrics
  expect(result.signedVolume).toBeCloseTo(1 / 6, 10)
  expect(result.surfaceArea).toBeCloseTo((3 + Math.sqrt(3)) / 2, 10)
  expect(result.components[0].genus).toBe(0)
  expect(mainSolidResult(mainSolidExpectation(job), result)).toBe(true)
  expect(mainSolidResult(mainSolidExpectation(job), { ...result, signedVolume: NaN })).toBe(false)
  expect(
    mainSolidResult(mainSolidExpectation(job), { ...result, components: [{ ...result.components[0], genus: -1 }] }),
  ).toBe(false)
})

it('reports sampled surface boundaries through the worker with bounded result validation', async () => {
  const { readFileSync } = await import('node:fs')
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const fixture = JSON.parse(readFileSync('tests/fixtures/solid-surface-boundary.json', 'utf8'))
  const job = {
    kind: 'surfaceBoundary' as const,
    a: fixture.surfaces[0].surface,
    b: fixture.surfaces[1].surface,
    options: {
      boundaryA: 'uMax' as const,
      boundaryB: 'uMin' as const,
      reverse: false,
      samples: 65,
      toleranceMm: 0.01,
      angleToleranceDeg: 1,
    },
  }
  const before = JSON.stringify(job),
    messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(m => messages.push(m))
  await handle({ version: 1, id: 1, job })
  expect(messages[0]).toMatchObject({
    ok: true,
    result: { samplingOnly: true, maxGapMm: 0.25, maxTangentPlaneAngleDeg: 0, sampledWithinTolerance: false },
  })
  if (messages[0].ok) {
    const result = messages[0].result as import('../src/kernel/solidSurfaceDiagnostics').SurfaceBoundaryReport
    expect(mainSolidResult(mainSolidExpectation(job), result)).toBe(true)
    expect(mainSolidResult(mainSolidExpectation(job), { ...result, samples: result.samples.slice(1) })).toBe(false)
    expect(mainSolidResult(mainSolidExpectation(job), { ...result, maxGapMm: Infinity })).toBe(false)
    expect(mainSolidResult(mainSolidExpectation(job), { ...result, worstGapSample: 65 })).toBe(false)
  }
  expect(JSON.stringify(job)).toBe(before)
  await handle({ version: 1, id: 2, job: { ...job, options: { ...job.options, samples: 1 } } })
  expect(messages[1]).toMatchObject({ ok: false, kind: 'surfaceBoundary' })
})

it('tessellates surface display into owned transferable buffers and rejects malformed meshes', async () => {
  const { createSolidNurbsSurface, tessellateSolidNurbsSurface } = await import('../src/kernel/solidNurbs')
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const item = createSolidNurbsSurface('surface'),
    before = JSON.stringify(item),
    messages: MainSolidResponse[] = []
  let transferred = 0
  const handle = createMainSolidWorkerHandler((message, buffers = []) => {
    transferred = buffers.length
    messages.push(structuredClone(message, { transfer: buffers }))
  })
  const job = { kind: 'surfaceMesh' as const, item }
  await handle({ version: 1, id: 1, job })
  expect(messages[0]).toMatchObject({ ok: true, kind: 'surfaceMesh' })
  expect(transferred).toBe(2)
  if (messages[0].ok) {
    expect(messages[0].result).toEqual(tessellateSolidNurbsSurface(item))
    expect(mainSolidResult(mainSolidExpectation(job), messages[0].result)).toBe(true)
    expect(mainSolidResult(mainSolidExpectation(job), { positions: [0, 0, 0], indices: [0, 1, 2] })).toBe(false)
    expect(mainSolidResult(mainSolidExpectation(job), { positions: [NaN, 0, 0], indices: [] })).toBe(false)
  }
  expect(JSON.stringify(item)).toBe(before)
})

it('samples retained profile loops in the worker without changing rational geometry', async () => {
  const { authorBrepProfile } = await import('../src/kernel/geometry/brepProfile')
  const { retainedProfileDisplay } = await import('../src/app/retainedSketchProfile')
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const { SolidProfileDisplayQueue } = await import('../src/kernel/solidProfileDisplayQueue')
  const profile = authorBrepProfile({ kind: 'circle', radius: 7 }),
    before = JSON.stringify(profile)
  const job = { kind: 'profileDisplay' as const, profile },
    messages: MainSolidResponse[] = []
  await createMainSolidWorkerHandler(m => messages.push(m))({ version: 1, id: 1, job })
  expect(messages[0]).toMatchObject({ ok: true, kind: 'profileDisplay' })
  if (!messages[0].ok) throw Error('Worker failed')
  const result = messages[0].result as [number, number][][]
  expect(result).toEqual(retainedProfileDisplay(profile))
  expect(JSON.stringify(profile)).toBe(before)
  const expectation = mainSolidExpectation(job)
  expect(mainSolidResult(expectation, result)).toBe(true)
  expect(mainSolidResult(expectation, [result[0].slice(1)])).toBe(false)
  const malformed = structuredClone(result)
  malformed[0][0][0] = NaN
  expect(mainSolidResult(expectation, malformed)).toBe(false)
  let resolve!: (r: typeof result) => void,
    runs = 0,
    cancels = 0
  const queue = new SolidProfileDisplayQueue({
    run: () => {
      runs++
      return new Promise(r => (resolve = r))
    },
    cancel: () => {
      cancels++
    },
  })
  const item = { id: 'p', profile },
    pending = queue.prepare([item])
  queue.cancel()
  resolve(result)
  expect(await pending).toEqual({ changed: false, errors: [] })
  expect(queue.get(item)).toBeUndefined()
  const retry = queue.prepare([item, { ...item, id: 'copy' }])
  resolve(result)
  expect((await retry).changed).toBe(true)
  expect(runs).toBe(2)
  expect(cancels).toBeGreaterThan(1)
  expect(queue.get(item)).toEqual(result)
  await queue.prepare([item])
  expect(runs).toBe(2)
  const edited = { id: 'p', profile: authorBrepProfile({ kind: 'circle', radius: 9 }) }
  expect(queue.get(edited)).toBeUndefined()
  const changed = queue.prepare([edited])
  edited.profile.toleranceMm *= 2
  resolve(result)
  await changed
  expect(queue.get(edited)).toBeUndefined()
})

it('samples rational curve display in a cancellable queue with exact input keys', async () => {
  const { createSolidNurbsCurve, sampleSolidNurbsCurve } = await import('../src/kernel/solidNurbs')
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const { SolidCurveDisplayQueue } = await import('../src/kernel/solidCurveDisplayQueue')
  const item = createSolidNurbsCurve('curve'),
    before = JSON.stringify(item)
  const job = { kind: 'curveDisplay' as const, curve: item.curve },
    messages: MainSolidResponse[] = []
  await createMainSolidWorkerHandler(m => messages.push(m))({ version: 1, id: 1, job })
  expect(messages[0]).toMatchObject({ ok: true, kind: 'curveDisplay' })
  if (!messages[0].ok) throw Error('Worker failed')
  const result = messages[0].result as number[][]
  expect(result).toEqual(sampleSolidNurbsCurve(item.curve))
  expect(JSON.stringify(item)).toBe(before)
  const expectation = mainSolidExpectation(job)
  expect(mainSolidResult(expectation, result)).toBe(true)
  expect(mainSolidResult(expectation, result.slice(1))).toBe(false)
  const malformed = structuredClone(result)
  malformed[0][0] = Infinity
  expect(mainSolidResult(expectation, malformed)).toBe(false)
  expect(
    mainSolidResult(
      expectation,
      result.map(p => [...p, 0]),
    ),
  ).toBe(false)
  let resolve!: (r: typeof result) => void,
    runs = 0
  const queue = new SolidCurveDisplayQueue({
    run: () => {
      runs++
      return new Promise(r => (resolve = r))
    },
    cancel: () => {},
  })
  const pending = queue.prepare([item])
  queue.cancel()
  resolve(result)
  expect(await pending).toEqual({ changed: false, errors: [] })
  expect(queue.get(item)).toBeUndefined()
  const retry = queue.prepare([item, { ...item, id: 'copy' }])
  resolve(result)
  expect((await retry).changed).toBe(true)
  await queue.prepare([item])
  expect(runs).toBe(2)
  const edited = structuredClone(item)
  edited.curve.controlPoints[0][0] += 1
  expect(queue.get(edited)).toBeUndefined()
  const changed = queue.prepare([edited])
  edited.curve.controlPoints[0][0] += 1
  resolve(result)
  await changed
  expect(queue.get(edited)).toBeUndefined()
  const tiny = new SolidCurveDisplayQueue({ run: async () => result, cancel: () => {} }, 1, 1)
  expect((await tiny.prepare([item])).errors[0].id).toBe(item.id)
})

it('prepares mesh topology in the worker and rejects invalid picking indices', async () => {
  const { solidTopology } = await import('../src/app/directSolidTools')
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const { createBrepBox, tessellateNurbsBrep } = await import('../src/kernel/geometry/brep')
  const mesh = tessellateNurbsBrep(createBrepBox([0, 0, 0], [10, 12, 14]), 2),
    before = structuredClone(mesh)
  const job = { kind: 'topology' as const, mesh },
    messages: MainSolidResponse[] = []
  await createMainSolidWorkerHandler(m => messages.push(m))({ version: 1, id: 1, job })
  expect(messages[0]).toMatchObject({ ok: true, kind: 'topology' })
  if (!messages[0].ok) throw Error('Topology failed')
  const result = messages[0].result as ReturnType<typeof solidTopology>,
    expectation = mainSolidExpectation(job)
  expect(result).toEqual(solidTopology(mesh))
  expect(mesh).toEqual(before)
  expect(mainSolidResult(expectation, result)).toBe(true)
  const bad = structuredClone(result)
  bad.faces[0].triangles.push(bad.faces[0].triangles[0])
  expect(mainSolidResult(expectation, bad)).toBe(false)
  const edge = structuredClone(result)
  edge.edges[0].faces[0] = result.faces.length
  expect(mainSolidResult(expectation, edge)).toBe(false)
  const vertex = structuredClone(result)
  vertex.faces[0].vertices[0] = mesh.positions.length / 3
  expect(mainSolidResult(expectation, vertex)).toBe(false)
  const normal = structuredClone(result)
  normal.faces[0].normal[0] = NaN
  expect(mainSolidResult(expectation, normal)).toBe(false)
  const flat = { positions: new Float64Array([0, 0, 0, 1, 0, 0, 2, 0, 0]), indices: new Uint32Array([0, 1, 2]) }
  await createMainSolidWorkerHandler(m => messages.push(m))({
    version: 1,
    id: 2,
    job: { kind: 'topology', mesh: flat },
  })
  expect(messages[1]).toMatchObject({ ok: true, result: { faces: [], edges: [] } })
})

it('prepares authored edges in a worker with bounded vertex references', async () => {
  const { createBrepCylinder, tessellateNurbsBrep } = await import('../src/kernel/geometry/brep')
  const { solidBodyEdges } = await import('../src/kernel/solidBodyEdges')
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const brep = createBrepCylinder(3, 5),
    body = { id: 'edges', name: 'Edges', brep, mesh: tessellateNurbsBrep(brep, 2) }
  const job = { kind: 'bodyEdges' as const, body },
    before = structuredClone(body),
    messages: MainSolidResponse[] = []
  await createMainSolidWorkerHandler(m => messages.push(m))({ version: 1, id: 1, job })
  expect(messages[0]).toMatchObject({ ok: true, kind: 'bodyEdges' })
  if (!messages[0].ok) throw Error('Edge preparation failed')
  expect(messages[0].result).toEqual(solidBodyEdges(body))
  expect(body).toEqual(before)
  const result = messages[0].result as ReturnType<typeof solidBodyEdges>,
    expectation = mainSolidExpectation(job)
  expect(mainSolidResult(expectation, result)).toBe(true)
  expect(mainSolidResult(expectation, result.slice(1))).toBe(false)
  const bad = structuredClone(result)
  bad[0].a = brep.vertices.length
  expect(mainSolidResult(expectation, bad)).toBe(false)
  const nonfinite = structuredClone(result)
  nonfinite[0].points[0][0] = NaN
  expect(mainSolidResult(expectation, nonfinite)).toBe(false)
})

it('prepares a planar face workplane and rejects a stale face index', async () => {
  const { createBrepBox, tessellateNurbsBrep } = await import('../src/kernel/geometry/brep')
  const { solidTopology } = await import('../src/app/directSolidTools')
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const brep = createBrepBox([0, 0, 0], [10, 12, 14]),
    body = { id: 'workplane', name: 'Workplane', brep, mesh: tessellateNurbsBrep(brep, 2) }
  const face = solidTopology(body.mesh).faces.findIndex(f => f.normal[2] > 0.99),
    before = structuredClone(body)
  const job = { kind: 'faceSketch' as const, body, face },
    messages: MainSolidResponse[] = [],
    handler = createMainSolidWorkerHandler(m => messages.push(m))
  await handler({ version: 1, id: 1, job })
  expect(messages[0]).toMatchObject({ ok: true, kind: 'faceSketch' })
  if (!messages[0].ok) throw Error('Plane failed')
  const result = messages[0].result as import('../src/kernel/mainSolidProtocol').MainSolidResults['faceSketch']
  expect(result.plane.origin[2]).toBeCloseTo(14)
  expect(result.normal).toEqual([0, 0, 1])
  expect(result.outline).toHaveLength(1)
  expect(mainSolidResult(mainSolidExpectation(job), result)).toBe(true)
  expect(mainSolidResult(mainSolidExpectation(job), { ...result, outline: [] })).toBe(false)
  expect(body).toEqual(before)
  await handler({ version: 1, id: 2, job: { ...job, face: 999 } })
  expect(messages[1]).toMatchObject({ ok: false })
})

it('prepares cloneable exact snap geometry in a worker and validates curve intervals', async () => {
  const { createBrepCylinder, tessellateNurbsBrep } = await import('../src/kernel/geometry/brep')
  const { bodySnapGeometry } = await import('../src/kernel/solidSnapGeometry')
  const { resolveModelingSnap, snapView } = await import('../src/app/modelingSnaps')
  const { curveOnly, curveParts, middle } = await import('./support/snapParts')
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const brep = createBrepCylinder(5, 10),
    body = { id: 'snap-body', name: 'Snaps', brep, mesh: tessellateNurbsBrep(brep, 2) },
    before = structuredClone(body)
  const job = { kind: 'bodySnaps' as const, body },
    messages: MainSolidResponse[] = []
  await createMainSolidWorkerHandler(m => messages.push(structuredClone(m)))({ version: 1, id: 1, job })
  expect(messages[0]).toMatchObject({ ok: true, kind: 'bodySnaps' })
  if (!messages[0].ok) throw Error('Snap preparation failed')
  const result = messages[0].result as import('../src/app/modelingSnaps').SnapGeometry,
    expectation = mainSolidExpectation(job)
  expect(result).toEqual(bodySnapGeometry(body))
  expect(body).toEqual(before)
  expect(mainSolidResult(expectation, result)).toBe(true)
  const { a, b, curve, start, end } = curveParts(result)[0]!
  const snap = resolveModelingSnap(middle(a, b), [{ geometry: curveOnly(curve, [start, end]) }], {
    view: snapView(p => [p[0] * 100, p[1] * 100]),
    grid: 0,
    geometry: true,
  })
  expect(snap.kind).toBe('edge')
  expect(Math.hypot(snap.point[0], snap.point[1])).toBeCloseTo(5, 10)
  const spoilt = (change: (geometry: typeof result) => void) => {
    const bad = structuredClone(result)
    change(bad)
    return mainSolidResult(expectation, bad)
  }
  expect(spoilt(() => {})).toBe(true)
  expect(spoilt(bad => (bad.curves[0]!.breaks[16] = Infinity))).toBe(false)
  expect(spoilt(bad => bad.curves[0]!.breaks.reverse())).toBe(false)
  expect(spoilt(bad => (bad.curves[0]!.breaks[0] = -1))).toBe(false)
  expect(spoilt(bad => (bad.curves[0]!.curve.weights[0] = 0))).toBe(false)
  expect(spoilt(bad => bad.arcs.push({ center: [0, 0, 0], radius: 5, start: 0, sweep: 360 }))).toBe(false)
  expect(mainSolidResult(expectation, { ...result, points: [{ point: [NaN, 0, 0], kind: 'vertex' }] })).toBe(false)
})

it('prepares planar sketch snap targets in the worker and rejects malformed results', async () => {
  const { mainSolidExpectation, mainSolidResult } = await import('../src/kernel/mainSolidProtocol')
  const { sketchSnapGeometry, resolveModelingSnap, snapView } = await import('../src/app/modelingSnaps')
  const sketches: import('../src/app/directModeling').DirectSketch[] = [
    {
      id: 'polygon',
      name: 'Polygon',
      closed: true,
      points: [
        [0, 0],
        [20, 0],
        [20, 10],
        [0, 10],
      ],
    },
    {
      id: 'rational',
      name: 'Rational',
      closed: false,
      points: [],
      retainedProfile: {
        loops: [
          [
            {
              degree: 2,
              knots: [0, 0, 0, 1, 1, 1],
              weights: [1, Math.SQRT1_2, 1],
              controlPoints: [
                [10, 0],
                [10, 10],
                [0, 10],
              ],
            },
          ],
        ],
      },
    },
    {
      id: 'circle',
      name: 'Circle',
      closed: true,
      points: [],
      analytic: { kind: 'circle', center: [2, 3], radius: 5, start: 0, sweep: 360 },
    },
    {
      id: 'retained',
      name: 'Retained',
      closed: false,
      points: [],
      retainedProfile: {
        loops: [
          [
            {
              degree: 1,
              knots: [0, 0, 1, 1],
              weights: [1, 1],
              controlPoints: [
                [0, 0],
                [10, 0],
              ],
            },
          ],
        ],
      },
    },
  ]
  const messages: MainSolidResponse[] = [],
    handler = createMainSolidWorkerHandler(m => messages.push(structuredClone(m)))
  for (const sketch of sketches) {
    const before = structuredClone(sketch),
      job = { kind: 'sketchSnaps' as const, sketch }
    await handler({ version: 1, id: messages.length + 1, job })
    const response = messages.at(-1)!
    expect(response).toMatchObject({ ok: true, kind: 'sketchSnaps' })
    if (!response.ok) throw Error('Sketch snaps failed')
    const result = response.result as import('../src/app/modelingSnaps').SnapGeometry,
      expected = mainSolidExpectation(job)
    expect(result).toEqual(sketchSnapGeometry(sketch))
    expect(sketch).toEqual(before)
    if (sketch.id === 'rational') {
      const bad = structuredClone(result)
      bad.curves[0]!.curve.controlPoints[1]![2] = 1
      expect(mainSolidResult(expected, bad)).toBe(false)
    }
    expect(mainSolidResult(expected, result)).toBe(true)
    expect(mainSolidResult(expected, { ...result, points: [{ point: [0, 0, 1], kind: 'vertex' }] })).toBe(false)
    expect(
      mainSolidResult(expected, { ...result, curves: [{ curve: { evaluate: () => [0, 0, 0] }, breaks: [0, 1] }] }),
    ).toBe(false)
    expect(
      mainSolidResult(expected, { ...result, arcs: [{ center: [0, 0, 0], radius: -1, start: 0, sweep: 360 }] }),
    ).toBe(false)
    expect(
      mainSolidResult(expected, {
        ...result,
        points: Array.from({ length: 100 }, () => ({ point: [0, 0, 0], kind: 'vertex' })),
      }),
    ).toBe(false)
    if (sketch.analytic) {
      const snap = resolveModelingSnap([5, 7.01, 0], [{ geometry: result }], {
        view: snapView(p => [p[0] * 100, p[1] * 100]),
        grid: 0,
        geometry: true,
      })
      expect(snap.kind).toBe('edge')
      expect(Math.hypot(snap.point[0] - 2, snap.point[1] - 3)).toBeCloseTo(5, 10)
    }
  }
})

it('trims an open rational curve at a picked point in the worker without changing its identity', async () => {
  const { evaluateNurbsCurve } = await import('../src/kernel/nurbsCurve')
  const document = {
    version: 1 as const,
    sketches: [],
    bodies: [],
    curves: [
      {
        id: 'trim-target',
        name: 'Trim target',
        curve: {
          degree: 2,
          knots: [0, 0, 0, 1, 1, 1],
          controlPoints: [
            [10, 0, 0],
            [10, 10, 0],
            [0, 10, 0],
          ],
          weights: [1, Math.SQRT1_2, 1],
        },
      },
    ],
  }
  const before = structuredClone(document),
    messages: MainSolidResponse[] = [],
    handler = createMainSolidWorkerHandler(m => messages.push(structuredClone(m)))
  await handler({
    version: 1,
    id: 1,
    job: {
      kind: 'nurbsEdit',
      document,
      options: { kind: 'trim-point', id: 'trim-target', point: [8, 6, 0], keep: 'end', maxDistance: 0.01 },
    },
  })
  expect(messages[0]).toMatchObject({ ok: true, kind: 'nurbsEdit' })
  if (!messages[0].ok) throw Error('Trim failed')
  const result = messages[0].result as import('../src/app/directModeling').DirectDocument,
    curve = result.curves![0].curve
  expect(result.curves![0].id).toBe('trim-target')
  expect(result.curves![0].name).toBe('Trim target')
  const p = evaluateNurbsCurve(curve, curve.knots[curve.degree]).point
  expect(p[0]).toBeCloseTo(8, 7)
  expect(p[1]).toBeCloseTo(6, 7)
  expect(document).toEqual(before)
  await handler({
    version: 1,
    id: 2,
    job: {
      kind: 'nurbsEdit',
      document,
      options: { kind: 'trim-point', id: 'trim-target', point: [10, 0, 0], keep: 'start', maxDistance: 0.01 },
    },
  })
  expect(messages[1]).toMatchObject({ ok: false })
  expect(document).toEqual(before)
})

it('trims a screen-picked curve in model coordinates and preserves depth', async () => {
  const document = {
    version: 1 as const,
    sketches: [],
    bodies: [],
    curves: [
      {
        id: 'line',
        name: 'Depth',
        curve: {
          degree: 1,
          knots: [0, 0, 1, 1],
          controlPoints: [
            [0, 0, 10],
            [10, 0, 20],
          ],
          weights: [1, 1],
        },
      },
    ],
  }
  const before = structuredClone(document),
    messages: MainSolidResponse[] = [],
    handler = createMainSolidWorkerHandler(m => messages.push(structuredClone(m)))
  await handler({
    version: 1,
    id: 1,
    job: {
      kind: 'nurbsEdit',
      document,
      options: {
        kind: 'trim-screen-point',
        id: 'line',
        point: [108, 201],
        matrix: [
          [2, 0, 0, 100],
          [0, 3, 0, 200],
        ],
        keep: 'end',
        radius: 2,
      },
    },
  })
  expect(messages[0]).toMatchObject({ ok: true, kind: 'nurbsEdit' })
  if (!messages[0].ok) throw Error('Screen trim failed')
  const result = messages[0].result as import('../src/app/directModeling').DirectDocument
  const p = result.curves![0].curve.controlPoints[0]
  expect(p[0]).toBeCloseTo(4, 7)
  expect(p[1]).toBe(0)
  expect(p[2]).toBeCloseTo(14, 7)
  expect(result.curves![0].id).toBe('line')
  expect(document).toEqual(before)
})

it('keeps the midpoint projection of a tilted rational arc through the worker', async () => {
  const curve = {
    degree: 2,
    knots: [0, 0, 0, 1, 1, 1],
    controlPoints: [
      [10, 0, 10],
      [10, 10, 15],
      [0, 10, 15],
    ],
    weights: [1, Math.SQRT1_2, 1],
  }
  const document = { version: 1 as const, sketches: [], bodies: [], curves: [{ id: 'tilted', name: 'Tilted', curve }] }
  const { evaluateNurbsCurve } = await import('../src/kernel/nurbsCurve')
  const p = evaluateNurbsCurve(curve, 0.5).point
  const messages: MainSolidResponse[] = [],
    handler = createMainSolidWorkerHandler(m => messages.push(structuredClone(m)))
  await handler({
    version: 1,
    id: 1,
    job: {
      kind: 'nurbsEdit',
      document,
      options: { kind: 'trim-point', id: 'tilted', point: p, keep: 'start', maxDistance: 0.01 },
    },
  })
  expect(messages[0]).toMatchObject({ ok: true })
  if (!messages[0].ok) throw Error('Tilted trim failed')
  const result = messages[0].result as import('../src/app/directModeling').DirectDocument
  result.curves![0].curve.controlPoints.at(-1)!.forEach((v, i) => expect(v).toBeCloseTo(p[i], 8))
  expect(document.curves[0].curve.controlPoints).toEqual([
    [10, 0, 10],
    [10, 10, 15],
    [0, 10, 15],
  ])
})

it('reports opt-in warmup execution and transfer preparation timings without changing the result', async () => {
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  const body = { id: 'points', name: 'Points', mesh: { positions: [0, 0, 0, 3, 4, 0], indices: [] } }
  const job = { kind: 'measureVertices' as const, a: body, b: body, indexA: 0, indexB: 1 }
  await handle({ version: 1, id: 901, job, traceTiming: true })
  await handle({ version: 1, id: 902, job })
  expect(messages[0]).toMatchObject({ ok: true, result: { distanceMm: 5 } })
  expect(messages[1]).toMatchObject({ ok: true, result: { distanceMm: 5 } })
  expect(messages[1]).not.toHaveProperty('timing')
  for (const value of Object.values(messages[0].timing!)) {
    expect(Number.isFinite(value)).toBe(true)
    expect(value).toBeGreaterThanOrEqual(0)
  }
  await handle({ version: 1, id: 903, job: { ...job, indexA: 999 }, traceTiming: true })
  expect(messages[2]).toMatchObject({ ok: false })
  expect(messages[2].timing).toBeDefined()
})

it('runs SIMP and returns the full structural profile catalogue through the worker handler', async () => {
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  await handle({ version: 1, id: 1, job: { kind: 'structuralProfiles' } })
  expect(messages[0]).toMatchObject({ id: 1, kind: 'structuralProfiles', ok: true })
  if (!messages[0].ok) throw Error('Catalogue failed')
  const profiles = messages[0].result as import('../src/kernel/structuralProfiles').StructuralProfileProperties[]
  expect(profiles).toHaveLength(58)
  expect(new Set(profiles.map(profile => profile.designation)).size).toBe(profiles.length)
  expect(profiles.find(profile => profile.designation === 'IPE 200')).toMatchObject({
    family: 'ipe',
    areaMm2: expect.any(Number),
    iStrongMm4: expect.any(Number),
  })
  await handle({
    version: 1,
    id: 2,
    job: {
      kind: 'trussTopology',
      model: {
        nodesMm: [
          [0, 0, 0],
          [1000, 0, 0],
        ],
        members: [{ nodes: [0, 1], youngMpa: 200000, areaMm2: 100 }],
        restrained: [
          [true, true, true],
          [false, true, true],
        ],
      },
      cases: [
        { weight: 1, loads: [{ nodes: [1], originMm: [1000, 0, 0], forceN: [1000, 0, 0], momentNmm: [0, 0, 0] }] },
      ],
      options: { volumeFraction: 0.4, penalty: 1 },
    },
  })
  expect(messages[1]).toMatchObject({ id: 2, kind: 'trussTopology', ok: true })
  if (!messages[1].ok) throw Error('Topology optimization failed')
  const result = messages[1].result as import('../src/kernel/trussAnalysis').TrussTopologyResponse
  expect(result.densities[0]).toBeCloseTo(0.4, 3)
  expect(result.axialForcesN[0][0]).toBeCloseTo(1000, 9)
})

it('generates force markers and axial screening through the worker handler', async () => {
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  const model: TrussModel = {
    nodesMm: [
      [0, 0, 0],
      [10, 0, 0],
    ],
    members: [{ nodes: [0, 1], youngMpa: 2000, areaMm2: 2 }],
    restrained: [
      [true, true, true],
      [false, true, true],
    ],
    forcesN: [
      [0, 0, 0],
      [100, 0, 0],
    ],
  }
  await handle({ version: 1, id: 1, job: { kind: 'truss', model } })
  if (!messages[0].ok) throw Error('Truss solve failed')
  const solved = messages[0].result as import('../src/kernel/trussAnalysis').TrussResponse
  await handle({ version: 1, id: 2, job: { kind: 'trussField', model, result: solved, markerMm: 1 } })
  expect(messages[1]).toMatchObject({ kind: 'trussField', ok: true })
  if (!messages[1].ok) throw Error('Marker generation failed')
  const meshes = messages[1].result as import('../src/core/mesh').MeshData[]
  expect(meshes).toHaveLength(1)
  expect(meshes[0].indices).toHaveLength(24)
  expect(meshes[0].color).toEqual([0.95, 0.3, 0.2, 1])
  await handle({
    version: 1,
    id: 3,
    job: {
      kind: 'trussScreening',
      model,
      responses: [solved],
      limits: { tensionMpa: 80, compressionMpa: 40, safetyFactor: 2 },
    },
  })
  expect(messages[2]).toMatchObject({
    kind: 'trussScreening',
    ok: true,
    result: [{ memberIndex: 0, utilization: 1.25, governingResponse: 0, stressMpa: 50, status: 'overloaded' }],
  })
})

it('validates print conditions and evaluates measured thermal properties through the worker handler', async () => {
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  const profile = {
    material: 'PETG',
    grade: 'Synthetic specimen',
    propertySource: 'Regression only',
    nozzleMm: 0.4,
    lineWidthMm: 0.45,
    layerHeightMm: 0.2,
    nozzleTempC: 240,
    bedTempC: 80,
  }
  await handle({ version: 1, id: 1, job: { kind: 'printStrengthProfile', profile } })
  expect(messages[0]).toMatchObject({
    id: 1,
    kind: 'printStrengthProfile',
    ok: true,
    result: { profile, warnings: [], propertyModel: 'user-supplied-isotropic-axial' },
  })
  const request = {
    profile,
    calibrationProfile: { ...profile },
    serviceTempC: 40,
    samples: [
      { nozzleTempC: 240, serviceTempC: 20, youngMpa: 2000, tensionMpa: 40, compressionMpa: 60 },
      { nozzleTempC: 240, serviceTempC: 60, youngMpa: 1000, tensionMpa: 20, compressionMpa: 30 },
    ],
  }
  await handle({ version: 1, id: 2, job: { kind: 'thermalStrength', request } })
  expect(messages[1]).toMatchObject({
    id: 2,
    kind: 'thermalStrength',
    ok: true,
    result: {
      modelKind: 'measured-bilinear-isotropic-axial-v1',
      youngMpa: 1500,
      tensionMpa: 30,
      compressionMpa: 45,
      nozzleBracketC: [240, 240],
      serviceBracketC: [20, 60],
    },
  })
})
