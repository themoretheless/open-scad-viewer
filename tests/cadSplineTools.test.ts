import { McpServer } from '@modelcontextprotocol/server'
import { beforeAll, afterAll, describe, expect, it } from 'vitest'
import { registerCadKernelTools } from '../src/mcp/cadKernel/tools'
import { CodeModeBackendBridge } from '../src/mcp/codeMode/backendBridge'
import { executeCodeModeScript } from '../src/mcp/codeMode/executeSandbox'
import { parseOsvCliArgs } from '../src/mcp/openCli/cliParser'

import type { StepSplineSet, StepSplineReport, StepSplineImport } from '../src/kernel/cadStepSplines'

let bridge: CodeModeBackendBridge
beforeAll(async () => {
  const server = new McpServer({ name: 'free-splines', version: '1' })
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

const quarter = {
  degree: 2,
  knots: [-3, -3, -3, 5, 5, 5],
  weights: [1, Math.SQRT1_2, 1],
  controlPoints: [
    [3, 0, 7],
    [3, 3, 7],
    [0, 3, 7],
  ],
  periodic: false,
}
const sheet = {
  degreeU: 2,
  degreeV: 1,
  knotsU: quarter.knots,
  knotsV: [2, 2, 8, 8],
  controlPoints: quarter.controlPoints.map(p => [p, [p[0]!, p[1]!, 12]]),
  weights: quarter.weights.map(w => [w, w]),
  periodicU: false,
  periodicV: false,
}
const wires: StepSplineSet = { kind: 'curves', curves: [quarter] }
const surfaces: StepSplineSet = { kind: 'surfaces', surfaces: [sheet] }
const write = (geometry: StepSplineSet) =>
  cli<{ text: string; report: StepSplineReport }>('nurbs_export_step_splines', { geometry })
const read = (text: string) => cli<StepSplineImport>('nurbs_import_step_splines', { text })

describe('STEP spline exchange through MCP, OpenCLI and Code Mode', () => {
  it.each([wires, surfaces])('retains the $kind basis and exact rational weights', async geometry => {
    const { text, report } = await write(geometry)
    expect(report).toMatchObject({
      protocol: 'AP242',
      kind: geometry.kind,
      count: 1,
      solid: false,
      mmPerUnit: 1,
      uncertaintyMm: 1e-7,
    })
    expect(text).toContain(geometry.kind === 'curves' ? 'GEOMETRIC_CURVE_SET' : 'RECTANGULAR_TRIMMED_SURFACE')
    expect(text).not.toMatch(/TESSELLATED|MANIFOLD_SOLID_BREP/)
    expect(await read(text)).toEqual({
      geometry,
      report,
      basisWindows: geometry.kind === 'curves' ? [] : [[-3, 5, 2, 8]],
    })
    const code = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30000,
      code: `
      const file=await tools.nurbs_export_step_splines({geometry:${JSON.stringify(geometry)},units:'in',toleranceMm:1e-6})
      const loaded=await tools.nurbs_import_step_splines({text:file.text})
      return {units:loaded.report.mmPerUnit,first:loaded.geometry.${geometry.kind}[0].weights}
      `,
    })
    expect(code.result).toEqual({ units: 25.4, first: geometry.kind === 'curves' ? quarter.weights : sheet.weights })
  })
  it('preserves directed trims, rejects invalid senses and refuses other STEP products', async () => {
    const { text } = await write(surfaces)
    const trim = text.replace(/(RECTANGULAR_TRIMMED_SURFACE\('',#\d+,)[^;]+/, '$1 4.,-2.,3.,5.,.F.,.T.)')
    const reloaded = await read(trim)
    expect(reloaded.basisWindows).toEqual([[4, -2, 3, 5]])
    expect(reloaded.geometry).toMatchObject({ surfaces: [{ knotsU: [-2, -2, -2, 4, 4, 4], knotsV: [3, 3, 5, 5] }] })
    for (const bad of [
      trim.replace('.F.,.T.)', '.T.,.T.)'),
      trim.replace('4.,-2.', '6.,-2.'),
      text.replace('DATA;', "DATA; #12345=ADVANCED_FACE('',(#1),#2,.T.);"),
    ]) {
      expect((await bridge.invokeTool('nurbs_import_step_splines', { text: bad })).ok).toBe(false)
    }
  })
  it('rejects invalid weights, unacknowledged trims and 2D wire inputs', async () => {
    for (const geometry of [
      { kind: 'curves', curves: [{ ...quarter, weights: [1, -0.5, 1] }] },
      {
        kind: 'curves',
        curves: [
          {
            ...quarter,
            controlPoints: [
              [1, 0],
              [1, 1],
              [0, 1],
            ],
          },
        ],
      },
      { kind: 'surfaces', surfaces: [{ ...sheet, trims: [1] }] },
      { kind: 'curves', curves: [] },
    ]) {
      expect((await bridge.invokeTool('nurbs_export_step_splines', { geometry })).ok).toBe(false)
    }
  })
})

it('selects rational derivatives and exact chart limits through MCP, Code Mode and OpenCLI', async () => {
  const curve = {
    degree: 1,
    knots: [-2, -2, 0, 1, 1],
    controlPoints: [
      [0, 0],
      [2, 0],
      [2, 4],
    ],
    weights: [1, 2, 1],
  }
  const query = {
    kind: 'curve',
    curve,
    order: 16,
    samples: [
      { u: 0, side: 'left' },
      { u: 0, side: 'right' },
    ],
  }
  const { result } = await cli<{ result: { kind: string; values: number[][][] } }>('nurbs_derivatives', { query })
  expect(result.kind).toBe('curve')
  expect(result.values.map(row => row[1])).toEqual([
    [0.5, 0],
    [0, 2],
  ])
  expect(result.values[0]![16]).toEqual([(-2 * 20922789888000) / 4 ** 16, 0])
  const bad = [
    { ...query, samples: [{ u: 0, side: 'both' }] },
    { ...query, samples: [{ u: 1, side: 'right' }] },
    { ...query, order: 17 },
  ]
  for (const invalid of bad) expect((await bridge.invokeTool('nurbs_derivatives', { query: invalid })).ok).toBe(false)
  const patch = { ...sheet, controlPoints: sheet.controlPoints.map(([p]) => [p, [0, 0, 0]]) }
  const probe = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `
 const surface=${JSON.stringify(patch)}
 const samples=[{u:1,v:2},{u:1,v:8}]
 const jet=await tools.nurbs_derivatives({query:{kind:'surface',surface,order:3,samples}})
 const n=await tools.nurbs_derivatives({query:{kind:'normals',surface,samples}})
 return {counts:jet.result.values[0].map(row=>row.length),normals:n.result.values}
 `,
  })
  expect(probe.result).toMatchObject({ counts: [4, 3, 2, 1], normals: [expect.any(Array), null] })
})

it('preserves finite plane contacts and both seam lifts in MCP, Code Mode and OpenCLI', async () => {
  const surface = {
    degreeU: 1,
    degreeV: 1,
    knotsU: [0, 0, 1, 1],
    knotsV: [0, 0, 1, 1],
    weights: [
      [1, 1],
      [1, 1],
    ],
    controlPoints: [
      [
        [5, -4, -5],
        [-1, -4, 10],
      ],
      [
        [5, 4, -5],
        [-1, 4, 10],
      ],
    ],
  }
  const sheetArgs = {
    surface,
    reversed: false,
    toleranceMm: 1e-7,
    regions: [
      {
        outer: [
          [0, 0],
          [1, 0],
          [1, 1],
          [0, 1],
        ],
        holes: [],
      },
    ],
  }
  const shape = { kind: 'frustum', origin: [0, 0, 0], axis: [0, 0, 1], height: 5, bottomRadius: 3, topRadius: 1 }
  const { model: first } = await cli<{ model: object }>('brep_make_uv_sheet', sheetArgs)
  const { model: second } = await cli<{ model: object }>('brep_make_primitive', { shape })
  const args = { query: { kind: 'plane_cone', first, second } }
  const response = await cli<{ components: { coneUv: unknown[] }[] }>('nurbs_intersect', args)
  expect(response).toMatchObject({
    components: [{ kind: 'line', start: [3, 0, 0], end: [1, 0, 5], contact: 'tangent', multiplicity: 2 }],
    coverage: 'numerically_resolved',
    permitsTopologyChange: false,
    unresolved: [],
  })
  expect(response.components[0]!.coneUv).toHaveLength(2)
  const code = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const { model: first }=await tools.brep_make_uv_sheet(${JSON.stringify(sheetArgs)})
      const { model: second }=await tools.brep_make_primitive({shape:${JSON.stringify(shape)}})
      return tools.nurbs_intersect({query:{kind:'plane_cone',first,second}})`,
  })
  expect(code.result).toEqual(response)
  const controlPoints = [
    [
      [-5, -6, 1],
      [-5, 6, 4],
    ],
    [
      [5, -6, 1],
      [5, 6, 4],
    ],
  ]
  const sheet = await cli<{ model: object }>('brep_make_uv_sheet', {
    ...sheetArgs,
    surface: { ...surface, controlPoints },
  })
  const query = { kind: 'plane_cone', first: sheet.model, second }
  const ellipse = await cli<{ components: { coneUv: { patch: number; arcs: { degree: number }[] }[] }[] }>(
    'nurbs_intersect',
    { query },
  )
  const lifts = ellipse.components[0]!.coneUv
  expect(new Set(lifts.map(p => p.patch)).size).toBe(4)
  expect(lifts.flatMap(p => p.arcs).every(a => a.degree === 4)).toBe(true)
  expect(await cli('nurbs_intersect', { query, options: { maxBoxes: 1 } })).toMatchObject({
    boxesVisited: 1,
    components: [{ kind: 'ellipse', coneUv: null, full: true }],
  })
})

it('returns both sphere preimages and refuses a pinched Boolean through all tool transports', async () => {
  const a = { kind: 'sphere', radius: 3, center: [0, 0, 0] }
  const b = { ...a, radius: 2, center: [5, 0, 0], poleCharts: true }
  const make = async (shape: object) => (await cli<{ model: object }>('brep_make_primitive', { shape })).model
  const query = { kind: 'sphere_sphere', first: await make(a), second: await make(b) }
  const answer = await cli('nurbs_intersect', { query })
  expect(answer).toMatchObject({
    components: [{ kind: 'point', point: [3, 0, 0], relation: 'external', multiplicity: 2 }],
    unresolved: [],
  })
  const terminal = await cli<{ model: { bodies: unknown[] } }>('brep_solid_boolean', {
    first: a,
    second: b,
    operation: 'intersection',
  })
  expect(terminal.model.bodies).toEqual([])
  await expect(cli('brep_solid_boolean', { first: a, second: b, operation: 'union' })).rejects.toThrow(
    /NONMANIFOLD_CONTACT|non-manifold/,
  )
  const response = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `
    const first = await tools.brep_make_primitive({shape:${JSON.stringify(a)}})
    const second = await tools.brep_make_primitive({shape:${JSON.stringify(b)}})
    return tools.nurbs_intersect({query:{kind:'sphere_sphere',first:first.model,second:second.model}})
  `,
  })
  expect(response.result).toEqual(answer)
})

it('certifies finite caps and tapered seams across tool transports, with no partial answer on exhaustion', async () => {
  const origin = [0, 0, 0],
    axis = [0, 0, 1]
  const examples = [
    {
      kind: 'sphere_cylinder',
      shape: { kind: 'cylinder', origin, axis, radius: 2, heights: [0, 8] },
      ball: { kind: 'sphere', center: [0.5, 0, 1], radius: 1, poleCharts: true },
      site: 'cap',
      point: [0.5, 0, 0],
    },
    {
      kind: 'sphere_cone',
      shape: { kind: 'frustum', origin, axis, bottomRadius: 2, topRadius: 8, height: 8 },
      ball: { kind: 'sphere', center: [4, 0, 4.75], radius: 1.25 },
      site: 'side',
      point: [5, 0, 4],
    },
  ]
  const make = async (shape: object) => (await cli<{ model: object }>('brep_make_primitive', { shape })).model
  for (const { kind, shape, ball, site, point } of examples) {
    const first = await make(ball)
    const second = await make(shape)
    const query = { kind, first, second }
    const report = await cli<{ boxesVisited: number }>('nurbs_intersect', { query })
    expect(report).toMatchObject({
      components: [
        { kind: 'point', contact: 'tangent', multiplicity: 2, relation: 'first_inside_second', site, point },
      ],
      unresolved: [],
    })
    const maxBoxes = report.boxesVisited - 1
    expect(await cli('nurbs_intersect', { query, options: { maxBoxes } })).toMatchObject({
      boxesVisited: maxBoxes,
      components: [],
      unresolved: [{ reason: 'budget_exceeded' }],
    })
    const response = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30000,
      code: `
        const a=await tools.brep_make_primitive({shape:${JSON.stringify(ball)}})
        const b=await tools.brep_make_primitive({shape:${JSON.stringify(shape)}})
        const hit=await tools.nurbs_intersect({query:{kind:'${kind}',first:a.model,second:b.model}})
        const intersection=await tools.brep_solid_boolean({first:b.model,second:a.model,operation:'intersection'})
        return {hit,model:intersection.model}
    `,
    })
    expect(response.result).toEqual({ hit: report, model: first })
    await expect(cli('brep_solid_boolean', { first: shape, second: ball, operation: 'difference' })).rejects.toThrow(
      /NONMANIFOLD_CONTACT|non-manifold/,
    )
  }
})

it('pages through a periodic rational Bézier decomposition with the original knot clocks and assembly windows', async () => {
  const curve = {
    degree: 2,
    periodic: true,
    knots: [-3, -2, -1, 0, 1, 2, 3, 4, 5],
    controlPoints: [
      [0, 0],
      [2, 0],
      [2, 2],
      [0, 2],
      [0, 0],
      [2, 0],
    ],
    weights: [1, 2, 1, 2, 1, 2],
  }
  const query = { kind: 'curve' as const, curve }
  type Page = import('../src/kernel/geometry/nurbsBezier').BezierPage<typeof query>
  const read = (offset: number) => cli<Page>('nurbs_extract_bezier', { query, maxElements: 2, offset })
  const a = await read(0),
    b = await read(2)
  expect(a).toMatchObject({ offset: 0, next: 2, total: 4, shape: [4, 1], v: [] })
  expect(b.next).toBeNull()
  expect([...a.u, ...b.u].map(o => [o.first, o.index, o.span])).toEqual([0, 1, 2, 3].map(i => [i, i, [i - 1, i]]))
  expect(a.u[0]!.matrix).toEqual([
    [0.5, 0.5, 0],
    [0, 1, 0],
    [0, 0.5, 0.5],
  ])
  const first = a.geometry.curves[0]!,
    last = b.geometry.curves[1]!
  expect(first).toMatchObject({ degree: 2, knots: [-1, -1, -1, 0, 0, 0], weights: [1.5, 2, 1.5], periodic: false })
  expect(first.controlPoints[0]).toEqual([4 / 3, 0])
  expect(first.controlPoints[0]).toEqual(last.controlPoints[2])
  for (const bad of [
    { query, offset: 4 },
    { query, maxElements: 0 },
    { query, maxElements: 257 },
    { query, unbounded: true },
    { query: { ...query, curve: { ...curve, period: true } } },
    { query: { ...query, curve: { ...curve, weights: [1, 1, 1, 1, 1, 2] } } },
  ])
    expect((await bridge.invokeTool('nurbs_extract_bezier', bad)).ok).toBe(false)
})

it('chains a Bézier patch page into STEP and a derivative query from Code Mode', async () => {
  const s = {
    ...sheet,
    knotsV: [2, 2, 4, 7, 8, 8],
    controlPoints: quarter.controlPoints.map(([x, y]) => [7, 8, 10, 12].map(z => [x, y, z])),
    weights: quarter.weights.map(w => [w, w, w, w]),
  }
  const saved = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `
 const page=await tools.nurbs_extract_bezier({query:{kind:"surface",surface:${JSON.stringify(s)}},offset:1,maxElements:1})
 const file=await tools.nurbs_export_step_splines({geometry:page.geometry})
 const back=await tools.nurbs_import_step_splines({text:file.text})
 const jet=await tools.nurbs_derivatives({query:{kind:"surface",surface:back.geometry.surfaces[0],samples:[{u:-3,v:4}],order:1}})
 return {shape:page.shape,bounds:back.basisWindows,first:page.v[0].first,next:page.next,point:jet.result.values[0][0][0]}
 `,
  })
  expect(saved.result).toEqual({ shape: [1, 3], bounds: [[-3, 5, 4, 7]], first: 1, next: 2, point: [3, 0, 8] })
})

it('isolates a shared contact once on unequal knot grids and records the minimum order of a whole knot line', async () => {
  const surface = {
    degreeU: 2,
    degreeV: 2,
    knotsU: [0, 0, 0, 1, 1, 1],
    knotsV: [0, 0, 0, 0.5, 0.5, 1, 1, 1],
    controlPoints: [1, -3, 9].map((x, i) => [2, 1, 0, 1, 3].map((y, j) => [i / 2, j / 4, x + y])),
    weights: Array.from({ length: 3 }, () => Array(5).fill(1)),
  }
  const second = {
    degreeU: 1,
    degreeV: 1,
    knotsU: [-2, -2, 6, 6],
    knotsV: [1, 1, 3, 3],
    controlPoints: [1, 0].map(y => [0, 1].map(x => [x, y, 0])),
    weights: [
      [2, 2],
      [2, 2],
    ],
  }
  const r = await cli('nurbs_quadratic_contacts', { surface, second })
  expect(r).toMatchObject({
    status: 'resolved',
    points: [{ first: [0.25, 0.5], second: [2, 1.5], multiplicity: 1 }],
    branches: [],
  })
  const line = {
    ...surface,
    degreeV: 3,
    knotsV: [0, 0, 0, 0, 0.5, 0.5, 0.5, 1, 1, 1, 1],
    controlPoints: [0, 0.5, 1].map(x => [1, 0, 0, 0, 0, 0, 2].map((z, j) => [x, j, z])),
    weights: Array.from({ length: 3 }, () => Array(7).fill(1)),
  }
  const probe = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `
 const hit=await tools.nurbs_quadratic_contacts({surface:${JSON.stringify(line)},plane:{normal:[0,0,1],offset:0}})
 return hit.branches.map(b=>[b.multiplicity,b.first.controlPoints])
 `,
  })
  expect(probe.result).toEqual([
    [
      3,
      [
        [0, 0.5],
        [1, 0.5],
      ],
    ],
  ])
})
