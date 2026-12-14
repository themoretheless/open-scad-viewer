import { McpServer } from '@modelcontextprotocol/server'
import { beforeAll, afterAll, expect, it } from 'vitest'
import { registerCadKernelTools } from '../src/mcp/cadKernel/tools'
import { CodeModeBackendBridge } from '../src/mcp/codeMode/backendBridge'
import { executeCodeModeScript } from '../src/mcp/codeMode/executeSandbox'
import { parseOsvCliArgs } from '../src/mcp/openCli/cliParser'

let bridge: CodeModeBackendBridge
beforeAll(async () => {
  const server = new McpServer({ name: 'patches', version: '1' })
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

it('preserves disjoint patch UVs and welds a crease even with identical face IDs', async () => {
  const flat = {
    degreeU: 1,
    degreeV: 1,
    knotsU: [-1, -1, 5, 5],
    knotsV: [2, 2, 3, 3],
    controlPoints: [0, 1].map(i => [0, 1].map(j => [i, j, 0])),
    weights: [
      [1, 1],
      [1, 1],
    ],
  }
  const folded = { ...flat, controlPoints: [0, 1].map(i => [0, 1].map(j => [1, j, i])) }
  const patches = { patches: [flat, folded], faceIds: [3, 3] }
  const op = 'nurbs_patches_tessellate'
  const args = { patches, segments: [1, 2] }
  const m = await cli<{
    charts: { indices: number[]; uv: number[] }[]
    positions: number[]
    indices: number[]
    faceIds: number[]
  }>(op, args)
  expect(m.faceIds).toEqual(Array(8).fill(3))
  expect(m.positions).toHaveLength(9 * 3)
  let at = 0
  m.charts.forEach(({ indices, uv }, p) => {
    for (const k of indices) {
      const i = m.indices[at++]! * 3,
        u = (uv[2 * k]! + 1) / 6,
        v = uv[2 * k + 1]! - 2
      expect(m.positions.slice(i, i + 3)).toEqual(p ? [1, v, u] : [u, v, 0])
    }
  })
  expect(at).toBe(m.indices.length)
  for (const bad of [
    { segments: [0, 1] },
    { segments: [128, 128] },
    { segments: 17 },
    { charts: 0 },
    { patches: { ...patches, faceIds: [3] } },
  ]) {
    expect((await bridge.invokeTool(op, { ...args, ...bad })).ok).toBe(false)
  }
  const result = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `
 const args=${JSON.stringify(args)}
 const {charts}=await tools.nurbs_patches_tessellate(args)
 const out=[]
 for(let i=0;i<2;++i){
   const [u,v]=charts[i].uv
   const q=await tools.nurbs_derivatives({query:{kind:"normals",surface:args.patches.patches[i],samples:[{u,v}]}})
   out.push(q.result.values[0])
 }
 return out
 `,
  })
  expect(result.result).toEqual([
    [0, 0, 1],
    [-1, 0, 0],
  ])
})

it('clips a regular cubic and returns both clocks in native queries, OpenCLI and Code Mode', async () => {
  const row = [0, 1, 2, 3]
  const k = [0, 0, 0, 0, 1, 1, 1, 1]
  const first = {
    degreeU: 3,
    degreeV: 3,
    knotsU: k,
    knotsV: k,
    weights: row.map(() => row.map(() => 1)),
    controlPoints: row.map(i => row.map(j => [i, j, j + Number(j === 3) - 0.25 - Number(i === 3)])),
  }
  const second = {
    ...first,
    knotsU: [-2, -2, -2, -2, 5, 5, 5, 5],
    knotsV: [11, 11, 11, 11, 15, 15, 15, 15],
    controlPoints: row.map(i => row.map(j => [i, j, 0])),
  }
  const args = { surface: first, second }
  const op = 'nurbs_quadratic_contacts'
  type Section = import('../src/kernel/geometry/quadraticContacts').QuadraticSection
  const a = await cli<Section>(op, args)
  if (a.status !== 'resolved') throw Error('Expected a resolved regular section')
  expect(a.axis).toBe('v')
  expect(a.points).toEqual([])
  expect(a.branches).toHaveLength(1)
  expect(a.branches[0]).toMatchObject({ axis: 'v', multiplicity: 1 })
  expect(a.branches[0]!.imageErrorUpper).toBeLessThanOrEqual(1e-9)
  expect(a.branches[0]!.uvErrorUpper).toBeLessThanOrEqual(1e-10)
  expect(await cli(op, { ...args, options: { maxBoxes: a.boxesVisited - 1 } })).toEqual({
    status: 'unresolved',
    permitsTopologyChange: false,
  })
  const probe = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 60000,
    code: `
 const r=await tools.nurbs_intersect({query:{kind:"surface_surface",first:${JSON.stringify(first)},second:${JSON.stringify(second)}}})
 const evalAt=async trace=>(await tools.nurbs_section_trace({trace,action:"evaluate",fraction:0.5})).value
 const p=await evalAt(r.components[0].first)
 const q=await evalAt(r.components[0].second)
 return [r.coverage,r.permitsTopologyChange,Math.hypot(...p.point.map((x,i)=>x-q.point[i])),Math.abs(-2+7*p.uv[0]-q.uv[0])]
 `,
  })
  expect(probe.result).toMatchObject(['numerically_resolved', false, expect.any(Number), expect.any(Number)])
  for (const d of (probe.result as number[]).slice(2)) expect(d).toBeLessThan(1e-9)
}, 120000)
