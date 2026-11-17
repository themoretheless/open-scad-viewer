import {afterEach, expect, it, vi} from 'vitest'
import {MainSolidWorkerClient, type MainSolidPort} from '../src/kernel/mainSolidWorkerClient'
import type {MainSolidJob,MainSolidRequest} from '../src/kernel/mainSolidProtocol'
import type {DirectDocument} from '../src/app/directModeling'
import type {SolidSceneEditOptions} from '../src/kernel/solidSceneEdit'
import type {TrussModel, TrussResponse} from '../src/kernel/trussAnalysis'
import type {ClosedSsBooleanRequest} from '../src/kernel/closedSsBoolean'
import {createBrepBox} from '../src/kernel/geometry/brep'

class Port implements MainSolidPort {
  onmessage:MainSolidPort['onmessage']=null
  onerror:MainSolidPort['onerror']=null
  onmessageerror:MainSolidPort['onmessageerror']=null
  terminate=vi.fn()
  warmup=vi.fn()
  postMessage=vi.fn<(message:MainSolidRequest)=>void>()
  reply(value:object){const {version,id,job}=this.postMessage.mock.lastCall![0];this.onmessage?.({data:{version,id,kind:job.kind,...value}} as MessageEvent)}
}
const clients:MainSolidWorkerClient[]=[]
function setup(){const ports:Port[]=[];const client=new MainSolidWorkerClient(()=>{const p=new Port();ports.push(p);return p});clients.push(client);return {client,ports}}
const model=():TrussModel=>({nodesMm:[[0,0,0],[10,0,0]],members:[{nodes:[0,1],youngMpa:2000,areaMm2:2}],restrained:[[true,true,true],[false,true,true]],forcesN:[[0,0,0],[100,0,0]]})
const response=():TrussResponse=>({displacementsMm:[[0,0,0],[0.25,0,0]],reactionsN:[[-100,0,0],[0,0,0]],axialForcesN:[100],axialStressesMpa:[50],maxDeflectionMm:0.25,maxRelativeResidual:0,freeDofs:1})
afterEach(()=>{clients.splice(0).forEach(c=>c.dispose());vi.useRealTimers()})

it('uses the warmed realm for the next job and still discards it when an active job is cancelled',async()=>{
  const {client,ports}=setup()
  client.warmup()
  client.warmup()
  expect(ports).toHaveLength(1)
  expect(ports[0].warmup).toHaveBeenCalledTimes(1)
  expect(ports[0].postMessage).not.toHaveBeenCalled()

  const pending=expect(client.run({kind:'inspect',bodies:[]})).rejects.toMatchObject({code:'CAD_CANCELLED'})
  expect(ports).toHaveLength(1)
  client.cancel()
  await pending
  expect(ports[0].terminate).toHaveBeenCalledOnce()

  const retry=client.run({kind:'inspect',bodies:[]})
  expect(ports).toHaveLength(2)
  ports[1].reply({ok:true,result:[]})
  await expect(retry).resolves.toEqual([])
})

it('retries startup when an idle warmup worker fails to load',async()=>{
  const {client,ports}=setup()
  client.warmup()
  ports[0].onerror?.({message:'module load failed'} as ErrorEvent)
  expect(ports[0].terminate).toHaveBeenCalledOnce()

  const result=client.run({kind:'inspect',bodies:[]})
  expect(ports).toHaveLength(2)
  ports[1].reply({ok:true,result:[]})
  await expect(result).resolves.toEqual([])
})

it('reuses the CAD realm for truss and inspection and retains typed failures',async()=>{
  const {client,ports}=setup()
  const first=client.run({kind:'truss',model:model()})
  ports[0].reply({ok:false,error:{name:'GeometryKernelError',code:'TRUSS_SINGULAR',message:'Unrestrained mode'}})
  await expect(first).rejects.toMatchObject({name:'GeometryKernelError',code:'TRUSS_SINGULAR'})
  const second=client.run({kind:'inspect',bodies:[]})
  ports[0].reply({ok:true,result:[]})
  await expect(second).resolves.toEqual([])
  expect(ports).toHaveLength(1);expect(ports[0].terminate).not.toHaveBeenCalled()
})

it('reuses the CAD realm for truss and inspection and retains typed failures', async () => {
  const { client, ports } = setup()
  const first = client.run({ kind: 'truss', model: model() })
  ports[0].reply({
    ok: false,
    error: { name: 'GeometryKernelError', code: 'TRUSS_SINGULAR', message: 'Unrestrained mode' },
  })
  await expect(first).rejects.toMatchObject({ name: 'GeometryKernelError', code: 'TRUSS_SINGULAR' })
  const second = client.run({ kind: 'inspect', bodies: [] })
  ports[0].reply({ ok: true, result: [] })
  await expect(second).resolves.toEqual([])
  expect(ports).toHaveLength(1)
  expect(ports[0].terminate).not.toHaveBeenCalled()
})

it('settles superseded work once and ignores captured late callbacks', async () => {
  const { client, ports } = setup()
  const first = client.run({ kind: 'truss', model: model() }),
    rejected = expect(first).rejects.toMatchObject({ name: 'AbortError' })
  const stale = ports[0].onmessage!
  const next = client.run({ kind: 'truss', model: model() })
  await rejected
  expect(ports[0].terminate).toHaveBeenCalledTimes(1)
  stale({ data: { version: 1, id: 1, kind: 'truss', ok: true, result: response() } } as MessageEvent)
  ports[1].reply({ ok: true, result: response() })
  await expect(next).resolves.toEqual(response())
})

