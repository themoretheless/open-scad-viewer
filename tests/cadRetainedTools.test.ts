import { McpServer } from '@modelcontextprotocol/server'
import { beforeAll, afterAll, describe, expect, it } from 'vitest'
import { registerCadKernelTools } from '../src/mcp/cadKernel/tools'
import { registerCadExportStepTool } from '../src/mcp/cadStepExportTool'
import { CodeModeBackendBridge } from '../src/mcp/codeMode/backendBridge'
import { executeCodeModeScript } from '../src/mcp/codeMode/executeSandbox'
import { parseOsvCliArgs } from '../src/mcp/openCli/cliParser'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { tessellateNurbsBrep, type NurbsBrep } from '../src/kernel/geometry/brep'
import type { ExactFullRoundHistoryState } from '../src/kernel/exactFullRoundHistory'
import type { GraphSnapshot } from '../src/kernel/retainedCad'
import { mainSolidExpectation, mainSolidResult } from '../src/kernel/mainSolidProtocol'
import { stringifyMeshJson } from '../src/exchange/meshJson'
import { ridgeStock, xySurface, quadraticPatch, ap242LodText } from './helpers/cadKernelFixtures'

let bridge: CodeModeBackendBridge
beforeAll(async () => {
  await warmGeometryKernel()
  const server = new McpServer({ name: 'retained-cad', version: '1' })
  registerCadKernelTools(server)
  registerCadExportStepTool(server)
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

const column = (z: number, floorMm: number) => ({
  floorMm,
  roof: { ...xySurface, controlPoints: [0, 1].map(x => [0, 1].map(y => [x, y, z + (x * y) / 4])) },
})

describe('history-backed geometry', () => {
  it('replays both differences for a graph XOR and refuses modified geometry, identities or extra selectors', async () => {
    const request = { action: 'capture', first: column(2, 0), second: column(3, 1), operation: 'xor' } as const
    const { snapshot } = await cli<{ snapshot: GraphSnapshot }>('brep_graph_snapshot', request)
    expect(snapshot.model.bodies).toHaveLength(2)
    expect(snapshot.model.shells.every(s => s.closed)).toBe(true)
    const expected = mainSolidExpectation({ kind: 'graphSnapshot', request })
    expect(mainSolidResult(expected, snapshot)).toBe(true)
    expect(mainSolidResult(expected, { ...snapshot, operation: 'union' })).toBe(false)
    const restored = await cli<{ snapshot: GraphSnapshot }>('brep_graph_snapshot', { action: 'restore', snapshot })
    expect(restored.snapshot).toEqual(snapshot)
    const changed = structuredClone(snapshot)
    changed.model.vertices[0]!.point[0] += 0.01
    expect((await bridge.invokeTool('brep_graph_snapshot', { action: 'restore', snapshot: changed })).ok).toBe(false)
    const ids = structuredClone(snapshot)
    ids.model.topologyIds!.faces.reverse()
    expect((await bridge.invokeTool('brep_graph_snapshot', { action: 'restore', snapshot: ids })).ok).toBe(false)
    expect(
      (await bridge.invokeTool('brep_graph_snapshot', { action: 'restore', snapshot, operation: 'union' })).ok,
    ).toBe(false)
    const empty = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30000,
      code: `const a = ${JSON.stringify(request.first)}
      const { snapshot } = await tools.brep_graph_snapshot({action:'capture', first:a, second:a, operation:'xor'})
      const r = await tools.brep_graph_snapshot({action:'restore',snapshot})
      return r.snapshot.model.faces.length`,
    })
    expect(empty.result).toBe(0)
  }, 180_000)
  it('replays rational Full Round before exchange through the CAD, scripting and STEP interfaces', async () => {
    const { model: source } = await cli<{ model: NurbsBrep }>('brep_make_box', { min: [0, 0, 0], max: [4, 8, 6] })
    const root = await cli<ExactFullRoundHistoryState>('brep_full_round', {
      action: 'create',
      source,
      faces: [5, 4, 3],
    })
    const history = root.document
    const matrix = [
      [0, 1, 0, 10],
      [-1, 0, 0, 3],
      [0, 0, 1, 7],
      [0, 0, 0, 1],
    ]
    const moved = await cli<ExactFullRoundHistoryState>('brep_full_round', { action: 'place', history, matrix })
    expect(moved.selectedSourceFaceIds).toEqual(root.selectedSourceFaceIds)
    const placed = moved.document.revisions[0]!.artifact.source as NurbsBrep
    expect(placed.vertices[0]!.point).toEqual([10, 3, 7])
    expect(
      (
        await bridge.invokeTool('brep_full_round', {
          action: 'place',
          history,
          matrix: [[2, 0, 0, 0], ...matrix.slice(1)],
        })
      ).ok,
    ).toBe(false)
    const expected = mainSolidExpectation({ kind: 'fullRoundExchange', history })
    const exchange = await cli<{ model: NurbsBrep }>('brep_full_round', { action: 'exchange', history })
    expect(mainSolidResult(expected, exchange)).toBe(true)
    expect(mainSolidResult(expected, { ...exchange, cursor: 1 })).toBe(false)
    expect(mainSolidResult(expected, { ...exchange, permitsTopologyChange: true })).toBe(false)
    expect(mainSolidResult(expected, { ...exchange, supportErrorUpperMm: 1 })).toBe(false)
    expect(exchange.model.faces).toHaveLength(7)
    const damaged = structuredClone(exchange)
    damaged.model.loops[0]!.coedges[0]!.edge = 999
    expect(mainSolidResult(expected, damaged)).toBe(false)
    const scripted = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30000,
      code: `const {model}=await tools.brep_make_box({min:[0,0,0],max:[4,8,6]})
        const r=await tools.brep_full_round({action:'create',source:model,faces:[5,4,3]})
        return r.selectedSourceFaceIds`,
    })
    expect(scripted.result).toEqual(root.selectedSourceFaceIds)
    const mesh = tessellateNurbsBrep(source, 4)
    const direct_document = stringifyMeshJson({
      version: 1,
      sketches: [],
      bodies: [
        {
          id: 'b',
          name: 'Full Round',
          mesh: { positions: mesh.positions, indices: mesh.indices },
          exactFullRound: { history, segments: 4 },
        },
      ],
    })
    const r = await cli<{ certificate: { notes: string[] }; step_text: string }>('cad_export_step', {
      direct_document,
      units: 'cm',
    })
    expect(r.certificate.notes).toHaveLength(1)
    expect(r.certificate.notes[0]).toContain('Full Round b')
    expect(r.step_text.match(/=ADVANCED_FACE\(/g)).toHaveLength(7)
    expect(mainSolidResult({ kind: 'stepExport', scope: 'assembly' }, { text: r.step_text })).toBe(true)
    const forged = { ...history, cursor: 5 }
    expect((await bridge.invokeTool('brep_full_round', { action: 'exchange', history: forged })).ok).toBe(false)
    expect((await bridge.invokeTool('brep_full_round', { action: 'restore', history, maxCells: 100 })).ok).toBe(false)
  }, 240_000)
})

