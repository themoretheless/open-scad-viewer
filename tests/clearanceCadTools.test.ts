import { McpServer } from '@modelcontextprotocol/server'
import { beforeAll, afterAll, expect, it } from 'vitest'
import { registerCadKernelTools } from '../src/mcp/cadKernel/tools'
import { CodeModeBackendBridge } from '../src/mcp/codeMode/backendBridge'
import { executeCodeModeScript } from '../src/mcp/codeMode/executeSandbox'
import { parseOsvCliArgs } from '../src/mcp/openCli/cliParser'

import type { NurbsBrep, SolidClearance, SolidAssembly, SolidMotionReport } from '../src/kernel/geometry/brep'

let bridge: CodeModeBackendBridge
beforeAll(async () => {
  const server = new McpServer({ name: 'clearance', version: '1' })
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
const first = { kind: 'torus', center: [0, 0, 0], axis: [0, 0, 1], major: 3, minor: 1 }
const second = { kind: 'torus', center: [3, 0, 0], axis: [0, -1, 0], major: 2, minor: 0.5 }
it('separates interlocked rings and reports the vertex witness for a stricter gap', async () => {
  const checked = await cli<SolidClearance>('brep_check_clearance', { first, second, minimumMm: 0.49 })
  expect(checked).toMatchObject({ status: 'clear', lowerMm: 0.49, method: 'ringEnvelope' })
  expect(checked.ringCells).toBeGreaterThan(0)
  const merged = await cli<{ model: NurbsBrep }>('brep_solid_boolean', { first, second, operation: 'union' })
  expect(merged.model.bodies).toHaveLength(2)
  expect(merged.model.faces).toHaveLength(32)
  const result = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const a=await tools.brep_make_primitive({shape:${JSON.stringify(first)}})
    const b=await tools.brep_make_primitive({shape:${JSON.stringify(second)}})
    const q=await tools.brep_check_clearance({first:a.model,second:b.model,minimumMm:0.51})
    const i=await tools.brep_solid_boolean({first:b.model,second:a.model,operation:'intersection'})
    return [q.status,q.vertexUpperMm,i.model.bodies.length]`,
  })
  expect(result.result).toEqual(['vertexBelowMinimum', expect.closeTo(0.5, 10), 0])
}, 60000)

it('distinguishes nesting, a shaft through a ring, limited work and invalid input', async () => {
  const shaft = { kind: 'cylinder', origin: [0, 0, 0], axis: [0, 0, 1], radius: 0.5, heights: [-5, 5] }
  const test = (options: object) =>
    cli<SolidClearance>('brep_check_clearance', { first, second, minimumMm: 0.2, ...options })
  expect((await test({ second: shaft, minimumMm: 1.49 })).status).toBe('clear')
  expect((await test({ maxWork: 2 })).status).toBe('workLimit')
  expect((await test({ second: { ...first, minor: 0.5 } })).status).not.toBe('clear')
  expect((await bridge.invokeTool('brep_check_clearance', { first, second, minimumMm: 0 })).ok).toBe(false)
}, 60000)

it('assembles repeated parts atomically and identifies the pair with an insufficient gap', async () => {
  const link = { ...first, minor: 0.5 }
  const parts = [link, { ...link, center: [4.5, 0, 0], axis: [0, -1, 0] }, { ...link, center: [9, 0, 0] }]
  const x = await cli<SolidAssembly>('brep_assemble_solids', { parts, minimumMm: 0.49 })
  expect(x.model?.bodies).toHaveLength(3)
  expect(x.report).toMatchObject({ status: 'clear', pairCount: 3, blockingPair: null, lowerMm: 0.49 })
  expect(x.report.pairs.map(p => p.method)).toEqual(['ringEnvelope', 'controlBox', 'ringEnvelope'])
  const result = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const parts=${JSON.stringify(parts)}
      parts[2].center[0]=9.25
      const {model,report}=await tools.brep_assemble_solids({parts,minimumMm:0.49})
      return [model,report.status,report.blockingPair,report.lowerMm,report.pairs[2].vertexUpperMm]`,
  })
  expect(result.result).toEqual([null, 'vertexBelowMinimum', [1, 2], null, expect.closeTo(0.25, 10)])
  const limited = await cli<SolidAssembly>('brep_assemble_solids', { parts, minimumMm: 0.49, maxWork: 1 })
  expect(limited).toMatchObject({ model: null, report: { blockingPair: [0, 1], status: 'workLimit', remaps: [] } })
  expect((await bridge.invokeTool('brep_assemble_solids', { parts: [link], minimumMm: 1 })).ok).toBe(false)
}, 60000)

