import { expect, it } from 'vitest'
import { createMainSolidWorkerHandler } from '../src/kernel/mainSolidWorkerRuntime'
import type { MainSolidJob, MainSolidResponse } from '../src/kernel/mainSolidProtocol'
import { applyDirectDocumentDelta } from '../src/kernel/directDocumentDelta'
import {
  DirectHistory,
  extrudeDirectSketch,
  parseDirectDocument,
  serializeDirectDocument,
  type DirectDocument,
} from '../src/app/directModeling'
import { createSolidInstance } from '../src/kernel/solidInstances'
import { stringifyMeshJson } from '../src/exchange/meshJson'

const square = {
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
const scene = (): DirectDocument => {
  let document: DirectDocument = {
    version: 1,
    sketches: [square],
    bodies: [extrudeDirectSketch(square, 10, 'source')],
    curves: [],
    surfaces: [],
  }
  for (let i = 0; i < 3; i++)
    document = createSolidInstance(document, 'source', `linked-${i}`, [
      [1, 0, 0, 20 * (i + 1)],
      [0, 1, 0, 0],
      [0, 0, 1, 0],
      [0, 0, 0, 1],
    ])
  return document
}
const move = (x: number) => ({
  operation: 'transform' as const,
  id: 'source',
  ids: ['source'],
  createdId: '',
  x,
  y: 0,
  z: 0,
  axis: 'z' as const,
  angle: 0,
  scale: 1,
})

it('a resident drag base gives the same documents as sending the whole document every move', async () => {
  const document = scene()
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  await handle({ version: 1, id: 1, job: { kind: 'sceneEdit', document, options: move(3) } })
  await handle({
    version: 1,
    id: 2,
    job: {
      kind: 'sceneEdit',
      document: serializeDirectDocument(document),
      options: move(3),
      retainAs: 'k1',
      delta: true,
    },
  })
  await handle({ version: 1, id: 3, job: { kind: 'sceneEdit', document, options: move(7) } })
  await handle({
    version: 1,
    id: 4,
    job: { kind: 'sceneEdit', document: { resident: 'k1' }, options: move(7), delta: true },
  })
  await handle({
    version: 1,
    id: 5,
    job: { kind: 'sceneEdit', document: { resident: 'other' }, options: move(7), delta: true },
  })
  const result = (i: number) => (messages[i] as { result: unknown }).result
  const viaDelta = (i: number) => applyDirectDocumentDelta(document, result(i))!
  expect(stringifyMeshJson(viaDelta(1))).toBe(stringifyMeshJson(result(0)))
  expect(stringifyMeshJson(viaDelta(3))).toBe(stringifyMeshJson(result(2)))
  // The unmoved sketch travels as its id and is the base's own object.
  expect(viaDelta(3).sketches[0]).toBe(document.sketches[0])
  expect(messages[4]).toMatchObject({ ok: false, error: { code: 'CAD_RESIDENT_MISSING' } })
})

it('commands on a snapshot text answer like commands on the document, again and again', async () => {
  const line = { degree: 1, knots: [0, 0, 1, 1], weights: [1, 1] }
  const controlPoints = [
    [0, 0, 0],
    [10, 0, 0],
  ]
  const curve = { id: 'c', name: 'c', curve: { ...line, controlPoints } }
  const document = new DirectHistory({ ...scene(), curves: [curve] } as DirectDocument).syncedDocument
  const text = serializeDirectDocument(document)
  const messages: MainSolidResponse[] = [],
    handle = createMainSolidWorkerHandler(message => messages.push(message))
  let id = 0
  const answer = async (job: MainSolidJob, snapshot: boolean) => {
    const request = snapshot
      ? { job: { ...job, document: null } as unknown as MainSolidJob, documentText: text, documentDelta: true as const }
      : { job: structuredClone(job) }
    await handle({ version: 1, id: ++id, ...request })
    const message = messages.at(-1)!
    if (!message.ok) throw Error(message.error.message)
    return message.result as unknown as Record<string, unknown>
  }
  const target = document.bodies.at(-1)!.id
  const primitive = { size: 5, topRadius: 1, innerRadius: 1, round: 'exact', segments: 24 } as const
  const jobs: MainSolidJob[] = [
    { kind: 'primitive', document, options: { ...primitive, kind: 'box', id: 'new', name: 'new' } },
    { kind: 'sceneEdit', document, options: move(4) },
    {
      kind: 'sketchEdit',
      document,
      options: {
        operation: 'fillet',
        id: 's',
        vertex: 0,
        radius: 2,
        count: 2,
        center: [0, 0],
        sweep: 360,
        copyIds: [],
      },
    },
    { kind: 'nurbsEdit', document, options: { kind: 'elevate', id: 'c', axis: 'curve' } },
    { kind: 'boolean', document, options: { operation: 'union', a: ['source'], b: [target], segments: 24, ru: false } },
  ]
  for (const job of [...jobs, ...jobs]) {
    const whole = await answer(job, false),
      short = await answer(job, true)
    const [expected, delta] = 'document' in whole ? [whole.document, short.document] : [whole, short]
    const rebuilt = applyDirectDocumentDelta(document, delta)!
    expect(stringifyMeshJson(rebuilt), job.kind).toBe(stringifyMeshJson(expected))
    // The sketch or the curve that the command leaves alone is the published object itself.
    expect(rebuilt.sketches[0] === document.sketches[0] || rebuilt.curves![0] === document.curves![0]).toBe(true)
  }
})

it('Undo and Redo after a command on a snapshot text restore the same documents', async () => {
  const history = new DirectHistory(scene())
  const messages: MainSolidResponse[] = []
  // Buffers leave the worker for good, as they do in a browser.
  const handle = createMainSolidWorkerHandler((message, transfer) =>
    messages.push(structuredClone(message, { transfer: transfer ?? [] })),
  )
  let id = 0
  const answer = async (request: object) => {
    await handle({ version: 1, id: ++id, ...request } as never)
    const base = history.view
    return applyDirectDocumentDelta(base, (messages.at(-1) as { result: unknown }).result)!
  }
  const states = [history.snapshotKey]
  for (const x of [3, 5]) {
    const job = { kind: 'sceneEdit', document: null, options: move(x) }
    const next = await answer({ job, documentText: history.canonicalText(history.view), documentDelta: true })
    expect(await history.commitAsync(async () => next)).toBe(true)
    states.push(history.snapshotKey)
  }
  const step = (direction: 'undo' | 'redo') =>
    history.restoreAsync(direction, text =>
      answer({ job: { kind: 'restoreDocument', text, base: history.canonicalText(history.view) } }),
    )
  for (const [direction, index] of [
    ['undo', 1],
    ['redo', 2],
    ['undo', 1],
    ['undo', 0],
    ['redo', 1],
  ] as const) {
    expect(await step(direction)).toBe(true)
    expect(history.snapshotKey).toBe(states[index])
    // The geometry of the linked bodies is whole, not only the snapshot, which leaves it out.
    const cold = parseDirectDocument(states[index]!)
    expect(stringifyMeshJson(history.view)).toBe(stringifyMeshJson(cold))
  }
})

it('history commits of worker results reuse unchanged objects and keep the same snapshots', async () => {
  const document = scene()
  const incremental = new DirectHistory(document),
    reference = new DirectHistory(document)
  const published = incremental.syncedDocument
  const moved = {
    ...published,
    bodies: published.bodies.map(body => (body.id === 'linked-1' ? { ...body, name: 'renamed' } : body)),
  }
  expect(await incremental.commitAsync(async () => moved)).toBe(true)
  reference.commit(structuredClone(moved))
  expect(incremental.snapshotKey).toBe(reference.snapshotKey)
  expect(incremental.canonicalText(moved)).toBe(reference.snapshotKey)
  // Readers still get private copies.
  const copy = incremental.document
  copy.bodies[0]!.name = 'mutated'
  expect(incremental.document.bodies[0]!.name).not.toBe('mutated')
  expect(stringifyMeshJson(incremental.undo())).toBe(stringifyMeshJson(reference.undo()))
  expect(stringifyMeshJson(incremental.redo())).toBe(stringifyMeshJson(reference.redo()))
})

it('a synchronous commit still checks a linked cache that differs from the current state', () => {
  const document = scene()
  const history = new DirectHistory(document)
  const edit = history.document
  ;(edit.bodies[1]!.mesh.positions as unknown as number[] | Float64Array)[0] = 999
  // The authoritative parser rebuilds instance geometry from the source.
  history.commit(edit)
  expect(history.document.bodies[1]!.mesh.positions[0]).not.toBe(999)
  const unchanged = history.document
  unchanged.bodies[2]!.name = 'renamed'
  history.commit(unchanged)
  expect(history.document.bodies[2]!.name).toBe('renamed')
  expect(stringifyMeshJson(history.document.bodies[2]!.mesh)).toBe(stringifyMeshJson(document.bodies[2]!.mesh))
})
