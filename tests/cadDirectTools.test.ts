import { McpServer } from '@modelcontextprotocol/server'
import { beforeAll, afterAll, describe, expect, it } from 'vitest'
import { registerCadKernelTools } from '../src/mcp/cadKernel/tools'
import { CodeModeBackendBridge } from '../src/mcp/codeMode/backendBridge'
import { executeCodeModeScript } from '../src/mcp/codeMode/executeSandbox'
import { parseOsvCliArgs } from '../src/mcp/openCli/cliParser'

import type { DirectState, DirectReport, DirectOperation, NurbsBrep } from '../src/kernel/geometry/brep'

let bridge: CodeModeBackendBridge
beforeAll(async () => {
  const server = new McpServer({ name: 'direct-edits', version: '1' })
  registerCadKernelTools(server)
  bridge = await CodeModeBackendBridge.connect(server)
})
afterAll(async () => {
  await bridge?.close()
})

async function cli<T>(name: string, args: object): Promise<T> {
  const cmd = parseOsvCliArgs(['call', name, '--args', JSON.stringify(args)])
  if (cmd.kind !== 'call') throw Error('Expected a direct tool invocation')
  const response = await bridge.invokeTool(cmd.toolName, cmd.args, { readOnly: true })
  if (!response.ok) throw Error(JSON.stringify(response.value))
  return response.value as T
}

const torus = { kind: 'torus', major: 7, minor: 2, axis: [0, 0.6, 0.8], center: [3, 4, -1] }
const move = { kind: 'move', scope: 'carrier', face: 8, vectorMm: [2, -4, 1] }
const offset = { kind: 'offset', scope: 'carrier', face: 4, distanceMm: 0.5 }
type EditResult = { model: NurbsBrep; edit: DirectOperation<string>; report: DirectReport }