describe('solid and surface shells', () => {
  it('keeps source B-rep face numbers and the audit in OpenCLI, MCP and Code Mode', async () => {
    const { model } = await cli<{ model: NurbsBrep }>('brep_make_box', { min: [0, 0, 0], max: [10, 8, 6] })
    const request = { model, openings: [0, 2], direction: 'inward', thicknessMm: 1 }
    const r = await cli<import('../src/kernel/geometry/brep').MiterShellResult>('brep_miter_shell', request)
    expect(r.certificate).toMatchObject({ complete: true, capability: 'miter-shell/1' })
    expect(r.audit).toMatchObject({ ok: true, bodyCount: 1, shellCount: 1 })
    expect(r.changeSet.schema).toBe(1)
    expect(r.model.shells[0]?.closed).toBe(true)
    expect((await bridge.invokeTool('brep_miter_shell', { ...request, openings: [1, 1] })).ok).toBe(false)
    const scripted = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30000,
      code: `const {model}=await tools.brep_make_box({min:[0,0,0],max:[10,8,6]})
      const a=await tools.brep_miter_shell({model,openings:[0,2],direction:'inward',thicknessMm:1})
      const b=await tools.brep_thicken_surface({surface:${JSON.stringify(xySurface)},thicknessMm:0.5})
      return [a.model.faces.length,b.roundingInclusiveThicknessCertified,b.agreementComplete,b.solidGeometryCertified]`,
    })
    expect(scripted.result).toEqual([r.model.faces.length, true, true, false])
  }, 120000)
  it('requires independent signed embedding evidence on all three interfaces', async () => {
    type Proof = import('../src/kernel/geometry/brep').ThickenedSurface
    type Embedding = import('../src/kernel/geometry/brep').RuledVolumeReport
    const request = { surface: xySurface, thicknessMm: -0.5, requireSolid: true }
    const solid = await cli<Proof>('brep_thicken_surface', request)
    expect(solid).toMatchObject({
      stop: 'ConstructedCertifiedSolid',
      solidGeometryCertified: true,
      volumeEmbedding: { orientation: -1, unresolvedCell: null },
    })
    const cap = solid.model?.faces[1]?.surface
    const volume = { surface: xySurface, cap }
    expect(await cli<Embedding>('nurbs_ruled_volume', volume)).toEqual(solid.volumeEmbedding)
    expect(await cli<Embedding>('nurbs_ruled_volume', { ...volume, cap: xySurface })).toMatchObject({
      orientation: null,
    })
    const opposite = await cli<Proof>('brep_thicken_surface', {
      ...request,
      cap,
      thicknessMm: 0.5,
      normalToleranceMm: 2,
    })
    expect(opposite).toMatchObject({ stop: 'VolumeOrientationMismatch', solidGeometryCertified: false, model: null })
    expect((await bridge.invokeTool('brep_thicken_surface', { ...request, normalToleranceMm: null })).ok).toBe(false)
    expect((await bridge.invokeTool('nurbs_ruled_volume', { ...volume, maxCells: 0 })).ok).toBe(false)
    const result = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30000,
      code: `const r = await tools.brep_thicken_surface(${JSON.stringify(request)})
      const v=await tools.nurbs_ruled_volume({surface:r.model.faces[0].surface,cap:r.model.faces[1].surface})
      return [r.solidGeometryCertified,v.orientation,v.cells]`,
    })
    expect(result.result).toEqual([true, -1, solid.volumeEmbedding?.cells])
  }, 120000)
  it('reports a failed cap proof without returning geometry or silently using samples', async () => {
    type Proof = import('../src/kernel/geometry/brep').ThickenedSurface
    const request = { surface: xySurface, thicknessMm: -0.5 }
    const r = await cli<Proof>('brep_thicken_surface', request)
    expect(r.stop).toBe('ConstructedCertifiedNormalDisplacement')
    expect(r.continuousThicknessErrorUpperMm).toBeLessThanOrEqual(1e-6)
    expect(r.model?.faces).toHaveLength(6)
    const refused = await cli<Proof>('brep_thicken_surface', { ...request, cap: xySurface })
    expect(refused).toMatchObject({
      model: null,
      stop: 'NormalOffsetExceedsTolerance',
      agreementComplete: false,
      roundingInclusiveThicknessCertified: false,
    })
    const sampled = await cli<Proof>('brep_thicken_surface', { ...request, normalToleranceMm: null })
    expect(sampled).toMatchObject({
      stop: 'ConstructedSampledThickness',
      roundingInclusiveThicknessCertified: false,
      agreementComplete: true,
      solidGeometryCertified: false,
    })
    expect(
      (await bridge.invokeTool('brep_thicken_surface', { ...request, cap: xySurface, normalToleranceMm: null })).ok,
    ).toBe(false)
  })
})