it('rejects open sewing replies and discards a cancelled result before retrying',async()=>{
  const {client,ports}=setup()
  const model=createBrepBox([0,0,0],[1,1,1])
  const job:Extract<MainSolidJob,{kind:'sewExactPatches'}>={kind:'sewExactPatches',patches:[model],maxPairs:1024,toleranceUv:1e-8}
  const open=client.run(job)
  ports[0].reply({ok:true,result:{...model,shells:model.shells.map(shell=>({...shell,closed:false}))}})
  await expect(open).rejects.toMatchObject({code:'CAD_PROTOCOL'})

  const cancelled=expect(client.run(job)).rejects.toMatchObject({code:'CAD_CANCELLED'})
  const previous=ports.at(-1)!
  const deliver=previous.onmessage!
  const request=previous.postMessage.mock.lastCall![0]
  client.cancel()
  await cancelled
  expect(previous.terminate).toHaveBeenCalledOnce()

  const retry=client.run(job)
  deliver({data:{version:request.version,id:request.id,kind:job.kind,ok:true,result:model}} as MessageEvent)
  ports.at(-1)!.reply({ok:true,result:model})
  await expect(retry).resolves.toEqual(model)
})

it('ignores old IDs on a warm realm and snapshots response dimensions',async()=>{
  const {client,ports}=setup(), input=model()
  const first=client.run({kind:'truss',model:input})
  ports[0].reply({ok:true,result:response()});await first
  const next=client.run({kind:'truss',model:input}), resolved=vi.fn()
  void next.then(resolved)
  input.nodesMm.push([1, 1, 1])
  input.members.length = 0
  ports[0].reply({ id: 1, ok: true, result: response() })
  await Promise.resolve()
  expect(resolved).not.toHaveBeenCalled()
  ports[0].reply({ ok: true, result: response() })
  await expect(next).resolves.toEqual(response())
})

it('binds a closed SS Boolean reply to the dispatched operand and volume axis', async () => {
  const { client, ports } = setup()
  const brep = {
    toleranceMm: 1e-9,
    vertices: [],
    edges: [],
    loops: [],
    shells: [],
    bodies: [],
    faces: [
      {
        outer: 0,
        holes: [],
        surface: {
          degreeU: 1,
          degreeV: 1,
          knotsU: [0, 0, 1, 1],
          knotsV: [0, 0, 1, 1],
          controlPoints: [
            [
              [0, 0, 0],
              [0, 1, 0],
            ],
            [
              [1, 0, 0],
              [1, 1, 0],
            ],
          ],
          weights: [
            [1, 1],
            [1, 1],
          ],
        },
      },
    ],
  }
  const request: ClosedSsBooleanRequest = {
    operation: 'intersection',
    a: brep,
    b: brep,
    toleranceMm: 1e-9,
    toleranceUv: 1e-8,
    volumeErrorMm3: 0.001,
    volumeAxis: 0,
  }
  const result = {
    source: { ...structuredClone(request), op: 'brep_assemble_closed_ss_network_boolean' },
    branches: 1,
    bodies: 1,
    faces: 2,
    edges: 1,
    boundaryEdges: 0,
    volumeBoundsMm3: [1, 1.001],
    facePairs: [
      {
        faces: [0, 0],
        coverageDomain: [
          [0, 1],
          [0, 1],
          [0, 1],
          [0, 1],
        ],
        branches: 1,
      },
    ],
    topology: {
      vertices: 1,
      edges: [{ vertices: [0, 0], degenerate: false, root: true }],
      loops: [[{ edge: 0, reversed: false }], [{ edge: 0, reversed: true }]],
      faces: [
        { outer: 0, holes: [] },
        { outer: 1, holes: [] },
      ],
      shells: [
        [
          { face: 0, reversed: false },
          { face: 1, reversed: false },
        ],
      ],
      bodies: [{ outerShell: 0, innerShells: [] }],
    },
  }
  const first = client.run({ kind: 'closedSsNetworkBoolean', request })
  request.volumeAxis = 1
  ports[0].reply({ ok: true, result })
  await expect(first).resolves.toEqual(result)
  const second=client.run({kind:'closedSsNetworkBoolean',request})
  ports[0].reply({ok:true,result})
  await expect(second).rejects.toMatchObject({code:'CAD_PROTOCOL'})

  request.volumeAxis=0
  const sharedEdge=structuredClone(result)
  sharedEdge.bodies=2
  sharedEdge.faces=4
  sharedEdge.topology.loops.push([{edge:0,reversed:false}],[{edge:0,reversed:true}])
  sharedEdge.topology.faces.push({outer:2,holes:[]},{outer:3,holes:[]})
  sharedEdge.topology.shells.push([{face:2,reversed:false},{face:3,reversed:false}])
  sharedEdge.topology.bodies.push({outerShell:1,innerShells:[]})
  const third=client.run({kind:'closedSsNetworkBoolean',request})
  ports[1].reply({ok:true,result:sharedEdge})
  await expect(third).rejects.toMatchObject({code:'CAD_PROTOCOL'})

  const openWire=structuredClone(result)
  openWire.topology.vertices=2
  openWire.topology.edges[0].vertices=[0,1]
  const fourth=client.run({kind:'closedSsNetworkBoolean',request})
  ports[2].reply({ok:true,result:openWire})
  await expect(fourth).rejects.toMatchObject({code:'CAD_PROTOCOL'})
})

it('gives closed SS networks their own bounded worker deadline', async () => {
  vi.useFakeTimers()
  const {client, ports}=setup()
  const empty={toleranceMm:1e-7,vertices:[],edges:[],loops:[],shells:[],bodies:[],faces:[]}
  const request:ClosedSsBooleanRequest={
    a:empty,b:empty,operation:'intersection',toleranceMm:1e-7,toleranceUv:1e-8,volumeErrorMm3:0.001,
  }
  await expect(client.run({kind:'inspect',bodies:[]},{timeoutMs:120001})).rejects.toBeInstanceOf(RangeError)
  const pending=expect(client.run({kind:'closedSsNetworkBoolean',request})).rejects.toMatchObject({code:'CAD_TIMEOUT'})
  await vi.advanceTimersByTimeAsync(120000)
  expect(ports[0].terminate).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(120000)
  await pending
  expect(ports[0].terminate).toHaveBeenCalledTimes(1)
})

