import { McpServer } from '@modelcontextprotocol/server'
import { beforeAll, afterAll, describe, expect, it } from 'vitest'
import { registerCadKernelTools } from '../src/mcp/cadKernel/tools'
import { runCadKernel } from '../src/mcp/cadKernel/runtime'
import { CodeModeBackendBridge } from '../src/mcp/codeMode/backendBridge'
import { executeCodeModeScript } from '../src/mcp/codeMode/executeSandbox'
import { generateOpenCliSpec } from '../src/mcp/openCli/openCliSpec'
import {
  separateBoxSides,
  cadKernelFixtures,
  cuttingSheet,
  ruledModelCache,
  xySurface,
} from './helpers/cadKernelFixtures'
import { saddle, section } from './helpers/ruledFixtures'

let bridge: CodeModeBackendBridge
beforeAll(async () => {
  const server = new McpServer({ name: 'cad-tools-test', version: '1' })
  registerCadKernelTools(server)
  bridge = await CodeModeBackendBridge.connect(server)
  const ruled = async (surface: unknown, cap: unknown) => {
    const response = await bridge.invokeTool('brep_make_ruled_solid', { surface, cap })
    if (!response.ok) throw Error(JSON.stringify(response.value))
    return (response.value as { model: unknown }).model
  }
  ruledModelCache.a = await ruled(section(0), section(1))
  ruledModelCache.b = await ruled(section(2), section(3))
  ruledModelCache.c = await ruled(saddle(0), saddle(3))
  ruledModelCache.d = await ruled(saddle(0), saddle(3, true))
})
afterAll(async () => {
  await bridge?.close()
})