it('keeps isolated contacts and unresolved results distinct through OpenCLI and Code Mode', async () => {
  type Section = import('../src/kernel/geometry/quadraticContacts').QuadraticSection
  const args = { surface: quadraticPatch, plane: { normal: [0, 0, 1], offset: 0 } }
  const name = 'nurbs_quadratic_contacts'
  const r = await cli<Section>(name, args)
  expect(r).toMatchObject({
    status: 'resolved',
    permitsTopologyChange: false,
    points: [{ first: [1 / 3, 2 / 5], second: null, multiplicity: 2 }],
    branches: [],
  })
  const unsupported = await cli<Section>(name, { ...args, options: { maxBoxes: 1 } })
  expect(unsupported).toEqual({ status: 'unresolved', permitsTopologyChange: false })
  expect((await bridge.invokeTool(name, { ...args, second: quadraticPatch })).ok).toBe(false)
  expect((await bridge.invokeTool(name, { surface: quadraticPatch })).ok).toBe(false)
  const result = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const q=await tools.nurbs_quadratic_contacts(${JSON.stringify(args)})
    return [q.status,q.points[0].multiplicity,q.points[0].first,q.permitsTopologyChange]`,
  })
  expect(result.result).toEqual(['resolved', 2, [1 / 3, 2 / 5], false])
}, 60000)

it('decodes AP242 replicas, exports a selected shell and compares both meshes in Code Mode and OpenCLI', async () => {
  const text = ap242LodText()
  const { lod0Shells } = await cli<import('../src/kernel/cadNurbsStep').DirectStepLod0Import>(
    'brep_nurbs_import_step_lod0',
    { text },
  )
  const shell = lod0Shells[0]!
  expect(lod0Shells.map(s => s.sourceKind)).toEqual(['shell', 'surface-set', 'surface-set', 'solid'])
  expect(shell.mesh.indices).toEqual([0, 1, 2, 2, 1, 3, 4, 6, 5])
  expect(shell.bounds?.max).toEqual([10, 10, 10])
  expect(shell.faces?.[1]).toMatchObject({
    entityId: 3,
    vertexStart: 4,
    triangleStart: 2,
    normals: [
      [0, -1, 0],
      [0, -1, 0],
      [0, -1, 0],
    ],
  })
  const copy = await cli<import('../src/kernel/cadNurbsStep').DirectStepLod0Replica>('brep_nurbs_export_step_lod0', {
    text,
    shellEntityId: 4,
  })
  expect(copy).toMatchObject({ displayOnly: true, units: 'mm', sourceEntityId: 4, triangleCount: 3, vertexCount: 7 })
  const again = await cli<import('../src/kernel/cadNurbsStep').DirectStepLod0Import>('brep_nurbs_import_step_lod0', {
    text: copy.text,
  })
  expect(again.lod0Shells[0]!.mesh).toEqual(shell.mesh)
  const compared = await cli<import('../src/kernel/cadNurbsStep').StepLod0HausdorffEstimate>(
    'brep_nurbs_step_lod0_hausdorff_estimate',
    {
      exactMesh: shell.mesh,
      lod0Mesh: again.lod0Shells[0]!.mesh,
    },
  )
  expect(compared.certified).toBe(false)
  expect(compared.max).toBeLessThan(1e-12)
  expect((await bridge.invokeTool('brep_nurbs_export_step_lod0', { text, shellEntityId: 2 })).ok).toBe(false)
  const scripted = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const text=${JSON.stringify(text)}
    const a=await tools.brep_nurbs_import_step_lod0({text})
    const replica=await tools.brep_nurbs_export_step_lod0({text,shellEntityId:6})
    const b=await tools.brep_nurbs_import_step_lod0({text:replica.text})
    const lod0Mesh=b.lod0Shells[0].mesh
    const report=await tools.brep_nurbs_step_lod0_hausdorff_estimate({exactMesh:a.lod0Shells[2].mesh,lod0Mesh})
    return [replica.displayOnly,b.lod0Shells[0].faces[0].normals[3],report.max<1e-12,report.certified]`,
  })
  expect(scripted.result).toEqual([true, [0, -1, 0], true, false])
}, 60000)