it('binds periodic stock intersection to both dispatched bodies', async () => {
  const { client, ports } = setup()
  const empty = { toleranceMm: 1e-7, vertices: [], edges: [], loops: [], faces: [], shells: [], bodies: [] }
  const request = { side: structuredClone(empty), stock: structuredClone(empty), toleranceUv: 1e-8 }
  const result = {
    source: { ...structuredClone(request), op: 'brep_intersect_periodic_stock_band' },
    bodies: 1,
    faces: 3,
    edges: 8,
    boundaryEdges: 0,
    volumeBoundsMm3: [3.14, 3.15],
  }
  const first = client.run({ kind: 'periodicStockIntersection', request })
  request.stock.toleranceMm = 2e-7
  ports[0].reply({ ok: true, result })
  await expect(first).resolves.toEqual(result)
  const second = client.run({ kind: 'periodicStockIntersection', request })
  ports[0].reply({ ok: true, result })
  await expect(second).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
  request.stock.toleranceMm = 1e-7
  const third = client.run({kind: 'periodicStockIntersection', request})
  ports[1].reply({ok: true, result: {...result, volumeBoundsMm3: new Array(2)}})
  await expect(third).rejects.toMatchObject({code: 'CAD_PROTOCOL'})

  const checked = {...request, mixedVolumeErrorMm3: 0.4}
  const checkedResult = {
    ...result,
    source: {...result.source, mixedVolumeErrorMm3: 0.4},
    mixedVolumeBoundsMm3: [3.0, 3.2],
  }
  const fourth = client.run({kind: 'periodicStockIntersection', request: checked})
  ports[2].reply({ok: true, result: checkedResult})
  await expect(fourth).resolves.toEqual(checkedResult)
  const fifth = client.run({kind: 'periodicStockIntersection', request: checked})
  ports[2].reply({ok: true, result: {...checkedResult, mixedVolumeBoundsMm3: [3.2, 3.3]}})
  await expect(fifth).rejects.toMatchObject({code: 'CAD_PROTOCOL'})
})

it.each([
  { version: 2 },
  { id: 99 },
  { kind: 'inspect' },
  { result: {} },
  { result: { ...response(), axialForcesN: [NaN] } },
  { result: { ...response(), axialForcesN: new Array(1) } },
  { result: { ...response(), displacementsMm: [] } },
  { result: { ...response(), maxRelativeResidual: 1 } },
  { ok: false, error: { name: 'Error', message: 'bad', code: 42 } },
])('discards malformed or mismatched responses: %j', async patch => {
  const { client, ports } = setup(),
    task = client.run({ kind: 'truss', model: model() })
  ports[0].reply({ ok: true, result: response(), ...patch })
  await expect(task).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
  expect(ports[0].terminate).toHaveBeenCalledTimes(1)
  expect(ports[0].onmessage).toBeNull()
})

it('aborts noncooperative work, cleans listeners and starts a fresh realm', async () => {
  const { client, ports } = setup(),
    controller = new AbortController()
  const remove = vi.spyOn(controller.signal, 'removeEventListener')
  const options = { signal: controller.signal }
  const task = client.run({ kind: 'truss', model: model() }, options)
  options.signal = new AbortController().signal
  controller.abort()
  await expect(task).rejects.toMatchObject({ name: 'AbortError' })
  expect(remove).toHaveBeenCalledWith('abort', expect.any(Function))
  expect(ports[0].terminate).toHaveBeenCalledTimes(1)
  const next = client.run({ kind: 'truss', model: model() })
  ports[1].reply({ ok: true, result: response() })
  await next
})

it('publishes validated progress without letting observers change settlement', async () => {
  const { client, ports } = setup(),
    onProgress = vi.fn(() => {
      throw Error('observer failure')
    })
  const task = client.run({ kind: 'inspect', bodies: [] }, { onProgress }),
    resolved = vi.fn()
  void task.then(resolved)
  ports[0].reply({ progress: { phase: 'check', completed: 0, total: 3 } })
  expect(onProgress).toHaveBeenCalledWith({ phase: 'check', completed: 0, total: 3 })
  await Promise.resolve()
  expect(resolved).not.toHaveBeenCalled()
  expect(ports[0].terminate).not.toHaveBeenCalled()
  ports[0].reply({ progress: { phase: 'repair', completed: 1, total: 3 } })
  ports[0].reply({ ok: true, result: [] })
  await expect(task).resolves.toEqual([])
  expect(onProgress).toHaveBeenCalledTimes(2)
})

it.each([
  null,
  { phase: '', completed: 0, total: 3 },
  { phase: 'check', completed: -1, total: 3 },
  { phase: 'check', completed: 4, total: 3 },
  { phase: 'check', completed: 0, total: 0 },
])('rejects malformed worker progress: %j', async progress => {
  const { client, ports } = setup(),
    task = client.run({ kind: 'inspect', bodies: [] })
  ports[0].reply({ progress })
  await expect(task).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
  expect(ports[0].terminate).toHaveBeenCalledOnce()
})

it('times out, clears timers and does not time out a later successful job', async () => {
  vi.useFakeTimers()
  const { client, ports } = setup(),
    task = client.run({ kind: 'truss', model: model() }, { timeoutMs: 25 })
  const rejected = expect(task).rejects.toMatchObject({ code: 'CAD_TIMEOUT' })
  await vi.advanceTimersByTimeAsync(25)
  await rejected
  expect(ports[0].terminate).toHaveBeenCalledTimes(1)
  const next = client.run({ kind: 'truss', model: model() })
  ports[1].reply({ ok: true, result: response() })
  await next
  expect(vi.getTimerCount()).toBe(0)
})