describe('direct B-rep editing through MCP, Code Mode and OpenCLI', () => {
  it('binds the profile edit to a precise gear and keeps neighboring teeth through all three clients', async () => {
    const gear = { kind: 'gear', module: 1.5, teeth: 6, height: 4 }
    const edit = {
      kind: 'tooth',
      gear,
      sector: 5,
      flank: 1,
      pole: 2,
      offsetMm: [0.001, -0.0005],
      preserveTangents: true,
    }
    const one = await cli<EditResult>('brep_direct_edit', { model: gear, edit })
    expect(one.report).toMatchObject({
      closed: true,
      tangentControlsPreserved: true,
      nominalInvoluteCertified: false,
      winding: [1],
    })
    const index = one.model.topologyIds!.edges.indexOf(one.report.bottomEdgeId!)
    expect(one.model.edges[index]!.curve.controlPoints[2]).toEqual([...one.report.controlAfterMm!, 0])
    for (const invalid of [
      { pole: 1 },
      { offsetMm: [0, 0] },
      { sector: 6 },
      { gear: { ...gear, teeth: 7 } },
      { gear: { ...gear, spare: 1 } },
    ]) {
      const value = await bridge.invokeTool('brep_direct_edit', { model: gear, edit: { ...edit, ...invalid } })
      expect(value.ok).toBe(false)
    }
    const run = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30_000,
      code: `
        const edit=${JSON.stringify(edit)}
        const a=await tools.brep_direct_edit({model:edit.gear,edit})
        const b=await tools.brep_direct_edit({model:a.model,edit:{...edit,sector:0,flank:0}})
        return {first:a.report.bottomEdgeId,other:b.report.bottomEdgeId,closed:b.report.closed}
      `,
    })
    expect(run.result).toMatchObject({ first: one.report.bottomEdgeId, closed: true })
    expect((run.result as { other: string }).other).not.toEqual(one.report.bottomEdgeId)
  }, 180000)

  it('preserves face IDs across oblique carrier edits and rejects a mismatched current body', async () => {
    const a = await cli<DirectState>('brep_direct_history', { action: 'create', model: torus })
    const b = await cli<DirectState>('brep_direct_history', {
      action: 'commit',
      document: a.document,
      current: a.model,
      change: { type: 'append', id: 'size', edit: offset },
    })
    expect(b.steps[0]?.edit).toEqual({ ...offset, face: a.model.topologyIds!.faces[4] })
    expect(b.steps[0]?.report?.volumeAfterMm3).toBeCloseTo(2 * Math.PI ** 2 * 7 * 2.5 ** 2, 7)
    const one = await cli<EditResult>('brep_direct_edit', { model: torus, edit: offset })
    expect(one.model).toEqual(b.model)
    expect(one.report.closed).toBe(true)
    const c = await cli<DirectState>('brep_direct_history', { action: 'undo', document: b.document, current: b.model })
    expect(c.model).toEqual(a.model)
    expect(c.document.events).toHaveLength(1)
    const wrong = { action: 'undo', document: b.document, current: a.model }
    expect((await bridge.invokeTool('brep_direct_history', wrong)).ok).toBe(false)
    expect(
      (await bridge.invokeTool('brep_direct_edit', { model: b.model, edit: { ...move, face: 'e:' + '0'.repeat(32) } }))
        .ok,
    ).toBe(false)
    const damaged = structuredClone(c.document)
    damaged.events[0]!.change.id = 'rewrite'
    expect((await bridge.invokeTool('brep_direct_history', { action: 'redo', document: damaged })).ok).toBe(false)
    expect(
      (await bridge.invokeTool('brep_direct_history', { action: 'replay', document: c.document, cursor: 1 })).ok,
    ).toBe(false)
  }, 180_000)
  it('runs an edit tree and a caller-selected support change inside Code Mode', async () => {
    const run = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30_000,
      code: `
      const root=await tools.brep_direct_history({action:"create",model:${JSON.stringify(torus)}})
      const add=async (s,id,edit)=>tools.brep_direct_history({action:"commit",document:s.document,
        current:s.model,change:{type:"append",id,edit}})
      const a=await add(root,"grow",${JSON.stringify(offset)})
      const b=await add(a,"translate",${JSON.stringify(move)})
      const c=await tools.brep_direct_history({action:"commit",document:b.document,current:b.model,
        change:{type:"reorder",id:"translate",index:0}})
      const d=await tools.brep_direct_edit({model:c.model, edit:{kind:"replace",face:c.steps[1].edit.face,
        target:{kind:"torus",majorMm:8,minorMm:1.5}}})
      return {ids:c.steps.map(s=>s.id),volume:d.report.volumeAfterMm3,closed:d.report.closed}`,
    })
    expect(run.result).toEqual({
      ids: ['translate', 'grow'],
      volume: expect.closeTo(2 * Math.PI ** 2 * 8 * 1.5 ** 2, 7),
      closed: true,
    })
  }, 180_000)
  it('keeps a dry run reversible and removes only the feature recognized on this model', async () => {
    const root = await cli<DirectState>('brep_direct_history', {
      action: 'create',
      model: { kind: 'block', min: [0, 0, 0], max: [40, 30, 20] },
    })
    const m = root.model
    const edge = m.edges.findIndex(({ vertices: [i, j] }) => m.vertices[i]!.point[2] !== m.vertices[j]!.point[2])
    const { model } = await cli<EditResult>('brep_direct_edit', {
      model: m,
      edit: { kind: 'fillet', edge, radiusMm: 1 },
    })
    const scan = await cli<EditResult>('brep_direct_edit', { model, edit: { kind: 'recognize' } })
    const found = scan.report.features!.find(x => x.kind === 'fillet')!
    expect(found.size.radiusMinMm).toBeCloseTo(1)
    const dry = await cli<EditResult>('brep_direct_edit', {
      model,
      edit: { kind: 'defeature', holes: false, pockets: false, fillets: true, dryRun: true },
    })
    expect(dry.model).toEqual(model)
    expect(dry.report.removedFeatures?.[0]?.kind).toBe('fillet')
    const edit = { kind: 'remove', feature: 'fillet', faceIds: found.faceIds }
    const removed = await cli<EditResult>('brep_direct_edit', { model, edit })
    expect(removed.report.volumeAfterMm3).toBeCloseTo(24000)
    expect((await bridge.invokeTool('brep_direct_edit', { model: removed.model, edit })).ok).toBe(false)
  }, 180_000)
})

