import { McpServer } from '@modelcontextprotocol/server'
import { beforeAll, afterAll, expect, it } from 'vitest'
import { registerCadKernelTools } from '../src/mcp/cadKernel/tools'
import { CodeModeBackendBridge } from '../src/mcp/codeMode/backendBridge'
import { executeCodeModeScript } from '../src/mcp/codeMode/executeSandbox'
import { parseOsvCliArgs } from '../src/mcp/openCli/cliParser'

let bridge: CodeModeBackendBridge
beforeAll(async () => {
  const server = new McpServer({ name: 'ruled-volumes', version: '1' })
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
import { section, saddle, circularTool } from './helpers/ruledFixtures'
import type {
  RuledSolid,
  RuledStack,
  RuledSlice,
  RuledPartition,
  PartitionedRuledBody,
} from '../src/kernel/geometry/brep'

it('exposes ordered surface sections and repeatable CSG through MCP, OpenCLI and Code Mode', async () => {
  const surfaces = [4, 0, 3, 1].map(section)
  const stack = await cli<RuledStack>('nurbs_ruled_stack', { surfaces })
  expect(stack).toMatchObject({ levels: [[1], [3], [2], [0]], orientation: 1 })
  const models = await Promise.all(
    [0, 2].map(i => cli<RuledSolid>('brep_make_ruled_solid', { surface: surfaces[i], cap: surfaces[i + 1] })),
  )
  const operands = models.map(r => r.model)
  const result = await cli<RuledSolid>('brep_ruled_boolean', { operands, operation: 'difference' })
  expect(result.stack).toEqual(stack)
  expect(result.intervals).toEqual([
    [0, 1],
    [2, 3],
  ])
  expect(result.model.faces).toHaveLength(12)
  expect(result.model.bodies).toHaveLength(2)
  const code = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const surfaces=${JSON.stringify(surfaces)}
    const p=await tools.nurbs_ruled_stack({surfaces})
    const a=await tools.brep_make_ruled_solid({surface:surfaces[0],cap:surfaces[1]})
    const b=await tools.brep_make_ruled_solid({surface:surfaces[2],cap:surfaces[3]})
    const c=await tools.brep_ruled_boolean({operands:[a.model,b.model],operation:'difference'})
    const d=await tools.brep_ruled_boolean({operands:[c.model,b.model],operation:'union'})
    return [p.levels,c.intervals,d.intervals,d.model.faces.length]`,
  })
  expect(code.result).toEqual([stack.levels, result.intervals, [[0, 3]], 6])
  const wrong = structuredClone(operands)
  const point = wrong[0]!.faces[2]!.surface.controlPoints[1]![1]!
  point[0] = point[0]! + 1e-9
  expect((await bridge.invokeTool('brep_ruled_boolean', { operation: 'union', operands: wrong })).ok).toBe(false)
}, 120000)
it('refuses unresolved and out-of-contract inputs on the tool boundary', async () => {
  const surfaces = [section(0), section(1)]
  for (const args of [
    { surfaces, maxCells: 0 },
    { surfaces, maxCells: 1 },
    { surfaces, clearanceMm: 2 },
    { surfaces, mesh: true },
    { surfaces: surfaces.slice(0, 1) },
  ])
    expect((await bridge.invokeTool('nurbs_ruled_stack', args)).ok).toBe(false)
  expect((await bridge.invokeTool('brep_make_ruled_solid', { surface: section(3), cap: section(3) })).ok).toBe(false)
  expect((await bridge.invokeTool('brep_ruled_boolean', { operands: [], operation: 'union' })).ok).toBe(false)
}, 60000)

it('exposes crossing profiles and all four cutter outputs on the three tool paths', async () => {
  const base = saddle(0),
    roof = saddle(3),
    surface = saddle(3, true)
  const a = await cli<RuledSolid>('brep_make_ruled_solid', { surface: base, cap: roof })
  const b = await cli<RuledSolid>('brep_make_ruled_solid', { surface: base, cap: surface })
  const operands = [a.model, b.model]
  const graph = await cli<RuledPartition>('nurbs_ruled_partition', { surfaces: [base, roof, base, surface] })
  expect(graph).toMatchObject({
    seamCount: 1,
    axis: 'v',
    orientation: 1,
    levels: [
      [[0, 2], [3], [1]],
      [[0, 2], [1], [3]],
    ],
  })
  const arcs = graph.panels.flat().filter(e => e.seam)
  expect(arcs).toHaveLength(2)
  for (const e of arcs) {
    expect(e.adjacentPanel).not.toBeNull()
    expect(e.curves[1]).toEqual(e.curves[3])
    expect(e.ranks).toEqual([0, 1, 0, 1])
  }
  const op = await cli<PartitionedRuledBody>('brep_ruled_partition_boolean', { operands, operation: 'union' })
  expect(op.partition).toEqual(graph)
  expect(op.model.bodies).toHaveLength(1)
  const cut = await cli<RuledSlice>('brep_ruled_slice', { model: a.model, surface })
  expect(cut.regions).toEqual(['interior', 'exterior'])
  expect(cut.curves).toHaveLength(1)
  for (const half of [cut.above, cut.below]) expect(half.bodies).toHaveLength(1)
  for (const patch of [cut.inside, cut.outside]) expect(patch.shells[0]?.closed).toBe(false)
  const code = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const [a,b,c]=${JSON.stringify([base, roof, surface])}
  const p=await tools.nurbs_ruled_partition({surfaces:[a,b,c]})
  const f=await tools.brep_make_ruled_solid({surface:a,cap:b})
  const g=await tools.brep_make_ruled_solid({surface:a,cap:c})
  const u=await tools.brep_ruled_partition_boolean({operands:[f.model,g.model],operation:'xor'})
  const s=await tools.brep_ruled_slice({model:f.model,surface:c})
  return [p.seamCount,u.model.bodies.length,s.regions,s.curves.length]`,
  })
  expect(code.result).toEqual([1, 2, cut.regions, 1])
  expect((await bridge.invokeTool('brep_ruled_slice', { model: a.model, surface, maxWork: 1 })).ok).toBe(false)
}, 120000)