it('evaluates local area bounds and edge correspondence from the same body in all tool interfaces', async () => {
  const { model } = await cli<{ model: NurbsBrep }>('brep_make_box', { min: [0, 0, 0], max: [4, 8, 6] })
  const { surface, outer } = model.faces[0]!
  const result = await cli<import('../src/kernel/geometry/normalMargin').NormalMarginReport>('nurbs_normal_margin', {
    surface,
  })
  expect(result).toMatchObject({
    status: 'regular',
    maxCells: 10000,
    permitsTopologyChange: false,
    collapsed: [false, false, false, false],
  })
  expect(result.lowerBound).toBeGreaterThan(0)
  const args = { model, face: 0, segments: 8 }
  const loop = await cli<import('../src/kernel/geometry/brep').SampledBrepLoop>('brep_sample_loop', args)
  expect(loop).toMatchObject({
    loopId: model.topologyIds!.loops[outer],
    faceId: model.topologyIds!.faces[0],
    sampledOnly: true,
    hole: false,
  })
  expect(loop.maxSampleGapMm).toBeLessThan(1e-10)
  expect(loop.uses.map(e => e.uv.length)).toEqual([9, 9, 9, 9])
  expect((await bridge.invokeTool('brep_sample_loop', { ...args, loopIndex: model.faces[1]!.outer })).ok).toBe(false)
  for (const maxCells of [0, 100001])
    expect((await bridge.invokeTool('nurbs_normal_margin', { surface, maxCells })).ok).toBe(false)
  const answer = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const {model}=await tools.brep_make_box({min:[0,0,0],max:[4,8,6]})
    const s=await tools.nurbs_normal_margin({surface:model.faces[0].surface})
    const l=await tools.brep_sample_loop({model,face:0})
    return [s.status,s.permitsTopologyChange,l.sampledOnly,l.segments,l.uses.length,l.hole]`,
  })
  expect(answer.result).toEqual(['regular', false, true, 8, 4, false])
}, 60000)

it('binds AP242 tolerances and datum frames through OpenCLI and Code Mode', async () => {
  type Output = import('../src/kernel/cadStepPmi').StepPmiResult
  const { readFileSync } = await import('node:fs')
  const text = readFileSync('crates/cad-step/tests/fixtures/curved-bracket-ap242.step', 'utf8')
  const op = 'brep_step_pmi'
  const opened = await cli<Output>(op, { action: 'read', text })
  const ids = opened.report.faceIds
  expect(opened.report.status).toBe('empty')
  const tolerance = {
    kind: 'PARALLELISM_TOLERANCE',
    magnitudeMm: 0.03,
    name: 'Параллельность',
    faceId: ids[7],
    datums: [{ label: 'A', faceId: ids[6] }],
  }
  const command = { action: 'annotate', text, tolerances: [tolerance] }
  const authored = await cli<Output>(op, command)
  expect(authored.report).toMatchObject({ status: 'semantic', units: 'mm', faceIds: ids, permitsTopologyChange: false })
  const pmi = authored.report.pmi!
  expect(pmi.tolerances[0]).toMatchObject({
    name: tolerance.name,
    faceId: ids[7],
    magnitude: 0.03,
    datumReferences: [{ precedence: 'primary', datums: [{ faceId: ids[6], label: 'A' }] }],
  })
  const layouts = [...pmi.tolerances, ...pmi.datumFeatures].map(({ entity }, i) => ({
    entity,
    anchorMm: [15, 7, i === 0 ? 26 : 0],
    frameOriginMm: [33, 8 * i, 26],
  }))
  const placed = await cli<Output>(op, { action: 'presentation', text: authored.text, layouts, heightMm: 1 })
  expect(placed.report.pmi!.presentationPolylines.length).toBeGreaterThan(4)
  expect((await cli<Output>(op, { action: 'read', text: placed.text })).report).toEqual(placed.report)
  expect((await bridge.invokeTool(op, { ...command, tolerances: [{ ...tolerance, datums: [] }] })).ok).toBe(false)
  expect((await bridge.invokeTool(op, { action: 'read', text, layouts })).ok).toBe(false)
  const scripted = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const added=await tools.brep_step_pmi(${JSON.stringify(command)})
    const shown=await tools.brep_step_pmi({action:'presentation',text:added.text,heightMm:1,layouts:${JSON.stringify(layouts)}})
    const opened=await tools.brep_step_pmi({action:'read',text:shown.text})
    const meta=opened.report.pmi
    return [opened.report.status,meta.tolerances[0].magnitude,meta.datumFeatures[0].faceId,meta.presentationPolylines.length]`,
  })
  expect(scripted.result).toEqual(['semantic', 0.03, ids[6], placed.report.pmi!.presentationPolylines.length])
}, 60000)