it('passes canonical vertex selection through all three direct edit interfaces', async () => {
  const model = { kind: 'block', min: [0, 0, 0], max: [8, 6, 4] }
  const a = await cli<EditResult>('brep_direct_edit', { model, edit: { kind: 'split-edge', edge: 0, parameter: 0.25 } })
  expect(a.report.vertexId).toMatch(/^v:/)
  const vertex = a.report.vertexId!
  const b = await cli<EditResult>('brep_direct_edit', {
    model: a.model,
    edit: { kind: 'join-edges', edge: 12, vertex },
  })
  expect(b.model.vertices).toHaveLength(8)
  expect(b.model.edges).toHaveLength(12)
  expect(b.report.closed).toBe(true)
  const run = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `
    const root=await tools.brep_direct_history({action:"create",model:${JSON.stringify(model)}})
    const ring=root.model.loops[root.model.faces[0].outer].coedges
    const points=ring.map(c=>root.model.edges[c.edge].vertices[c.reversed?1:0])
    const result=await tools.brep_direct_edit({model:root.model,edit:{kind:'split-face',face:0,vertices:[points[0],points[2]]}})
    const joined=await tools.brep_direct_edit({model:result.model,edit:{kind:'join-faces',edge:result.report.edgeId}})
    return {split:result.model.faces.length,joined:joined.model.faces.length,ids:result.edit.vertices}
  `,
  })
  expect(run.result).toMatchObject({
    split: 7,
    joined: 6,
    ids: [expect.stringMatching(/^v:/), expect.stringMatching(/^v:/)],
  })
  for (const bad of [[0], [0, 1, 2], ['f:' + 'a'.repeat(32), 1], [1, 1], [0, 2, 1, 3], Array(34).fill(0)]) {
    expect(
      (await bridge.invokeTool('brep_direct_edit', { model, edit: { kind: 'split-face', face: 0, vertices: bad } })).ok,
    ).toBe(false)
  }
}, 180000)

it('cuts a face with a hole along several lines and joins it back', async () => {
  const shape = { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], outerRadius: 10, innerRadius: 4, height: 3 }
  const { model } = await cli<{ model: NurbsBrep }>('brep_make_primitive', { shape })
  const face = model.faces.findIndex(f => f.holes.length === 1)
  const at = (x: number, y: number) => {
    const wires = [model.faces[face]!.outer, ...model.faces[face]!.holes].flatMap(w => model.loops[w]!.coedges)
    const ends = wires.flatMap(c => model.edges[c.edge]!.vertices)
    const near = (v: number) => Math.hypot(model.vertices[v]!.point[0] - x, model.vertices[v]!.point[1] - y) < 1e-9
    return ends.find(near)!
  }
  const vertices = [at(10, 0), at(4, 0), at(-4, 0), at(-10, 0)]
  const cut = await cli<EditResult>('brep_direct_edit', { model, edit: { kind: 'split-face', face, vertices } })
  expect(cut.report.childIds).toHaveLength(2)
  expect(cut.report.holeCounts).toEqual([0, 0])
  expect(cut.model.faces).toHaveLength(model.faces.length + 1)
  const joined = await cli<EditResult>('brep_direct_edit', {
    model: cut.model,
    edit: { kind: 'join-faces', edge: cut.report.edgeId },
  })
  expect(joined.model.faces).toHaveLength(model.faces.length)
  expect(joined.model.edges).toHaveLength(model.edges.length)
  expect(joined.model.faces.filter(f => f.holes.length === 1)).toHaveLength(2)
}, 180_000)