it('reuses the resulting solid set in later Booleans without welding or renaming its ends', async () => {
  const link = { ...first, minor: 0.5 }
  const middle = { ...link, center: [4.5, 0, 0], axis: [0, -1, 0] }
  const parts = [link, middle, { ...link, center: [9, 0, 0] }]
  const assembly = await cli<SolidAssembly>('brep_assemble_solids', { parts, minimumMm: 0.49 })
  const change = (a: NurbsBrep | null, operation: string) =>
    cli<{ model: NurbsBrep }>('brep_solid_boolean', { first: a, second: middle, operation })
  const rest = await change(assembly.model, 'difference')
  expect(rest.model.bodies).toHaveLength(2)
  const restored = await change(rest.model, 'union')
  expect(restored.model.bodies).toHaveLength(3)
  expect((await change(restored.model, 'intersection')).model.bodies).toHaveLength(1)
}, 60000)

it('retains an eccentric shaft through annular caps and reports a radial bound', async () => {
  const sleeve = { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], height: 8, outerRadius: 2.5, innerRadius: 1.5 }
  const shaft = { kind: 'cylinder', origin: [0.2, 0, 0], axis: [0, 0, 1], radius: 1, heights: [-2, 10] }
  const fit = await cli<SolidAssembly>('brep_assemble_solids', { parts: [shaft, sleeve], minimumMm: 0.29 })
  expect(fit.model?.bodies).toHaveLength(2)
  expect(fit.report.pairs[0]?.method).toBe('radialEnvelope')
  expect(fit.report.pairs[0]?.radialCells).toBeGreaterThan(0)
  expect(fit.report.lowerMm).toBeCloseTo(0.3, 9)
  const refusal = await cli<SolidClearance>('brep_check_clearance', { first: sleeve, second: shaft, minimumMm: 0.31 })
  expect(refusal.status).not.toBe('clear')
}, 60000)

it('moves along a rational NURBS path and locates an obstruction missed by endpoint checks', async () => {
  const box = async (x: number) =>
    (await cli<{ model: NurbsBrep }>('brep_make_box', { min: [x, 0, 0], max: [x + 1, 1, 1] })).model
  const moving = await box(-4)
  const fixed = await box(0)
  const motion = (trajectory: object, maxWork = 100000) =>
    cli<{ model: NurbsBrep | null; report: SolidMotionReport }>('brep_move_with_clearance', {
      moving,
      fixed,
      trajectory,
      minimumMm: 0.9,
      maxWork,
    })
  const arch = {
    degree: 2,
    controlPoints: [
      [0, 0, 0],
      [4, 8, 0],
      [8, 0, 0],
    ],
    weights: [1, 0.75, 1],
    knots: [-2, -2, -2, 7, 7, 7],
  }
  const x = await motion(arch)
  expect(x.model?.bodies).toHaveLength(1)
  expect(x.report).toMatchObject({ status: 'clear', translationMm: [8, 0, 0], domain: [-2, 7], certifiedUntil: 7 })
  const bad = await motion({ ...arch, weights: [1, 0.001, 1] })
  expect(bad.model).toBeNull()
  expect(bad.report.status).toBe('vertexBelowMinimum')
  expect(bad.report.intervals[0]?.vertexParameter).toBe(2.5)
  const via = [
    [0, 0, 0],
    [0, 3, 0],
    [8, 3, 0],
    [8, 0, 0],
  ]
  const limited = await motion(via, 4)
  expect(limited.report).toMatchObject({ status: 'workLimit', workUsed: 4, lowerMm: null })
  expect(limited.report.certifiedUntil).toBeGreaterThan(0)
  expect((await motion(via)).report.intervals).toHaveLength(3)
  const response = await executeCodeModeScript(bridge, {
    readOnly: true,
    timeoutMs: 30000,
    code: `const moving={kind:'cylinder',origin:[0.2,0,0],axis:[0,0,1],radius:1,heights:[-14,-2]}
   const fixed={kind:'tube',origin:[0,0,0],axis:[0,0,1],height:8,outerRadius:2.5,innerRadius:1.5}
   const {model,report}=await tools.brep_move_with_clearance({moving,fixed,trajectory:[[0,0,2],[0,0,14]],minimumMm:0.29})
   return [model.bodies.length,report.translationMm,report.intervals[0].method,report.lowerMm]`,
  })
  expect(response.result).toEqual([1, [0, 0, 12], 'radialEnvelope', expect.closeTo(0.3, 9)])
}, 60000)