it('builds the stock in Code Mode and replays independent corner radii in OpenCLI', async () => {
  const name = 'brep_ridge_corner'
  const stock = ridgeStock
  const script = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const s=await tools.brep_ridge_corner({action:'stock',stock:${JSON.stringify(stock)}})
  return [s.action,s.model.faces.length,s.report]`,
  })
  expect(script.result).toEqual(['stock', 9, null])
  const plan = { radiiMm: [7, 1, 8, 0.75], transitionMm: [3, 8], trimToWalls: true }
  const out = await cli<import('../src/kernel/geometry/brep').RidgeResult<'round'>>(name, {
    action: 'round',
    stock,
    plan,
  })
  expect(out.report.clippedEnds).toEqual([0, 2])
  expect(out.report.arms.map(a => a.requestedRadiusMm)).toEqual(plan.radiiMm)
  const request = { action: 'verify', stock, plan, model: out.model }
  const replay = await cli<typeof out>(name, request)
  expect(replay.action).toBe('verify')
  expect(replay.report).toEqual(out.report)
  const invalid = { ...request, plan: { ...plan, trimToWalls: false } }
  expect((await bridge.invokeTool(name, invalid)).ok).toBe(false)
  expect((await bridge.invokeTool(name, { ...request, action: 'round' })).ok).toBe(false)
  expect((await bridge.invokeTool(name, { action: 'round', stock, plan, source: out.model })).ok).toBe(false)
}, 240000)

it('cuts a through hole and finishes both mouths, preserving the cavity across OpenCLI and Code Mode', async () => {
  const model = { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], innerRadius: 5, outerRadius: 12, height: 10 }
  const plan = {
    model,
    boreRadiusMm: 6,
    cutHeightMm: 10,
    ends: [
      { kind: 'round', radiusMm: 0.4 },
      { kind: 'chamfer', widthMm: 0.8, depthMm: 0.5 },
    ],
    channel: { radiiMm: [8, 10], zMm: [1, 9] },
  }
  const result = await cli<import('../src/kernel/geometry/brep').BoreResult & { step: string; model: null }>(
    'brep_finish_bore',
    { ...plan, step: { units: 'in' } },
  )
  expect(result.report).toMatchObject({ sourceFaces: 10, cutFaces: 10, resultFaces: 28, resultShells: 2 })
  expect(result.report.radialClearanceLowerMm).toBeCloseTo(1.2, 10)
  expect(result.report.channelVolumeMm3).toBeCloseTo(Math.PI * 288, 10)
  expect(result.model).toBeNull()
  expect(result.metadataLoss).toEqual([])
  const opened = await cli<{ model: NurbsBrep }>('brep_exchange_import', { format: 'step', text: result.step })
  expect(opened.model.faces).toHaveLength(28)
  expect(opened.model.shells.every(s => s.closed)).toBe(true)
  const scripted = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const out=await tools.brep_finish_bore(${JSON.stringify(plan)})
    const checked=await tools.brep_validate_continuous({model:out.model,massProperties:true,tolerance:0.000001})
    return [out.step, out.model.topologyIds.faces,checked.massProperties.signedVolumeMm3]`,
  })
  expect(scripted.result).toEqual([null, opened.model.topologyIds!.faces, expect.closeTo(2478.9527323841157, 6)])
  for (const changed of [
    { channel: { radiiMm: [6.5, 10], zMm: [1, 9] } },
    { boreRadiusMm: 7, cutHeightMm: 9 },
    { ends: [{ kind: 'round', radiusMm: 0.1, depthMm: 1 }, { kind: 'sharp' }] },
  ]) {
    expect((await bridge.invokeTool('brep_finish_bore', { ...plan, ...changed })).ok).toBe(false)
  }
}, 90000)