it('transfers external AP203, AP214 and AP242 geometry with protocol and trim diagnostics', async () => {
  const { readFileSync } = await import('node:fs')
  const input = (name: string) => ({
    format: 'step',
    maxCells: 1000000,
    text: readFileSync('crates/cad-step/tests/fixtures/' + name + '.step', 'utf8'),
  })
  const op = 'brep_exchange_import'
  const report = await cli<{ report: { protocol: string; metadataLoss: string[]; trimRepairs: { action: string }[] } }>(
    op,
    input('sphere-ap203'),
  )
  expect(report.report.protocol).toBe('AP203')
  expect(report.report.metadataLoss).toContain('ap203.geometry_only')
  expect(report.report.trimRepairs[0]?.action).toBe('sphereVertexLoop')
  const torus = await bridge.invokeTool(op, input('torus-ap214'))
  expect(torus.ok).toBe(true)
  expect(torus.value).toMatchObject({
    report: { protocol: 'AP214', metadataLoss: expect.arrayContaining(['ap214.geometry_only']) },
  })
  const bore = input('inclined-bore-ap242')
  const result = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 60000,
    code: `const part=await tools.brep_exchange_import(${JSON.stringify(bore)})
          return [part.report.protocol,part.report.trimRepairs.map(r=>r.action),part.model.bodies.length]`,
  })
  expect(result.result).toEqual(['AP242', ['ellipticCylinderSection', 'ellipticCylinderSection'], 1])
  expect(
    (await bridge.invokeTool(op, { ...bore, text: bore.text.replace('8.022837491738', '8.122837491738') })).ok,
  ).toBe(false)
}, 120000)

it('shares simultaneous circular, bevel, G2 and G3 edge laws with all direct clients', async () => {
  const model = { kind: 'block', min: [0, 0, 0], max: [10, 8, 6] }
  const edit = {
    kind: 'blend',
    edges: [
      { kind: 'round', edge: 8, radiiMm: [0.8, 1.2, 0.7] },
      { kind: 'g2', edge: 9, face: 5, firstMm: [1.1, 0.9], otherMm: [1.4, 1.3] },
      { kind: 'g3', edge: 10, face: 3, firstMm: [1.2], otherMm: [2.1, 1.6] },
      { kind: 'chamfer', edge: 11, face: 4, firstMm: [1, 1.1], otherMm: [1.8, 0.8] },
    ],
  }
  const result = await cli<EditResult>('brep_direct_edit', { model, edit })
  expect(result.model.faces).toHaveLength(10)
  expect(result.report.degree).toEqual(2)
  expect(result.report.rails?.map(r => r.continuity).sort()).toEqual([0, 1, 2, 3])
  expect(result.report.minRemainingMm).toBeGreaterThan(4)
  expect(result.report.removedMm3).toBeGreaterThan(1)
  expect(result.edit).toMatchObject({
    edges: edit.edges.map(row => ({
      edge: expect.stringMatching(/^e:/),
      ...(row.face === undefined ? {} : { face: expect.stringMatching(/^f:/) }),
    })),
  })
  const script = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 60000,
    code: `
    const state=await tools.brep_direct_history({action:'create',model:${JSON.stringify(model)}})
    const next=await tools.brep_direct_history({action:'commit',document:state.document,current:state.model,
      change:{type:'append',id:'sides',edit:${JSON.stringify(edit)}}})
    const back=await tools.brep_direct_history({action:'undo',document:next.document,current:next.model})
    const again=await tools.brep_direct_history({action:'redo',document:back.document,current:back.model})
    return [again.resultHash===next.resultHash,again.steps[0].report.rails,back.model.faces.length]
  `,
  })
  expect(script.result).toEqual([true, result.report.rails, 6])
  for (const edges of [
    [],
    [edit.edges[0], edit.edges[0]],
    [{ ...edit.edges[1], face: 1 }],
    [{ ...edit.edges[0], radiiMm: [0] }],
    [{ ...edit.edges[0], radiiMm: Array(9).fill(1) }],
    [{ ...edit.edges[0], override: true }],
  ]) {
    expect((await bridge.invokeTool('brep_direct_edit', { model, edit: { kind: 'blend', edges } })).ok).toBe(false)
  }
}, 120000)