const manifoldCancellationJobs = (): MainSolidJob[] => {
  const mesh = {
    positions: new Float64Array([0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]),
    indices: new Uint32Array([0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3]),
  }
  return [
    { kind: 'manifoldMetrics', mesh },
    { kind: 'meshManifold', objects: [{ id: 'a', mesh }] },
    { kind: 'meshRepair', mesh },
    { kind: 'meshBoolean', a: mesh, b: mesh, operation: 'union' },
  ]
}
it.each(manifoldCancellationJobs())('cancels $kind without retaining callbacks or blocking its retry', async job => {
  const { client, ports } = setup()
  const first = client.run(job as never),
    rejected = expect(first).rejects.toMatchObject({ code: 'CAD_CANCELLED' })
  const stale = ports[0].onmessage!
  client.cancel()
  await rejected
  expect(ports[0].terminate).toHaveBeenCalledOnce()
  expect(ports[0].onmessage).toBeNull()
  expect(ports[0].onerror).toBeNull()
  expect(ports[0].onmessageerror).toBeNull()
  const retry = client.run(job as never),
    retryRejected = expect(retry).rejects.toMatchObject({ code: 'CAD_CANCELLED' })
  expect(ports).toHaveLength(2)
  expect(ports.map(port => port.postMessage.mock.calls[0][0].id)).toEqual([1, 2])
  stale({ data: { version: 1, id: 1, kind: job.kind, ok: true, result: {} } } as MessageEvent)
  client.cancel()
  await retryRejected
  expect(ports[1].terminate).toHaveBeenCalledOnce()
})

it('rejects pre-aborted and invalid deadline calls without superseding active work', async () => {
  const { client, ports } = setup(),
    task = client.run({ kind: 'truss', model: model() })
  const controller = new AbortController()
  controller.abort()
  await expect(client.run({ kind: 'truss', model: model() }, { signal: controller.signal })).rejects.toMatchObject({
    name: 'AbortError',
  })
  for (const timeoutMs of [0, NaN, Infinity, 120001])
    await expect(client.run({ kind: 'truss', model: model() }, { timeoutMs })).rejects.toThrow(RangeError)
  expect(ports[0].terminate).not.toHaveBeenCalled()
  ports[0].reply({ ok: true, result: response() })
  await task
})

it.each(['onerror', 'onmessageerror'] as const)('discards crashed or undecodable workers: %s', async event => {
  const { client, ports } = setup(),
    task = client.run({ kind: 'truss', model: model() })
  ports[0][event]!({ message: 'crash' } as ErrorEvent & MessageEvent)
  await expect(task).rejects.toMatchObject({ code: event === 'onerror' ? 'CAD_CRASH' : 'CAD_TRANSPORT' })
  expect(ports[0].terminate).toHaveBeenCalledTimes(1)
})

it('recovers from constructor and postMessage failures and closes deterministically', async () => {
  let count = 0
  const port = new Port(),
    factory = () => {
      if (count++ === 0) throw Error('startup')
      return port
    }
  const client = new MainSolidWorkerClient(factory)
  clients.push(client)
  await expect(client.run({ kind: 'truss', model: model() })).rejects.toMatchObject({ code: 'CAD_STARTUP' })
  port.postMessage.mockImplementationOnce(() => {
    throw new DOMException('clone', 'DataCloneError')
  })
  await expect(client.run({ kind: 'truss', model: model() })).rejects.toMatchObject({ code: 'CAD_TRANSPORT' })
  expect(port.terminate).toHaveBeenCalledTimes(1)
  const task = client.run({ kind: 'truss', model: model() })
  const rejected = expect(task).rejects.toMatchObject({ name: 'AbortError' })
  client.dispose()
  await rejected
  await expect(client.run({ kind: 'truss', model: model() })).rejects.toMatchObject({ code: 'CAD_DISPOSED' })
})

it.each(
  [
    [
      [0, 0, 0],
      [1, 0, NaN],
    ],
    [
      [0, 0],
      [1, 0, 0],
    ],
    [[0, 0, 0]],
    'invalid',
  ].map(closestPoints => ({ closestPoints })),
)('rejects malformed closest-point coordinates: %j', async ({ closestPoints }) => {
  const { client, ports } = setup(),
    task = client.run({ kind: 'inspect', bodies: [] })
  ports[0].reply({
    ok: true,
    result: [{ a: 'A', b: 'B', gapMm: 1, overlapMm3: 0, closestPoints, displayMeshOnly: true }],
  })
  await expect(task).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
})
it('preserves closest-point witnesses through the worker response', async () => {
  const { client, ports } = setup(),
    task = client.run({ kind: 'inspect', bodies: [] })
  const result = [
    {
      a: 'A',
      b: 'B',
      gapMm: 1,
      overlapMm3: 0,
      closestPoints: [
        [0, 0, 0],
        [1, 0, 0],
      ],
      displayMeshOnly: true,
    },
  ]
  ports[0].reply({ ok: true, result })
  await expect(task).resolves.toEqual(result)
})

it('checks mesh-contact indices against the requested mesh', async () => {
  const { client, ports } = setup()
  const mesh = { positions: new Float64Array([0, 0, 0, 1, 0, 0, 0, 1, 0]), indices: new Uint32Array([0, 1, 2]) }
  const first = client.run({ kind: 'meshContacts', mesh })
  const clean = {
    scope: 'display-mesh-all-contacts',
    relativeTolerance: 1e-9,
    contact: null,
    contacts: [],
    triangleIds: [],
    lines: [],
    complete: true,
    stopReason: null,
    work: 1,
    maxWork: 200_000,
    maxContacts: 10_000,
  }
  ports[0].reply({ ok: true, result: clean })
  await expect(first).resolves.toMatchObject({ contact: null })
  const bad = client.run({ kind: 'meshContacts', mesh })
  const invalid = { triangles: [0, 9], point: [0, 0, 0], sharedVertices: 0, toleranceMm: 1e-9 }
  ports[0].reply({ ok: true, result: { ...clean, contact: invalid, contacts: [invalid] } })
  await expect(bad).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
})