it('carries shared units, named groups and individual colours through the STEP assembly tool', async () => {
  const { model } = await cli<{ model: NurbsBrep }>('brep_make_box', { min: [0, 0, 0], max: [2, 3, 4] })
  const occurrences = [0, 25.4].map(x => ({
    definition: 0,
    transform: [
      [1, 0, 0, x],
      [0, 1, 0, 0],
      [0, 0, 1, 0],
      [0, 0, 0, 1],
    ],
  }))
  const args = {
    definitions: [model],
    occurrences,
    units: 'in',
    groups: ['Pair'],
    parents: [0, 0],
    colours: [{ name: 'Ocean', rgb: [0, 0.2, 0.9] }, null],
  }
  const out = await cli<{ text: string }>('brep_export_step_assembly', args)
  expect(out.text).toContain('COLOUR_RGB')
  expect(out.text).toContain('Ocean')
  expect(out.text).toContain('Pair')
  const copy = await cli<{ definitions: NurbsBrep[]; occurrences: typeof occurrences }>('brep_import_step_assembly', {
    text: out.text,
  })
  expect(copy.definitions).toHaveLength(1)
  expect(copy.occurrences[1]!.transform[0]![3]).toBeCloseTo(25.4, 10)
  expect((await bridge.invokeTool('brep_export_step_assembly', { ...args, parents: [0, 1] })).ok).toBe(false)
})