it('places the entire direct history in OpenCLI and Code Mode and rejects a non-affine frame', async () => {
  const op = 'brep_direct_history'
  const matrix = [
    [0, 0, 1, 2],
    [1, 0, 0, 3],
    [0, 1, 0, 4],
    [0, 0, 0, 1],
  ]
  const model = { kind: 'block', min: [0, 0, 0], max: [10, 8, 6] }
  const root = await cli<DirectState>(op, { action: 'create', model })
  const args = { action: 'place', matrix, document: root.document, current: root.model }
  const result = await cli<DirectState>(op, args)
  expect(result.document.source).toMatchObject({ kind: 'placed', matrix, stock: model })
  expect(result.model.vertices.map(v => v.point)).toEqual(
    root.model.vertices.map(({ point: [x, y, z] }) => [z + 2, x + 3, y + 4]),
  )
  const script = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 60000,
    code: `
  const start=await tools.brep_direct_history({action:'create',model:${JSON.stringify(model)}})
  const change={type:'append',id:'profile',edit:{kind:'blend',edges:[{kind:'round',edge:8,radiiMm:[0.5,1.25,.75]},{kind:'g2',edge:9,face:5,firstMm:[1],otherMm:[1.5]}]}}
  const edit=await tools.brep_direct_history({action:'commit',document:start.document,change})
  const from=await tools.brep_direct_history({action:'undo',document:edit.document})
  const placed=await tools.brep_direct_history({action:'place',matrix:${JSON.stringify(matrix)},document:from.document,current:from.model})
  const redo=await tools.brep_direct_history({action:'redo',document:placed.document,current:placed.model})
  return [placed.resultHash, redo.model.faces.length, redo.document.source.kind, redo.document.cursor]
  `,
  })
  expect(script.result).toEqual([result.resultHash, 8, 'placed', 1])
  for (const invalid of [matrix.slice(0, 3), [...matrix.slice(0, 3), [1, 0, 0, 1]], matrix.map(() => [0, 0, 0, 1])]) {
    expect((await bridge.invokeTool(op, { ...args, matrix: invalid })).ok).toBe(false)
  }
}, 120000)

it('exposes through cuts, closed cavity ownership and replay for printed grids', async () => {
  const model = { kind: 'block', min: [60, 2, -17], max: [76, 12, 3] }
  const edit = {
    kind: 'lighten',
    axis: 'y',
    pattern: 'grid',
    cellMm: 9,
    ribMm: 1.2,
    rimMm: 1,
    bottomMm: 0,
    topMm: 0,
    lineWidthMm: 0.4,
    perimeters: 2,
    seed: 42,
    jitter: 0.6,
  }
  const through = await cli<EditResult>('brep_direct_edit', { model, edit })
  expect(through.report).toMatchObject({
    capability: 'exact-prismatic-lightening/1',
    cutCount: 4,
    through: true,
    closedCavities: 0,
    depthMm: 10,
  })
  expect(through.report.removedMm3).toBeCloseTo(4 * 7.8 * 5.8 * 10, 7)
  expect(through.model.faces).toHaveLength(22)
  const script = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 60000,
    code: `
    const a=await tools.brep_direct_history({action:'create',model:${JSON.stringify(model)}})
    const raw=${JSON.stringify(edit)}
    const b=await tools.brep_direct_history({action:'commit',document:a.document,current:a.model,change:{type:'append',id:'cut',edit:raw}})
    const c=await tools.brep_direct_history({action:'commit',document:b.document,current:b.model,
      change:{type:'revise',id:'cut',edit:{...raw,bottomMm:2,topMm:3}}})
    const d=await tools.brep_direct_history({action:'undo',document:c.document,current:c.model})
    return [c.model.shells.length,c.steps[0].report.closedCavities,c.steps[0].report.removedMm3,b.resultHash===d.resultHash]
  `,
  })
  expect(script.result).toEqual([5, 4, expect.closeTo(4 * 7.8 * 5.8 * 5, 7), true])
  for (const delta of [
    { axis: 'u' },
    { pattern: 'spatial' },
    { perimeters: 2.5 },
    { seed: 1.3 },
    { ribMm: 0.2 },
    { topMm: 10 },
    { unknown: true },
  ]) {
    expect((await bridge.invokeTool('brep_direct_edit', { model, edit: { ...edit, ...delta } })).ok).toBe(false)
  }
}, 120000)