it('rejects malformed profile diagnostics instead of exposing them to the scene', async () => {
  const { client, ports } = setup()
  const document = { version: 1 as const, sketches: [], bodies: [] }
  const pending = client.run({ kind: 'profilePrepare', document, ids: [], tolerance: 0.01 })
  ports[0].reply({
    ok: true,
    result: {
      document,
      id: 'a',
      plane: { origin: [0, 0, 0], u: [1, 0, 0], v: [0, 1, 0] },
      report: {
        accepted: false,
        reason: 'endpoint-topology',
        points: [],
        connectors: [],
        defects: [{ chain: 0, end: 'start', point: [Infinity, 0], kind: 'gap', candidates: [] }],
      },
    },
  })
  await expect(pending).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
  expect(ports[0].terminate).toHaveBeenCalledOnce()
})

it('refuses a contradictory NURBS certificate before it reaches Apply', async () => {
  const { client, ports } = setup(),
    document = { version: 1 as const, sketches: [], bodies: [] }
  const pending = client.run({
    kind: 'nurbsRefit',
    document,
    options: { operation: 'nurbs-reduce', id: 'curve', axis: 'u', degree: 1, controlCount: 2, maxError: 0.01 },
  })
  ports[0].reply({
    ok: true,
    result: {
      document,
      certificate: {
        version: 'nurbs-foundation/1',
        accepted: true,
        rolledBack: true,
        evidence: { toleranceIdentity: { canonical: 'test' } },
      },
    },
  })
  await expect(pending).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
  expect(ports[0].terminate).toHaveBeenCalledOnce()
})

it('preserves incomplete mesh inspection and rejects contradictory completion claims', async () => {
  const mesh = { positions: new Float64Array([0, 0, 0, 1, 0, 0, 0, 1, 0]), indices: new Uint32Array([0, 1, 2]) }
  const partial = {
    scope: 'display-mesh-all-contacts',
    relativeTolerance: 1e-9,
    contact: null,
    contacts: [],
    triangleIds: [],
    lines: [],
    complete: false,
    stopReason: 'work-limit',
    work: 1,
    maxWork: 1,
    maxContacts: 10_000,
  }
  const { client, ports } = setup(),
    first = client.run({ kind: 'meshContacts', mesh, maxWork: 1 })
  ports[0].reply({ ok: true, result: partial })
  await expect(first).resolves.toMatchObject({ complete: false, contacts: [] })
  const second = client.run({ kind: 'meshContacts', mesh, maxWork: 1 })
  ports[0].reply({ ok: true, result: { ...partial, complete: true } })
  await expect(second).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
})

it('terminates a curve-distance request and ignores its late reply after restart', async () => {
  const { client, ports } = setup(),
    curve = {
      degree: 1,
      knots: [0, 0, 1, 1],
      controlPoints: [
        [0, 0],
        [1, 0],
      ],
      weights: [1, 1],
    }
  const job = { kind: 'curveDistance' as const, a: curve, b: curve, toleranceMm: 0.001, maxCells: 100 }
  const first = client.run(job),
    old = ports[0].onmessage
  const rejected = expect(first).rejects.toMatchObject({ name: 'AbortError' })
  client.cancel()
  await rejected
  expect(ports[0].terminate).toHaveBeenCalledOnce()
  const second = client.run(job),
    result = {
      method: 'interval-de-boor-pair-subdivision',
      distanceIntervalMm: [0, 1e-12],
      parameters: [0, 0],
      points: [
        [0, 0],
        [0, 0],
      ],
      pointEnclosures: [
        [
          [0, 0],
          [0, 0],
        ],
        [
          [0, 0],
          [0, 0],
        ],
      ],
      converged: true,
      reason: 'tolerance',
      cells: 1,
      maxCells: 100,
      toleranceMm: 0.001,
    }
  old?.({
    data: { version: 1, id: 1, kind: 'curveDistance', ok: true, result: { ...result, maxCells: 1 } },
  } as MessageEvent)
  ports[1].reply({ ok: true, result })
  await expect(second).resolves.toEqual(result)
})

it('observes stage timings only for the accepted response without changing settlement', async () => {
  const { client, ports } = setup(),
    onTiming = vi.fn((_timing: import('../src/kernel/mainSolidWorkerClient').MainSolidTiming) => {
      throw new Error('observer failure')
    })
  const task = client.run({ kind: 'inspect', bodies: [] }, { onTiming })
  expect(ports[0].postMessage.mock.lastCall![0].traceTiming).toBe(true)
  ports[0].reply({ id: 0, ok: true, result: [], timing: { warmupMs: 1, executeMs: 2, prepareMs: 3 } })
  await expect(task).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
  expect(onTiming).not.toHaveBeenCalled()
  const retry = client.run({ kind: 'inspect', bodies: [] }, { onTiming })
  ports[1].reply({ ok: true, result: [], timing: { warmupMs: 1, executeMs: 2, prepareMs: 3 } })
  await expect(retry).resolves.toEqual([])
  expect(onTiming).toHaveBeenCalledTimes(1)
  expect(onTiming.mock.calls[0][0]).toMatchObject({ warmupMs: 1, executeMs: 2, prepareMs: 3 })
})
it('keeps timing optional and ignores malformed diagnostic values', async () => {
  const { client, ports } = setup(),
    onTiming = vi.fn()
  const first = client.run({ kind: 'inspect', bodies: [] })
  expect(ports[0].postMessage.mock.lastCall![0].traceTiming).toBeUndefined()
  ports[0].reply({ ok: true, result: [] })
  await first
  const next = client.run({ kind: 'inspect', bodies: [] }, { onTiming })
  ports[0].reply({ id: 1, ok: true, result: [], timing: { warmupMs: 1, executeMs: 2, prepareMs: 3 } })
  expect(onTiming).not.toHaveBeenCalled()
  ports[0].reply({ ok: true, result: [], timing: { warmupMs: NaN, executeMs: 2, prepareMs: 3 } })
  await expect(next).resolves.toEqual([])
  expect(onTiming).not.toHaveBeenCalled()
})
it('reports a typed operation failure but never reports a late cancelled response', async () => {
  const { client, ports } = setup(),
    onTiming = vi.fn(),
    timing = { warmupMs: 1, executeMs: 2, prepareMs: 0 }
  const failure = client.run({ kind: 'inspect', bodies: [] }, { onTiming })
  ports[0].reply({ ok: false, error: { name: 'Error', code: 'CAD_OPERATION', message: 'known failure' }, timing })
  await expect(failure).rejects.toMatchObject({ code: 'CAD_OPERATION' })
  expect(onTiming).toHaveBeenCalledTimes(1)
  expect(onTiming.mock.calls[0][0].clientElapsedMs).toBeGreaterThanOrEqual(0)
  const controller = new AbortController()
  const pending = client.run({ kind: 'inspect', bodies: [] }, { onTiming, signal: controller.signal })
  const rejected = expect(pending).rejects.toMatchObject({ code: 'CAD_CANCELLED' })
  const late = ports[0].onmessage!,
    request = ports[0].postMessage.mock.lastCall![0]
  controller.abort()
  await rejected
  late({ data: { version: 1, id: request.id, kind: 'inspect', ok: true, result: [], timing } } as MessageEvent)
  expect(onTiming).toHaveBeenCalledTimes(1)
})