it('edits a closed pocket with a reusable two-face lens', async () => {
  const surfaces = [saddle(0), saddle(3), circularTool()]
  const rules = [
    { operation: 'between', first: 0, second: 1 },
    { operation: 'betweenBelow', first: 1, second: 2 },
    { operation: 'difference', first: 0, second: 1 },
  ]
  const cut = await cli<PartitionedRuledBody>('brep_ruled_regions', { surfaces, rules })
  expect(cut.partition.seamCount).toBe(4)
  expect(cut.partition.holes.map(h => h.length)).toEqual([1, 0])
  expect(cut.partition.holes[0]?.[0]?.map(e => e.adjacentPanel)).toEqual([1, 1, 1, 1])
  expect(cut.partition.panels[1]?.every(e => e.pcurves.length === 3)).toBe(true)
  expect(cut.model.faces.some(f => f.holes.length === 1)).toBe(true)
  const expression = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const surfaces=${JSON.stringify(surfaces)},rules=${JSON.stringify(rules)}
  const a=await tools.brep_ruled_regions({surfaces,rules:rules.slice(0,2)})
  rules.push({operation:'union',first:2,second:1})
  const b=await tools.brep_ruled_regions({surfaces,rules})
  return [a.model.faces.length,a.model.edges.length,b.intervals]`,
  })
  expect(expression.result).toEqual([2, 4, [[[0, 1]], [[0, 2]]]])
  for (const invalid of [
    [{ operation: 'difference', first: 0, second: 0 }],
    [{ operation: 'between', first: 0, second: 3 }],
    Array(65).fill(rules[0]),
  ])
    expect((await bridge.invokeTool('brep_ruled_regions', { surfaces, rules: invalid })).ok).toBe(false)
}, 120000)

it('sections a pocket without making the cutter visible to the stock expression', async () => {
  const args = {
    surfaces: [saddle(0), saddle(3), circularTool()],
    rules: [
      { operation: 'between', first: 0, second: 1 },
      { operation: 'betweenBelow', first: 1, second: 2 },
      { operation: 'difference', first: 0, second: 1 },
    ],
    surface: saddle(3 - 1 / 32),
  }
  const r = await cli<RuledSlice>('brep_ruled_slice_regions', args)
  expect(r.curves).toHaveLength(4)
  expect(r.partition.seamCount).toBe(8)
  expect(r.partition.maps).toHaveLength(4)
  expect(r.outside.faces).toHaveLength(1)
  const code = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const x=await tools.brep_ruled_slice_regions(${JSON.stringify(args)})
 return [x.curves.length,x.below.bodies.length,x.above.bodies.length]`,
  })
  expect(code.result).toEqual([4, 1, 1])
  expect(
    (
      await bridge.invokeTool('brep_ruled_slice_regions', {
        ...args,
        rules: [{ operation: 'between', first: 1, second: 3 }],
      })
    ).ok,
  ).toBe(false)
}, 120000)