describe('native CAD tools', () => {
  it('registers every CAD operation in MCP, Code Mode and the direct OpenCLI domain', async () => {
    const names = Object.keys(cadKernelFixtures).sort()
    expect((await bridge.listToolsRaw()).map(t => t.name).sort()).toEqual(names)
    const spec = await generateOpenCliSpec(bridge)
    const commands = spec.commands.find(c => c.name === 'call')?.commands?.find(c => c.name === 'direct')?.commands
    expect(commands?.map(c => c.name).sort()).toEqual(names)
  })
  it('returns exact contact multiplicities and sampled Villarceau circles for both operand orders', async () => {
    const args = cadKernelFixtures.nurbs_analytic_section.validArgs
    const response = await bridge.invokeTool('nurbs_analytic_section', args)
    expect(response.ok, JSON.stringify(response.value)).toBe(true)
    const result = response.value as { points: number[][][] }
    expect(result).toMatchObject({
      report: {
        coverage: 'complete',
        permitsTopologyChange: false,
        components: [
          { kind: 'circle', radius: 5 },
          { kind: 'circle', radius: 5 },
          { kind: 'point', multiplicity: 2 },
          { kind: 'point', multiplicity: 2 },
        ],
      },
    })
    expect(result.points).toHaveLength(4)
    for (const row of result.points) {
      expect(row).toHaveLength(4)
      for (const [x, y, z] of row) {
        expect(3 * x! + 4 * z!).toBeCloseTo(0, 11)
        expect(Math.hypot(Math.hypot(x!, y!) - 5, z!)).toBeCloseTo(3, 11)
      }
    }
    const other = await bridge.invokeTool('nurbs_analytic_section', { ...args, first: args.second, second: args.first })
    expect(other.value).toEqual(result)
    const invalid = await bridge.invokeTool('nurbs_analytic_section', { ...args, samples: [[1.01, 0]] })
    expect(invalid.ok).toBe(false)
  })
  it('evaluates unbounded plane intersections and common surfaces through the analytic schema', async () => {
    const plane = { kind: 'plane', normal: [1, 0, 0], offset: 3 }
    const second = { kind: 'plane', normal: [0, 1, 0], offset: 2 }
    const line = await bridge.invokeTool('nurbs_analytic_section', {
      first: plane,
      second,
      samples: [
        [-7, 0],
        [15, 1],
      ],
    })
    expect(line.value).toMatchObject({
      report: { coverage: 'complete', components: [{ kind: 'infiniteLine' }] },
      points: [
        [
          [3, 2, -7],
          [3, 2, 15],
        ],
      ],
    })
    const sphere = { kind: 'sphere', center: [3, 0, 0], radius: 1 }
    const torus = { kind: 'torus', center: [0, 0, 0], axis: [0, 0, 3], major: 3, minor: 1 }
    const same = await bridge.invokeTool('nurbs_analytic_section', { first: sphere, second: sphere, samples: [[0, 1]] })
    expect(same.value).toMatchObject({ report: { components: [{ kind: 'coincidentSphere' }] }, points: [[[3, 0, 1]]] })
    const meridian = await bridge.invokeTool('nurbs_analytic_section', {
      first: sphere,
      second: torus,
      samples: [[0, 0]],
    })
    expect(meridian.value).toMatchObject({
      report: { coverage: 'complete', components: [{ kind: 'circle', multiplicity: 2, center: [3, 0, 0], radius: 1 }] },
    })
    const other = await bridge.invokeTool('nurbs_analytic_section', {
      first: torus,
      second: { ...torus, center: [7, 0, 0] },
      samples: [[0.25, 0]],
    })
    expect(other.ok, JSON.stringify(other.value)).toBe(true)
    const report = other.value as { report: { components: { kind: string }[] }; points: number[][][] }
    expect(report.report.components.some(c => c.kind === 'revolutionArc')).toBe(true)
    for (const [[x, y, z]] of report.points) {
      expect(Math.hypot(Math.hypot(x, y) - 3, z)).toBeCloseTo(1, 9)
      expect(Math.hypot(Math.hypot(x - 7, y) - 3, z)).toBeCloseTo(1, 9)
    }
  })
  it('clips a cone against a crossed cylinder through the public analytic chart', async () => {
    const result = await bridge.invokeTool('nurbs_analytic_section', {
      first: { kind: 'cone', apex: [0, 0, 0], axis: [0, 0, 1], height: 5, radius: 5 },
      second: { kind: 'cylinder', origin: [0, 0, 2], axis: [1, 0, 0], radius: 1, heights: [-0.5, 1.5] },
      samples: [
        [0, 0],
        [0.25, 0],
        [0.75, 1],
        [1, 1],
      ],
    })
    expect(result.ok, JSON.stringify(result.value)).toBe(true)
    const data = result.value as { report: { components: { kind: string }[] }; points: number[][][] }
    expect(data.report.components.some(c => c.kind === 'generatorArc')).toBe(true)
    for (const row of data.points)
      for (const [x, y, z] of row) {
        expect(Math.hypot(x, y)).toBeCloseTo(z, 9)
        expect(Math.hypot(y, z - 2)).toBeCloseTo(1, 9)
        expect(x).toBeGreaterThanOrEqual(-0.5000000001)
        expect(x).toBeLessThanOrEqual(1.5000000001)
      }
  })
  it('keeps a finite rotated cylinder and returns both disjoint spheres without relaxing tolerance', async () => {
    const shape = { kind: 'cylinder', origin: [3, 0, 0], axis: [2, 0, 0], radius: 0.5, heights: [-2, 1] }
    const r = await bridge.invokeTool('brep_make_primitive', { shape })
    expect(r.ok, JSON.stringify(r.value)).toBe(true)
    const cylinder = (r.value as { model: { vertices: { point: number[] }[] } }).model
    expect([...new Set(cylinder.vertices.map(v => v.point[0]))].sort()).toEqual([1, 4])
    const input = cadKernelFixtures.brep_solid_boolean.validArgs
    const both = await bridge.invokeTool('brep_solid_boolean', input)
    expect(both.ok, JSON.stringify(both.value)).toBe(true)
    expect((both.value as { model: { bodies: unknown[] } }).model.bodies).toHaveLength(2)
    const strict = await bridge.invokeTool('brep_solid_boolean', { ...input, maxToleranceMm: 1e-12 })
    expect(strict.ok).toBe(false)
    expect((await bridge.invokeTool('brep_make_primitive', { shape: { ...shape, axis: [0, 0, 0] } })).ok).toBe(false)
  })
  it.each(Object.entries(cadKernelFixtures))(
    'runs %s without writing an editor document',
    async (name, fixture) => {
      const response = await bridge.invokeTool(name, fixture.validArgs, { readOnly: true })
      expect(response.ok, JSON.stringify(response.value)).toBe(true)
    },
    30000,
  )
  it('uses kernel units for bounds and display units for the result of a formula', async () => {
    const input = cadKernelFixtures.cad_parse_quantity.validArgs
    const result = await bridge.invokeTool('cad_parse_quantity', input)
    expect(result.value).toMatchObject({ kind: 'length', unit: 'mm', displayUnit: 'cm', displayValue: '5.08' })
    expect((result.value as { value: number }).value).toBeCloseTo(50.8)
    expect((await bridge.invokeTool('cad_parse_quantity', { ...input, max: 50 })).ok).toBe(false)
    expect((await bridge.invokeTool('cad_parse_quantity', { text: '1mm', kind: 'angle' })).ok).toBe(false)
  })
  it('sews two independent sheets through Code Mode and replays the original pair', async () => {
    const input = cadKernelFixtures.brep_sheet_compound.validArgs
    const result = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30000,
      code: `
        const source=await tools.brep_sheet_compound(${JSON.stringify(input)})
        const free=await tools.brep_free_edges({model:source.model})
        const stitched=await tools.brep_sew_free_edges({model:source.model,userCapMm:1e-7,cumulativeCapMm:0})
        const proof=await tools.brep_verify_sewn_chain({first:source.model,second:stitched.model,dropped:7,links:[1],cuts:stitched.records[0].cuts})
        const split=await tools.brep_split_edge({model:stitched.model,edge:1,parameter:0.5})
        return {before:free.edges.length,after:stitched.freeEdges.length,closed:stitched.closed,
          upper:stitched.cumulativeUpperMm,verified:proof.verified,children:split.children,
          validated:split.validation.geometryAgreement,remaps:source.remaps.map(m=>m.length)}
      `,
    })
    expect(result.result).toEqual({
      before: 8,
      after: 6,
      closed: false,
      upper: 0,
      verified: true,
      children: [1, 7],
      validated: 'continuous_with_tolerance',
      remaps: [0, 3],
    })
  }, 45000)
  it('closes the gaps between six separate sides of a box and qualifies the solid', async () => {
    const definitions = separateBoxSides([10, 8, 6], 0.05)
    const source = await bridge.invokeTool('brep_sheet_compound', { definitions })
    const { model } = source.value as { model: unknown }
    const narrow = await bridge.invokeTool('brep_close_gaps', { model, maxGapMm: 0.01, maxMoveMm: 0.1 })
    expect(narrow.value).toMatchObject({ closed: false, met: [], movedMm: 0 })
    const closed = await bridge.invokeTool('brep_close_gaps', { model, maxGapMm: 0.1, maxMoveMm: 0.4 })
    expect(closed.value).toMatchObject({ closed: true, freeEdges: [], skipped: [], sewnEdges: 12, solid: true })
  }, 45000)
  it('rejects forged sewing evidence, closure requests for an open patch and invalid edge clocks', async () => {
    const replay = cadKernelFixtures.brep_verify_sewn_chain.validArgs
    expect((await bridge.invokeTool('brep_verify_sewn_chain', { ...replay, links: [0] })).ok).toBe(false)
    expect(
      (
        await bridge.invokeTool('brep_sew_free_edges', {
          ...cadKernelFixtures.brep_sew_free_edges.validArgs,
          requireClosed: true,
        })
      ).ok,
    ).toBe(false)
    expect(
      (await bridge.invokeTool('brep_split_edge', { ...cadKernelFixtures.brep_split_edge.validArgs, parameter: 0 })).ok,
    ).toBe(false)
  })
  it('qualifies material, distinguishes empty space and clips a non-unit ray', async () => {
    const { model } = cadKernelFixtures.brep_qualify_closed.validArgs
    const audited = await bridge.invokeTool('brep_qualify_closed', { model })
    expect(audited.value).toMatchObject({
      report: { proven: true, boundaryProven: true, rolesConsistent: true, parents: [null] },
    })
    const inside = await bridge.invokeTool('brep_classify_point', { model, point: [1, 1, 1] })
    const outside = await bridge.invokeTool('brep_classify_point', { model, point: [-1, 1, 1] })
    expect(inside.value).toMatchObject({ location: 'inside' })
    expect(outside.value).toMatchObject({ location: 'outside' })
    const ray = await bridge.invokeTool('brep_ray_material', cadKernelFixtures.brep_ray_material.validArgs)
    const { segmentLengthMm, intervals } = ray.value as { segmentLengthMm: number[]; intervals: number[][][] }
    expect(segmentLengthMm[0]).toBeLessThanOrEqual(4)
    expect(segmentLengthMm[1]).toBeGreaterThanOrEqual(4)
    expect(segmentLengthMm[1] - segmentLengthMm[0]).toBeLessThan(1e-6)
    expect(intervals).toHaveLength(1)
    expect((await bridge.invokeTool('brep_rebuild_material', { model: cuttingSheet })).ok).toBe(false)
  }, 60000)
  it('diagnoses an endpoint gap and only publishes the bounded, verified snap', async () => {
    const fresh = await bridge.invokeTool('brep_make_box', { min: [0, 0, 0], max: [2, 2, 2] })
    const { model } = fresh.value as { model: typeof cuttingSheet }
    const original = structuredClone(model)
    const vertex = model.edges[0].vertices[0]
    const tol = model.toleranceMm
    model.vertices[vertex].point[0] += 2 * tol
    const damaged = structuredClone(model)
    const found = await bridge.invokeTool('brep_inspect_defects', { model })
    expect(found.value).toMatchObject({
      report: {
        complete: true,
        unchecked: ['selfIntersection', 'overlapFaces'],
        defects: expect.arrayContaining([expect.objectContaining({ kind: 'gapEdges', severity: 'error' })]),
      },
    })
    const args = { model, userCapMm: 3 * tol, cumulativeCapMm: 100 * tol }
    const limited = await bridge.invokeTool('brep_sew', { ...args, userCapMm: tol })
    expect(limited.ok).toBe(false)
    const repaired = await bridge.invokeTool('brep_sew', args)
    expect(repaired.value).toMatchObject({
      complete: true,
      changed: true,
      model: { vertices: original.vertices },
      report: { status: 'complete', unresolvedDefects: [], refusalReasons: [] },
    })
    const out = repaired.value as {
      model: typeof cuttingSheet
      report: { inputHash: string; outputHash: string; sewnEdges: string[] }
      outputToleranceMm: number
    }
    expect(out.report.inputHash).not.toBe(out.report.outputHash)
    expect(out.report.sewnEdges.length).toBeGreaterThan(0)
    expect(out.outputToleranceMm).toBeGreaterThanOrEqual(tol)
    expect(out.outputToleranceMm).toBeLessThanOrEqual(3 * tol)
    expect(model).toEqual(damaged)
    const again = await bridge.invokeTool('brep_sew', { ...args, model: out.model })
    expect(again.value).toMatchObject({ complete: true, changed: false })
    expect((await bridge.invokeTool('brep_sew', { ...args, model: cuttingSheet })).ok).toBe(false)
    model.edges[0].vertices[0] = 9999
    expect((await bridge.invokeTool('brep_inspect_defects', { model })).ok).toBe(false)
  }, 30000)
  it('exposes a tangent point with the two local features and no topology authority', async () => {
    const args = cadKernelFixtures.brep_support_contact.validArgs
    const response = await bridge.invokeTool('brep_support_contact', args)
    expect(response.value).toMatchObject({
      classification: 'pointContact',
      permitsTopologyChange: false,
      gapLowerMm: 0,
      components: [
        {
          point: [0, 0, 0.25],
          multiplicity: 2,
          orders: [null, 2],
          kind: 'point',
          curve: null,
          source: [{ kind: 'face' }, { kind: 'vertex' }],
        },
      ],
    })
    const refused = await bridge.invokeTool('brep_support_contact', { ...args, maxWork: 1 })
    expect(refused.ok).toBe(false)
  }, 30000)
  it('keeps source multiplicity and its enclosing interval through MCP', async () => {
    const response = await bridge.invokeTool('nurbs_intersect', cadKernelFixtures.nurbs_intersect.validArgs)
    expect(response.value).toMatchObject({
      coverage: 'numerically_resolved',
      permitsTopologyChange: false,
      components: [{ kind: 'point', curve: { multiplicity: 2, contact: 'tangent' } }],
    })
    const { components } = response.value as { components: { curve: { parameterInterval: [number, number] } }[] }
    const [a, b] = components[0].curve.parameterInterval
    expect(a).toBeLessThanOrEqual(1 / 3)
    expect(b).toBeGreaterThanOrEqual(1 / 3)
  })
  it('transfers reversed UV coordinates only when the original maps agree', async () => {
    const args = cadKernelFixtures.nurbs_compare_surfaces.validArgs
    const result = await bridge.invokeTool('nurbs_compare_surfaces', args)
    expect(result.value).toMatchObject({
      status: 'certified',
      mapping: { reverseU: true, oppositeNormals: true },
      firstToSecond: [[3, 0.5]],
      secondToFirst: [[0.75, 0.5]],
    })
    const tiny = await bridge.invokeTool('nurbs_compare_surfaces', { ...args, maxCells: 1 })
    expect(tiny.value).toMatchObject({ status: 'unproven', mapping: null, firstToSecond: [], secondToFirst: [] })
  })
  it('distinguishes a verified edge, opposite traversal and a bounded refusal', async () => {
    const input = cadKernelFixtures.nurbs_verify_edge.validArgs
    const ok = await bridge.invokeTool('nurbs_verify_edge', input)
    expect(ok.value).toMatchObject({ status: 'withinTolerance' })
    const bad = await bridge.invokeTool('nurbs_verify_edge', { ...input, reversed: false })
    expect(bad.value).toMatchObject({ status: 'mismatch' })
    const lift = cadKernelFixtures.nurbs_lift_pcurve.validArgs
    const exact = await bridge.invokeTool('nurbs_lift_pcurve', lift)
    expect(exact.value).toMatchObject({ status: 'exact', sourceDomain: [0, 1] })
    const limited = await bridge.invokeTool('nurbs_lift_pcurve', { ...lift, maxExactWork: 1 })
    expect(limited.value).toMatchObject({ status: 'unproven', pieces: [] })
  })
  it('retains all graph quarter edges and both lifts on a closed branch', async () => {
    const result = await bridge.invokeTool('nurbs_graph_section', cadKernelFixtures.nurbs_graph_section.validArgs)
    expect(result.value).toMatchObject({
      kind: 'closedEllipse',
      branches: [{ edges: [0, 1, 2, 3], closed: true }],
      coversBothDomains: true,
      permitsTopologyChange: false,
    })
    const { edges } = result.value as { edges: { pcurves: object[]; liftErrorMm: number[] }[] }
    expect(edges).toHaveLength(4)
    for (const e of edges) {
      expect(e.pcurves).toHaveLength(2)
      expect(Math.max(...e.liftErrorMm)).toBeLessThanOrEqual(1e-9)
    }
  })
  it('reports a positive outward bound when a rational crop cannot be stored exactly', async () => {
    const surface = {
      ...xySurface,
      weights: [
        [1, 1],
        [2, 2],
      ],
    }
    const args = { surface, domain: [0.5, 1, 0, 1] }
    const result = await bridge.invokeTool('nurbs_restrict_surface', args)
    expect(result.value).toMatchObject({ exact: false, domain: args.domain })
    expect((result.value as { deviationUpperMm: number }).deviationUpperMm).toBeGreaterThan(0)
    expect((await bridge.invokeTool('nurbs_restrict_surface', { ...args, toleranceMm: 0 })).ok).toBe(false)
  })
  it('includes a partition, its parent links and exact merge in Code Mode', async () => {
    const execution = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30000,
      code: `
        const args=${JSON.stringify(cadKernelFixtures.brep_partition_face.validArgs)}
        const split=await tools.brep_partition_face(args)
        const pairs=await tools.brep_route_face_pairs({first:args.model,second:split.model})
        const result=await tools.brep_merge_faces({model:split.model,faces:[1,0]})
        return {common:pairs.coincident.length,links:split.children.slice().sort(),
          parents:result.merges[0].parents.slice().sort(),removed:result.removedEdges.length,
          n:result.model.faces.length,mode:result.proof.mode,edges:result.model.edges.length}
      `,
    })
    expect(execution.result).toMatchObject({ common: 2, removed: 1, n: 1, mode: 'exact', edges: 6 })
    const history = execution.result as { links: string[]; parents: string[] }
    expect(history.links).toHaveLength(2)
    expect(history.parents).toEqual(history.links)
  }, 45000)
  it('rejects uncovered regions, repeated indices and invalid atlas budgets', async () => {
    const split = cadKernelFixtures.brep_partition_face.validArgs
    const half = (split.regions as unknown[])[0]
    expect((await bridge.invokeTool('brep_partition_face', { ...split, regions: [half, half] })).ok).toBe(false)
    const input = cadKernelFixtures.brep_merge_faces.validArgs
    expect((await bridge.invokeTool('brep_merge_faces', { ...input, faces: [1, 1] })).ok).toBe(false)
    expect((await bridge.invokeTool('brep_merge_faces', { ...input, mode: 'bounded', depth: 4 })).ok).toBe(false)
  })
  it('passes retained models between Code Mode calls and measures the oriented cut', async () => {
    const execution = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30000,
      code: `
      const box=await tools.brep_make_box({min:[0,0,0],max:[1,1,1]})
      const sheet=await tools.brep_make_uv_sheet(${JSON.stringify(cadKernelFixtures.brep_make_uv_sheet.validArgs)})
      const result=await tools.brep_sheet_boolean({operation:'trimSolidBySheet',first:box.model,second:sheet.model})
      const check=await tools.brep_validate_continuous({model:result.model,massProperties:true})
      return check.massProperties.signedVolumeMm3
    `,
    })
    expect(execution.result).toBeCloseTo(0.25, 10)
    expect(execution.tool_calls.length).toBe(4)
  }, 45000)
  it.each(['step', 'iges'])(
    'exchanges a %s solid in inches through Code Mode',
    async format => {
      const execution = await executeCodeModeScript(bridge, {
        readOnly: true,
        timeoutMs: 30000,
        code: `
        const {model}=await tools.brep_make_box({min:[0,0,0],max:[25.4,2,3]})
        const {text}=await tools.brep_exchange_export({format:'${format}',model,units:'in'})
        const back=await tools.brep_exchange_import({format:'${format}',text})
        const measured=await tools.brep_validate_continuous({model:back.model,massProperties:true})
        return {preserved:back.report.identity.preserved,volume:measured.massProperties.signedVolumeMm3}
      `,
      })
      expect(execution.result).toMatchObject({ preserved: true, volume: expect.closeTo(152.4, 10) })
    },
    45000,
  )
  it('preserves reused definitions and unit-scaled translations on STEP exchange', async () => {
    const sent = await bridge.invokeTool(
      'brep_export_step_assembly',
      cadKernelFixtures.brep_export_step_assembly.validArgs,
    )
    expect(sent.ok, JSON.stringify(sent.value)).toBe(true)
    const received = await bridge.invokeTool('brep_import_step_assembly', {
      text: (sent.value as { text: string }).text,
    })
    expect(received.value).toMatchObject({
      definitions: [{ bodies: [expect.any(Object)] }],
      occurrences: [
        { definition: 0 },
        {
          definition: 0,
          transform: [[1, 0, 0, expect.closeTo(76.2, 10)], expect.any(Array), expect.any(Array), expect.any(Array)],
        },
      ],
    })
  })
  it('rejects non-STEP lengths, IGES point coalescing and ambiguous part references', async () => {
    const box = cadKernelFixtures.brep_exchange_export.validArgs
    for (const args of [
      { ...box, format: 'step', units: 'ft' },
      { ...box, sharePoints: true },
    ]) {
      expect((await bridge.invokeTool('brep_exchange_export', args)).ok).toBe(false)
    }
    const instance = cadKernelFixtures.brep_export_step_assembly.validArgs
    expect(
      (
        await bridge.invokeTool('brep_export_step_assembly', {
          ...instance,
          occurrences: [{ ...(instance.occurrences as object[])[0], definition: 1 }],
        })
      ).ok,
    ).toBe(false)
  })
  it('rejects a cap with no area and contradictory extension units', async () => {
    const options = { first: cuttingSheet, second: cuttingSheet, operation: 'trimSolidBySheet' }
    const bad = await bridge.invokeTool('brep_sheet_boolean', options)
    expect(bad.ok).toBe(false)
    expect(JSON.stringify(bad.value)).toContain('BREP_SHEET_BOOLEAN_OPERAND_MISMATCH')
    const ambiguous = await bridge.invokeTool('nurbs_extend_surface', {
      surface: xySurface,
      axis: 'u',
      end: 'stop',
      targetParameter: 2,
      lengthMm: 3,
    })
    expect(ambiguous.ok).toBe(false)
  })
  it('cuts two quadratic roofs, isolates a component and bounds its moments through Code Mode', async () => {
    const execution = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30000,
      code: `
        const knots = [0,0,0,1,1,1]
        const axis = [0,1,2]
        const roof = a => ({
          degreeU:2,degreeV:2,knotsU:knots,knotsV:knots,
          weights:axis.map(()=>[1,1,1]),
          controlPoints:axis.map(i=>axis.map(j=>[i/2,j/2,2+i*j/16+a*((i+j)/2-1)])),
        })
        const cut=await tools.brep_graph_boolean({
          first:{roof:roof(1),floorMm:0},second:{roof:roof(0),floorMm:0},operation:'difference'
        })
        const {model}=await tools.brep_extract_body({model:cut.model,bodyIndex:0})
        const b=await tools.brep_mass_bounds({model})
        return {ok:b.withinTolerance&&b.audit.ok,volume:b.signedVolumeMm3,x:b.centroid[0]}
      `,
    })
    const r = execution.result as {
      ok: boolean
      volume: { lower: number; upper: number }
      x: { lower: number; upper: number }
    }
    expect(r.ok).toBe(true)
    expect(r.volume.lower).toBeLessThanOrEqual(1 / 6)
    expect(r.volume.upper).toBeGreaterThanOrEqual(1 / 6)
    expect(r.x.lower).toBeLessThanOrEqual(0.75)
    expect(r.x.upper).toBeGreaterThanOrEqual(0.75)
  }, 45000)
  it('honors cancellation before spawning and prevents operation substitution', async () => {
    const controller = new AbortController()
    controller.abort()
    await expect(runCadKernel('nurbs_intersect', {}, controller.signal)).rejects.toMatchObject({ code: 'cancelled' })
    await expect(
      runCadKernel('not_an_operation', { op: 'brep_make_box', min: [0, 0, 0], max: [1, 1, 1] }),
    ).rejects.toThrow('Unknown native CAD operation')
  })
})