const topologyResult = () => ({
  densities: [0.4],
  areasMm2: [40],
  volumeMm3: 400000,
  targetVolumeMm3: 400000,
  compliancesNmm: [125],
  initialComplianceNmm: 50,
  complianceNmm: 125,
  iterations: 1,
  converged: true,
  maxDensityChange: 0.6,
  activeMembers: [],
  axialForcesN: [[1000]],
})
const topologyJob = () => {
  const { forcesN: _forcesN, ...structure } = model()
  return {
    kind: 'trussTopology' as const,
    model: structure,
    cases: [
      {
        weight: 1,
        forcesN: [
          [0, 0, 0],
          [1000, 0, 0],
        ] as [number, number, number][],
      },
    ],
    options: { volumeFraction: 0.4, penalty: 1 },
  }
}

it('accepts a complete SIMP response with request-sized arrays', async () => {
  const { client, ports } = setup(),
    task = client.run(topologyJob())
  ports[0].reply({ ok: true, result: topologyResult() })
  await expect(task).resolves.toEqual(topologyResult())
})

it.each([{ densities: [NaN] }, { densities: [] }, { axialForcesN: [[NaN]] }, { axialForcesN: [[]] }])(
  'rejects malformed SIMP arrays: %j',
  async patch => {
    const { client, ports } = setup(),
      task = client.run(topologyJob())
    ports[0].reply({ ok: true, result: { ...topologyResult(), ...patch } })
    await expect(task).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
  },
)

const profile = () => ({
  designation: 'IPE 200',
  family: 'ipe' as const,
  heightMm: 200,
  flangeWidthMm: 100,
  webThicknessMm: 5.6,
  flangeThicknessMm: 8.5,
  areaMm2: 2800,
  massKgM: 22,
  iStrongMm4: 19400000,
  iWeakMm4: 1400000,
  wStrongMm3: 194000,
  wWeakMm3: 28000,
  jMm4: 70000,
  cwMm6: 13000000000,
})

it('accepts one complete catalogue and rejects duplicates or non-finite properties', async () => {
  const { client, ports } = setup()
  const valid = client.run({ kind: 'structuralProfiles' })
  ports[0].reply({ ok: true, result: [profile()] })
  await expect(valid).resolves.toEqual([profile()])
  for (const result of [[profile(), profile()], [{ ...profile(), areaMm2: NaN }]]) {
    const task = client.run({ kind: 'structuralProfiles' })
    ports.at(-1)!.reply({ ok: true, result })
    await expect(task).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
  }
})

it('accepts complete field meshes and rejects duplicate force groups', async () => {
  const { trussFieldMeshes } = await import('../src/kernel/trussFieldMeshes')
  const { client, ports } = setup(),
    job = { kind: 'trussField' as const, model: model(), result: response(), markerMm: 1 }
  const meshes = trussFieldMeshes(job.model, job.result, job.markerMm)
  const valid = client.run(job)
  ports[0].reply({ ok: true, result: meshes })
  await expect(valid).resolves.toEqual(meshes)
  const invalid = client.run(job)
  ports[0].reply({ ok: true, result: [meshes[0], meshes[0]] })
  await expect(invalid).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
})

const screeningJob = () => ({
  kind: 'trussScreening' as const,
  model: model(),
  responses: [response()],
  limits: { tensionMpa: 80, compressionMpa: 40, safetyFactor: 2 },
})
const screeningRows = () => [
  { memberIndex: 0, utilization: 1.25, governingResponse: 0, stressMpa: 50, status: 'overloaded' as const },
]
it('accepts ranked axial screening and rejects inconsistent rows', async () => {
  const { client, ports } = setup()
  const valid = client.run(screeningJob())
  ports[0].reply({ ok: true, result: screeningRows() })
  await expect(valid).resolves.toEqual(screeningRows())
  for (const result of [
    [{ ...screeningRows()[0], utilization: NaN }],
    [{ ...screeningRows()[0], governingResponse: 1 }],
    [{ ...screeningRows()[0], status: 'low-demand' }],
  ]) {
    const task = client.run(screeningJob())
    ports.at(-1)!.reply({ ok: true, result })
    await expect(task).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
  }
})

const printProfile = () => ({
  material: 'PETG',
  grade: 'Synthetic specimen',
  propertySource: 'Regression only',
  nozzleMm: 0.4,
  lineWidthMm: 0.45,
  layerHeightMm: 0.2,
  nozzleTempC: 240,
  bedTempC: 80,
})
const validatedPrintProfile = () => ({
  profile: printProfile(),
  warnings: [] as string[],
  propertyModel: 'user-supplied-isotropic-axial',
})
it('binds validated print conditions to their request and rejects malformed warnings', async () => {
  const { client, ports } = setup(),
    job = { kind: 'printStrengthProfile' as const, profile: printProfile() }
  const valid = client.run(job)
  ports[0].reply({ ok: true, result: validatedPrintProfile() })
  await expect(valid).resolves.toEqual(validatedPrintProfile())
  for (const result of [
    { ...validatedPrintProfile(), profile: { ...printProfile(), nozzleTempC: 250 } },
    { ...validatedPrintProfile(), warnings: ['layer-above-80-percent-nozzle', 'layer-above-80-percent-nozzle'] },
    { ...validatedPrintProfile(), warnings: ['unknown-warning'] },
  ]) {
    const task = client.run(job)
    ports.at(-1)!.reply({ ok: true, result })
    await expect(task).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
  }
})