it('delivers the same edge bounds and endpoints in OpenCLI and Code Mode', async () => {
  const model = { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], innerRadius: 5, outerRadius: 12, height: 10 }
  const q = { model, edgeToleranceMm: 0.005, segments: 3, parallelPairs: [[0, 1]] }
  const full = await cli<import('../src/kernel/geometry/brep').EdgeChordReport>('brep_edge_chords', {
    ...q,
    includePoints: true,
  })
  expect(full.maximumErrorMm).toBeLessThanOrEqual(q.edgeToleranceMm)
  expect(full.interiorCertified).toBe(false)
  expect(full.divisions[0]).toBe(full.divisions[1])
  expect(full.polylines!.map(row => row.length - 1)).toEqual(full.divisions)
  expect(full.parameters!.map(row => row.length - 1)).toEqual(full.divisions)
  const out = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const v=await tools.brep_edge_chords(${JSON.stringify(q)})
    return [v.divisions,v.edgeIds,v.maximumErrorMm,v.interiorCertified,!!v.polylines]`,
  })
  expect(out.result).toEqual([full.divisions, full.edgeIds, full.maximumErrorMm, false, false])
  for (const change of [{ edgeToleranceMm: 0 }, { parallelPairs: [[0, 500]] }, { maxCells: 1 }])
    expect((await bridge.invokeTool('brep_edge_chords', { ...q, ...change })).ok).toBe(false)
}, 90000)