it('places a bore history after undo, verifies the hidden edit and revises the correct branch through all interfaces', async () => {
  type State = import('../src/kernel/geometry/brep').FeatureState
  const op = 'brep_feature_history'
  const stock = { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], innerRadius: 5, outerRadius: 12, height: 10 }
  const plan = { boreRadiusMm: 6, cutHeightMm: 10, ends: [{ kind: 'round', radiusMm: 0.4 }, { kind: 'sharp' }] }
  const root = await cli<State>(op, { action: 'create', kind: 'bore', stock, plan })
  const edited = await cli<State>(op, {
    action: 'revise',
    document: root.document,
    current: root.model,
    plan: { ...plan, boreRadiusMm: 7 },
  })
  expect(edited.checkedRevisions).toBe(2)
  const undo = await cli<State>(op, { action: 'undo', document: edited.document, current: edited.model })
  expect(undo.model).toEqual(root.model)
  const matrix = [
    [-1, 0, 0, 10],
    [0, 1, 0, 2],
    [0, 0, 1, 5],
    [0, 0, 0, 1],
  ]
  const placed = await cli<State>(op, { action: 'place', document: undo.document, current: undo.model, matrix })
  expect(placed.document.placement).toEqual(matrix)
  expect(placed.reportFrame).toBe('local')
  expect(placed.report).toEqual(root.report)
  expect(placed.model.topologyIds).toEqual(root.model.topologyIds)
  const vertices = placed.model.vertices.map(v => v.point[2])
  expect(Math.min(...vertices)).toBe(5)
  expect(Math.max(...vertices)).toBe(15)
  const invalid = structuredClone(placed.document)
  if (invalid.kind !== 'bore') throw Error('expected bore')
  invalid.revisions[1]!.boreRadiusMm = 13
  for (const args of [
    { action: 'replay', document: placed.document, current: root.model },
    { action: 'verify', document: invalid },
    { action: 'place', document: invalid, matrix },
    { action: 'revise', document: placed.document, plan: { ...plan, step: { units: 'mm' } } },
    { action: 'place', document: placed.document, matrix: matrix.slice(1) },
    { action: 'checkout', document: placed.document, cursor: 2 },
  ]) {
    expect((await bridge.invokeTool(op, args)).ok).toBe(false)
  }
  const result = await executeCodeModeScript(bridge, {
    timeoutMs: 30000,
    readOnly: true,
    code: `
    const document=${JSON.stringify(placed.document)}
    const a=await tools.brep_feature_history({action:'verify',document})
    const b=await tools.brep_feature_history({action:'redo',document,current:a.model})
    const c=await tools.brep_feature_history({action:'checkout',document:b.document,cursor:0})
    const d=await tools.brep_feature_history({action:'revise',document:c.document,
       plan:{...document.revisions[0],boreRadiusMm:6.5}})
    return {count:a.checkedRevisions,cursor:b.document.cursor,z:c.model.vertices[0].point[2],
      radii:d.document.revisions.map(r=>r.boreRadiusMm),frame:d.document.placement}`,
  })
  expect(result.result).toEqual({
    count: 2,
    cursor: 1,
    z: placed.model.vertices[0]!.point[2],
    radii: [6, 6.5],
    frame: matrix,
  })
}, 180000)