const thermalResult = () => ({
  modelKind: 'measured-bilinear-isotropic-axial-v1',
  youngMpa: 1500,
  tensionMpa: 30,
  compressionMpa: 45,
  nozzleBracketC: [240, 240],
  serviceBracketC: [20, 60],
})
it('accepts measured thermal properties and rejects inconsistent results', async () => {
  const { client, ports } = setup(),
    profile = printProfile(),
    job = {
      kind: 'thermalStrength' as const,
      request: {
        profile,
        calibrationProfile: { ...profile },
        serviceTempC: 40,
        samples: [
          { nozzleTempC: 240, serviceTempC: 20, youngMpa: 2000, tensionMpa: 40, compressionMpa: 60 },
          { nozzleTempC: 240, serviceTempC: 60, youngMpa: 1000, tensionMpa: 20, compressionMpa: 30 },
        ],
      },
    }
  const valid = client.run(job)
  ports[0].reply({ ok: true, result: thermalResult() })
  await expect(valid).resolves.toEqual(thermalResult())
  for (const result of [
    { ...thermalResult(), youngMpa: NaN },
    { ...thermalResult(), modelKind: 'unmeasured-model' },
    { ...thermalResult(), serviceBracketC: [60, 20] },
    { ...thermalResult(), nozzleBracketC: [NaN, 240] },
  ]) {
    const task = client.run(job)
    ports.at(-1)!.reply({ ok: true, result })
    await expect(task).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
  }
})

type Wire = { document: unknown; retainAs?: string; delta?: boolean }

it('keeps a drag base resident: first request sends it once, later requests send its key and get deltas', async () => {
  const { client, ports } = setup()
  const doc = {
    version: 1,
    sketches: [],
    bodies: [
      { id: 'a', name: 'a', mesh: { positions: [0, 0, 0, 1, 0, 0, 0, 1, 0], indices: [0, 1, 2] } },
      { id: 'b', name: 'b', mesh: { positions: [0, 0, 0, 1, 0, 0, 0, 1, 0], indices: [0, 1, 2] } },
    ],
  } as unknown as DirectDocument
  const options: SolidSceneEditOptions = {
    operation: 'transform',
    id: 'a',
    ids: ['a'],
    createdId: '',
    x: 1,
    y: 0,
    z: 0,
    axis: 'z',
    angle: 0,
    scale: 1,
  }
  const moved = { ...doc.bodies[0], mesh: { positions: [1, 0, 0, 2, 0, 0, 1, 1, 0], indices: [0, 1, 2] } }
  const first = client.run({ kind: 'sceneEdit', document: doc, options }, { residentDocument: { text: () => 'TEXT' } })
  const sent = ports[0].postMessage.mock.lastCall![0].job as unknown as Wire
  expect(sent.document).toBe('TEXT')
  expect(sent.delta).toBe(true)
  expect(typeof sent.retainAs).toBe('string')
  ports[0].reply({
    ok: true,
    result: {
      delta: 1,
      keys: ['version', 'sketches', 'bodies'],
      fields: {},
      collections: { sketches: [], bodies: [moved, 'b'] },
    },
  })
  const result = await first
  expect(result.bodies[0]).toEqual(moved)
  expect(result.bodies[1]).toBe(doc.bodies[1])
  const second = client.run({ kind: 'sceneEdit', document: doc, options }, { residentDocument: {} })
  expect((ports[0].postMessage.mock.lastCall![0].job as unknown as Wire).document).toEqual({ resident: sent.retainAs })
  ports[0].reply({ ok: false, error: { name: 'Error', code: 'CAD_RESIDENT_MISSING', message: 'gone' } })
  await expect(second).rejects.toMatchObject({ code: 'CAD_RESIDENT_MISSING' })
  const third = client.run({ kind: 'sceneEdit', document: doc, options }, { residentDocument: {} })
  const resent = ports[0].postMessage.mock.lastCall![0].job as unknown as Wire
  expect(resent.document).toBe(doc)
  expect(resent.retainAs).not.toBe(sent.retainAs)
  ports[0].reply({ ok: true, result: { delta: 1, keys: ['version'], fields: {}, collections: { bodies: ['zzz'] } } })
  await expect(third).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
})

it('runs without residency exactly as before when the option is absent', async () => {
  const { client, ports } = setup()
  const doc = { version: 1, sketches: [], bodies: [] } as unknown as DirectDocument
  const task = client.run({
    kind: 'sceneEdit',
    document: doc,
    options: {
      operation: 'group-create',
      id: '',
      ids: [],
      createdId: '',
      x: 0,
      y: 0,
      z: 0,
      axis: 'z',
      angle: 0,
      scale: 1,
      group: 'G',
    },
  })
  const job = ports[0].postMessage.mock.lastCall![0].job as unknown as Wire
  expect(job.document).toBe(doc)
  expect(job.retainAs).toBeUndefined()
  expect(job.delta).toBeUndefined()
  ports[0].reply({ ok: true, result: doc })
  await expect(task).resolves.toBe(doc)
})

