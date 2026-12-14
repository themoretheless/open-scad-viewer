import { afterEach, expect, it, vi } from 'vitest'
import type { DirectBody } from '../src/app/directModeling'
import { mainSolidResult, type MainSolidRequest } from '../src/kernel/mainSolidProtocol'
import type { MainSolidPort } from '../src/kernel/mainSolidWorkerClient'
import { graphSnapshot } from '../src/kernel/retainedCadClient'
import { releaseIdleSolidWorkers } from '../src/kernel/solidWorkerPool'
import { exportSolidStepCurrent } from '../src/kernel/solidStepExchange'
import { createBrepBox } from '../src/kernel/geometry/brep'

const ports: Port[] = []
class Port implements MainSolidPort {
  onmessage: MainSolidPort['onmessage'] = null
  onmessageerror: MainSolidPort['onmessageerror'] = null
  onerror: MainSolidPort['onerror'] = null
  terminate = vi.fn()
  postMessage = vi.fn<(req: MainSolidRequest) => void>()
  constructor() {
    ports.push(this)
  }
  reply(result: unknown) {
    const { version, id, job } = this.postMessage.mock.lastCall![0]
    this.onmessage?.({ data: { version, id, kind: job.kind, ok: true, result } } as MessageEvent)
  }
}
afterEach(() => {
  releaseIdleSolidWorkers()
  vi.unstubAllGlobals()
  ports.length = 0
})
it('captures a detached model, aborts a running export and rejects incomplete STEP in the next realm', async () => {
  const body = {
    id: 'block',
    name: 'Block',
    brep: createBrepBox([0, 0, 0], [1, 2, 3]),
    mesh: { positions: [], indices: [] },
  } as unknown as DirectBody
  const expected = structuredClone(body.brep)
  vi.stubGlobal('Worker', Port)
  const abort = new AbortController()
  const run = exportSolidStepCurrent(body, 'mm', abort.signal)
  body.brep!.vertices[0]!.point[2] = 100
  await vi.waitFor(() => expect(ports).toHaveLength(1))
  expect(ports[0]!.postMessage.mock.calls[0]![0].job).toEqual({
    kind: 'stepExport',
    request: {
      scope: 'body',
      units: 'mm',
      body: { brep: expected },
    },
  })
  const cancelled = expect(run).rejects.toMatchObject({ code: 'CAD_CANCELLED' })
  abort.abort()
  await cancelled
  expect(ports[0]!.terminate).toHaveBeenCalledTimes(1)
  const next = exportSolidStepCurrent(body)
  await vi.waitFor(() => expect(ports).toHaveLength(2))
  ports[1]!.reply({ text: 'ISO-10303-21;\nDATA;\n' })
  await expect(next).rejects.toThrow()
  expect(ports[1]!.terminate).toHaveBeenCalledTimes(1)
})
it('does not acquire a worker for an already cancelled graph replay', async () => {
  vi.stubGlobal('Worker', Port)
  const abort = new AbortController()
  abort.abort()
  const first = createBrepBox([0, 0, 0], [1, 2, 3])
  await expect(
    graphSnapshot({ action: 'capture', first, second: first, operation: 'xor' }, abort.signal),
  ).rejects.toMatchObject({ name: 'AbortError' })
  expect(ports).toHaveLength(0)
})
it('rejects forged worker shape references before allowing graph or feature use', () => {
  const m = createBrepBox([0, 0, 0], [1, 2, 3])
  const s = { format: 'brep-graph-boolean/1', first: m, second: m, model: structuredClone(m), operation: 'union' }
  const expected = { kind: 'graphSnapshot' as const, operation: 'union' as const }
  expect(mainSolidResult(expected, s)).toBe(true)
  for (const breakResult of [
    () => {
      s.model.faces[0]!.surface.weights[0]![0] = 0
    },
    () => {
      s.model.loops[0]!.coedges[0]!.edge = 999
    },
    () => {
      s.model.shells[0]!.closed = false
    },
    () => {
      s.model.bodies[0]!.outerShell = -1
    },
    () => {
      s.model.edges[0]!.curve.knots[1] = NaN
    },
    () => {
      s.model.topologyIds!.faces[0] = s.model.topologyIds!.faces[1]!
    },
  ]) {
    breakResult()
    expect(mainSolidResult(expected, s)).toBe(false)
    s.model = structuredClone(m)
  }
})