it('binds a closed pair of tensor grids by identity in MCP, Code Mode and OpenCLI', async () => {
  const shape = { kind: 'tube', axis: [0, 0, 1], origin: [0, 0, 0], outerRadius: 3, innerRadius: 1, height: 5 }
  const { model } = await cli<DirectState>('brep_direct_history', { action: 'create', model: shape })
  const faces = [0, 1, 2, 3, 4, 5, 6, 7]
  const edit = { kind: 'merge-grid', faceIds: faces }
  const state = await cli<EditResult>('brep_direct_edit', { model, edit })
  expect(state.model.faces).toHaveLength(4)
  expect(state.edit).toMatchObject({ kind: 'merge-grid', faceIds: model.topologyIds!.faces.slice(0, 8) })
  expect(state.report.mergedFaceIds).toHaveLength(2)
  const merge = { model, faces, mode: 'grid' }
  const result = await cli<{ model: NurbsBrep; removedEdges: string[] }>('brep_merge_faces', merge)
  expect(result.model).toEqual(state.model)
  expect(result.removedEdges).toHaveLength(6)
  const run = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `
      const root=await tools.brep_direct_history({action:'create',model:${JSON.stringify(shape)}})
      const edit=${JSON.stringify(edit)}
      const merged=await tools.brep_merge_faces({model:root.model,mode:'grid',faces:edit.faceIds})
      const next=await tools.brep_direct_history({action:'commit',document:root.document,current:root.model,change:{type:'append',id:'merge',edit}})
      return {proof:merged.proof,ids:next.steps[0].report.mergedFaceIds}
    `,
  })
  expect(run.result).toMatchObject({
    proof: {
      mode: 'grid',
      checkedSeams: 8,
      maxJetGapMm: 0,
      grids: [
        { dimensions: [4, 1], closed: [true, false], faces: faces.slice(0, 4) },
        { dimensions: [4, 1], closed: [true, false], faces: faces.slice(4) },
      ],
    },
    ids: state.report.mergedFaceIds,
  })
  for (const bad of [{ maxWork: 5 }, { faces: [0, 0] }, { faces: [0, 2] }, { mode: 'exact' }, { mode: 'approximate' }])
    expect((await bridge.invokeTool('brep_merge_faces', { ...merge, ...bad })).ok).toBe(false)
}, 120000)