it('rebuilds a Boolean answered as a delta against the sent document', async () => {
  const { client, ports } = setup()
  const tri = { positions: [0, 0, 0, 1, 0, 0, 0, 1, 0], indices: [0, 1, 2] }
  const doc = {
    version: 1,
    sketches: [],
    bodies: [
      { id: 'a', name: 'a', mesh: tri },
      { id: 'b', name: 'b', mesh: tri },
      { id: 'c', name: 'c', mesh: tri },
    ],
  } as unknown as DirectDocument
  const union = { id: 'u', name: 'u', mesh: tri }
  const options = { operation: 'union' as const, a: ['a'], b: ['b'], segments: 24, ru: false }
  const task = client.run({ kind: 'boolean', document: doc, options }, { documentDelta: true })
  const job = ports[0].postMessage.mock.lastCall![0].job as unknown as Wire
  expect(job.document).toBe(doc)
  expect(job.delta).toBe(true)
  ports[0].reply({
    ok: true,
    result: {
      exact: true,
      toleranceMm: 0,
      resultId: 'u',
      document: {
        delta: 1,
        keys: ['version', 'sketches', 'bodies'],
        fields: {},
        collections: { sketches: [], bodies: ['c', union] },
      },
    },
  })
  const result = await task
  expect(result.resultId).toBe('u')
  expect(result.document.bodies[0]).toBe(doc.bodies[2])
  expect(result.document.bodies[1]).toEqual(union)
  const bad = client.run({ kind: 'boolean', document: doc, options }, { documentDelta: true })
  ports[0].reply({
    ok: true,
    result: {
      exact: true,
      toleranceMm: 0,
      resultId: null,
      document: { delta: 1, keys: ['bodies'], fields: {}, collections: { bodies: ['missing'] } },
    },
  })
  await expect(bad).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
})

it('sends a restore base only with the published document and rebuilds the delta from it', async () => {
  const { client, ports } = setup()
  const tri = { positions: [0, 0, 0, 1, 0, 0, 0, 1, 0], indices: [0, 1, 2] }
  const doc = {
    version: 1,
    sketches: [],
    bodies: [
      { id: 'a', name: 'a', mesh: tri },
      { id: 'b', name: 'b', mesh: tri },
    ],
  } as unknown as DirectDocument
  const renamed = { id: 'b', name: 'renamed', mesh: tri }
  const task = client.run({ kind: 'restoreDocument', text: '{}', base: '{"version":1}' }, { restoreBase: doc })
  expect((ports[0].postMessage.mock.lastCall![0].job as { base?: string }).base).toBe('{"version":1}')
  ports[0].reply({
    ok: true,
    result: {
      delta: 1,
      keys: ['version', 'sketches', 'bodies'],
      fields: {},
      collections: { sketches: [], bodies: ['a', renamed] },
    },
  })
  const result = await task
  expect(result.bodies[0]).toBe(doc.bodies[0])
  expect(result.bodies[1]).toEqual(renamed)
  const full = client.run({ kind: 'restoreDocument', text: '{}', base: '{"version":1}' })
  expect('base' in ports[0].postMessage.mock.lastCall![0].job).toBe(false)
  ports[0].reply({ ok: true, result: doc })
  await expect(full).resolves.toBe(doc)
})

it('carries the optional field and target ids of a coded refusal and rejects malformed or unknown error keys', async () => {
  const { client, ports } = setup()
  const marked = client.run({ kind: 'truss', model: model() })
  ports[0].reply({
    ok: false,
    error: {
      name: 'DirectInputError',
      code: 'DIRECT_CURVES_DISTINCT',
      message: 'Choose distinct curves.',
      field: 'radius',
      target: ['c1', 'c2'],
    },
  })
  await expect(marked).rejects.toMatchObject({
    code: 'DIRECT_CURVES_DISTINCT',
    field: 'radius',
    targetIds: ['c1', 'c2'],
  })
  const plain = client.run({ kind: 'truss', model: model() })
  ports[0].reply({ ok: false, error: { name: 'Error', code: 'BREP_INVALID_INPUT', message: 'x' } })
  const error = await plain.catch(e => e)
  expect(error).toMatchObject({ code: 'BREP_INVALID_INPUT', targetIds: [] })
  expect('field' in error).toBe(false)
  for (const bad of [
    { field: '' },
    { field: 'x'.repeat(65) },
    { field: 3 },
    { target: [] },
    { target: [''] },
    { target: 'c1' },
    { target: Array.from({ length: 65 }, (_, i) => 'b' + i) },
    { extra: true },
  ]) {
    const run = client.run({ kind: 'truss', model: model() })
    ports.at(-1)!.reply({ ok: false, error: { name: 'Error', code: 'BREP_INVALID_INPUT', message: 'x', ...bad } })
    await expect(run, JSON.stringify(bad)).rejects.toMatchObject({ code: 'CAD_PROTOCOL' })
  }
})

it('keeps a preview-only G2 rim and rejects an inconsistent commit qualification', async () => {
  const {client, ports} = setup()
  const brep = createBrepBox([0, 0, 0], [2, 2, 2])
  const body = {id: 'rim', name: 'Rim', brep, mesh: {positions: [0, 0, 0, 1, 0, 0, 0, 1, 0], indices: [0, 1, 2]}}
  const request = {kind: 'circularRimG2Preview', body, edges: [0], setback: 1} as const
  const job: MainSolidJob = {...request, edges: [...request.edges]}
  const qualification = {status: 'preview-only', commitAllowed: false, globalEmbeddingProof: 'unqualified', boundaryAgreement: 'within-tolerance'}
  const result = {body, sourceBodyIdentity: brep.topologyIds!.bodies[0], evidence: {model: brep, qualification}}

  const preview = client.run(job)
  ports[0].reply({ok: true, result})
  await expect(preview).resolves.toEqual(result)

  const exactBoundary = {...result, evidence: {model: brep, qualification: {...qualification, boundaryAgreement: 'exact'}}}
  const pendingEmbedding = client.run(job)
  ports[0].reply({ok: true, result: exactBoundary})
  await expect(pendingEmbedding).resolves.toEqual(exactBoundary)

  const invalid = client.run(job)
  ports[0].reply({ok: true, result: {...result, evidence: {model: brep, qualification: {...qualification, commitAllowed: true}}}})
  await expect(invalid).rejects.toMatchObject({code: 'CAD_PROTOCOL'})
})