it('supports native UV frames, partial side walls and through cuts from all three interfaces', async () => {
  const surfaces = [saddle(0), saddle(3)]
  const square = (a: number, b: number) => [
    [a, a],
    [a, b],
    [b, b],
    [b, a],
  ]
  const footprints = [{ surface: 1, outer: square(0.125, 0.875), holes: [square(0.375, 0.625)] }]
  const rules = [
    { operation: 'between', first: 0, second: 1 },
    { operation: 'trim', first: 0, second: 0 },
  ]
  const partition = await cli<RuledPartition>('nurbs_ruled_partition', { surfaces, footprints })
  expect(partition.footprints.filter(f => f.includes(0))).toHaveLength(4)
  const stock = await cli<PartitionedRuledBody>('brep_ruled_regions', { surfaces, footprints, rules })
  expect(stock.model.bodies).toHaveLength(1)
  expect(stock.partition).toEqual(partition)
  const slice = await cli<RuledSlice>('brep_ruled_slice_regions', { surfaces, footprints, rules, surface: saddle(1) })
  expect(slice.curves).toHaveLength(12)
  expect(slice.outside.shells).toHaveLength(2)
  const code = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const r=await tools.brep_ruled_regions(${JSON.stringify({
      surfaces,
      footprints,
      rules: [...rules, { operation: 'difference', first: 0, second: 1 }],
    })})
    return r.model.bodies.length`,
  })
  expect(code.result).toBe(2)
  for (const invalid of [
    [],
    [
      {
        surface: 0,
        outer: [
          [0, 0],
          [1, 1],
          [0, 1],
          [1, 0],
        ],
      },
    ],
    [{ surface: 3, outer: square(0, 1) }],
  ])
    expect((await bridge.invokeTool('brep_ruled_regions', { surfaces, footprints: invalid, rules })).ok).toBe(false)
}, 120000)

it('cuts a stepped counterbore with two native circular boundaries', async () => {
  const circle = (r: number) => ({ surface: 1, center: [0.5, 0.5], axisU: [r, 0], axisV: [0, r] })
  const args = {
    surfaces: [saddle(0), saddle(3), saddle(2)],
    footprints: [circle(0.25), circle(0.125)],
    rules: [
      { operation: 'between', first: 0, second: 1 },
      { operation: 'between', first: 2, second: 1 },
      { operation: 'trim', first: 1, second: 0 },
      { operation: 'difference', first: 0, second: 2 },
      { operation: 'trim', first: 3, second: 1 },
      { operation: 'difference', first: 3, second: 4 },
    ],
  }
  const r = await cli<PartitionedRuledBody>('brep_ruled_regions', args)
  expect(r.model.bodies).toHaveLength(1)
  expect(r.partition.footprints).toEqual([[], [0], [0, 1]])
  expect(r.partition.seamCount).toBe(0)
  expect(r.intervals).toEqual([[[0, 2]], [[0, 1]], []])
  const code = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const x=await tools.brep_ruled_slice_regions(${JSON.stringify({ ...args, surface: saddle(2.5) })})
    return [x.curves.length,x.below.bodies.length,x.above.bodies.length]`,
  })
  expect(code.result).toEqual([4, 1, 1])
  expect(
    (await bridge.invokeTool('nurbs_ruled_partition', { surfaces: args.surfaces, footprints: [circle(0)] })).ok,
  ).toBe(false)
}, 120000)