it('runs rotational reduction on a surface, a selected face and a replayable batch', async () => {
  const stock = { kind: 'frustum', origin: [0, 0, 0], axis: [0, 0, 1], bottomRadius: 3, topRadius: 1, height: 5 }
  const source = await cli<EditResult>('brep_direct_edit', {
    model: stock,
    edit: { kind: 'simplify', maxReplacements: 0 },
  })
  const model = structuredClone(source.model)
  const f = model.faces.findIndex(f => f.surface.degreeU === 2 && f.surface.degreeV === 1)
  expect(f).toBeGreaterThanOrEqual(0)
  const s = model.faces[f]!.surface
  s.knotsV = [0, 0, 0.375, 1, 1]
  for (const [i, row] of s.controlPoints.entries()) {
    const [a, b] = [row[0]!, row[1]!]
    row.splice(
      1,
      0,
      a.map((x, j) => 0.625 * x + 0.375 * b[j]! + (i === 1 && j === 0 ? 2e-5 : 0)),
    )
    s.weights[i]!.splice(1, 0, s.weights[i]![0]!)
  }
  const r = await cli<import('../src/kernel/geometry/analyticRecognition').RotationalReduction>(
    'nurbs_reduce_revolved_surface',
    { surface: s, toleranceMm: 1e-4 },
  )
  expect(r).toMatchObject({ carrier: { kind: 'cone' }, axialDirection: 'v', removedPoles: 3 })
  expect(r.deviationUpperMm).toBeLessThan(1e-4)
  expect(r.surface.controlPoints).toEqual(source.model.faces[f]!.surface.controlPoints)
  const target = structuredClone(r.surface)
  target.controlPoints = target.controlPoints[0]!.map((_, i) => target.controlPoints.map(row => row[i]!))
  target.weights = target.weights[0]!.map((_, i) => target.weights.map(row => row[i]!))
  target.degreeU = 1
  target.degreeV = 2
  target.knotsU = [3, 3, 5, 5]
  target.knotsV = [-7, -7, -7, -3, -3, -3]
  const replaced = await cli<EditResult>('brep_direct_edit', {
    model,
    edit: { kind: 'replace', face: f, target: { kind: 'surface', surface: target } },
  })
  expect(replaced.model.edges).toEqual(model.edges)
  expect(replaced.model.faces[f]!.surface).toEqual(target)
  expect(replaced.report).toMatchObject({
    targetKind: 'cone',
    reauthoredEdges: 0,
    recomputedPcurves: 4,
    correspondences: Array.from({ length: 4 }, () => expect.objectContaining({ exact: false })),
  })
  const heal = { kind: 'canonicalize', toleranceMm: 1e-4, areaDeltaCapMm2: 1e-3 }
  const healed = await cli<EditResult>('brep_direct_edit', { model, edit: heal })
  expect(healed.report).toMatchObject({
    converted: 1,
    healing: { conversions: [expect.objectContaining({ to: 'cone' })] },
  })
  const replayed = await cli<EditResult>('brep_direct_edit', { model: healed.model, edit: heal })
  expect(replayed.model).toEqual(healed.model)
  expect(replayed.report).toMatchObject({ converted: 0 })
  expect((await bridge.invokeTool('brep_direct_edit', { model, edit: { ...heal, areaDeltaCapMm2: 0 } })).ok).toBe(false)
  const snap = await cli<EditResult>('brep_direct_edit', {
    model,
    edit: { kind: 'snap', face: f, toleranceMm: 0.0001 },
  })
  expect(snap.report).toMatchObject({ carrier: 'cone', removedPoles: 3 })
  const edit = {
    kind: 'simplify',
    toleranceMm: 1e-4,
    maxRelativeVolumeDelta: 1e-3,
    planes: false,
    cylinders: false,
    cones: true,
    maxReplacements: 1,
  }
  const reduced = await cli<EditResult>('brep_direct_edit', { model, edit })
  expect(reduced.model).toEqual(snap.model)
  expect(healed.model).toEqual(snap.model)
  expect(reduced.report).toMatchObject({
    cones: 1,
    cylinders: 0,
    removedPoles: 3,
    steps: [expect.objectContaining({ face: f, carrier: 'cone' })],
  })
  const code = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const m=${JSON.stringify(model)}
    const s=await tools.nurbs_reduce_revolved_surface({surface:m.faces[${f}].surface})
    const healed=await tools.brep_direct_edit({model:m,edit:${JSON.stringify(heal)}})
    const original=await tools.brep_direct_history({action:'create',model:m})
    const next=await tools.brep_direct_history({action:'commit',document:original.document,current:original.model,change:{type:'append',id:'reduce',edit:${JSON.stringify(edit)}}})
    const prev=await tools.brep_direct_history({action:'undo',document:next.document,current:next.model})
    return [s.carrier.kind,next.steps[0].report.removedPoles,prev.resultHash===original.resultHash,healed.report.converted]`,
  })
  expect(code.result).toEqual(['cone', 3, true, 1])
}, 90000)

it('recharts an annular cap with two directed wires through direct history', async () => {
  const stock = { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], outerRadius: 3, innerRadius: 1.5, height: 5 }
  const source = await cli<EditResult>('brep_direct_edit', {
    model: stock,
    edit: { kind: 'simplify', maxReplacements: 0 },
  })
  const model = source.model
  const face = model.faces.findIndex(f => f.holes.length === 1)
  expect(face).toBeGreaterThanOrEqual(0)
  const edit = { kind: 'rechart', face, uRange: [4, 2], vRange: [-2, 6], transpose: true }
  const result = await cli<EditResult>('brep_direct_edit', { model, edit })
  expect(result.model.edges).toEqual(model.edges)
  expect(result.model.faces[face]!.surface.knotsU).toEqual([2, 2, 4, 4])
  expect(result.model.faces[face]!.surface.knotsV).toEqual([-2, -2, 6, 6])
  expect(result.report).toMatchObject({ targetKind: 'rechart', recomputedPcurves: 8, roundedUvPoles: 0 })
  expect(result.edit).toMatchObject({ face: model.topologyIds!.faces[face], requireExactUv: true })
  const invalid = await bridge.invokeTool('brep_direct_edit', { model, edit: { ...edit, uRange: [2, 2] } })
  expect(invalid.ok).toBe(false)
  const code = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const start=await tools.brep_direct_history({action:'create',model:${JSON.stringify(model)}})
    const next=await tools.brep_direct_history({action:'commit',document:start.document,current:start.model,change:{type:'append',id:'uv',edit:${JSON.stringify(edit)}}})
    const undo=await tools.brep_direct_history({action:'undo',document:next.document,current:next.model})
    const redo=await tools.brep_direct_history({action:'redo',document:undo.document,current:undo.model})
    return [next.steps[0].report.recomputedPcurves,start.resultHash===undo.resultHash,next.resultHash===redo.resultHash]`,
  })
  expect(code.result).toEqual([8, true, true])
}, 90000)
