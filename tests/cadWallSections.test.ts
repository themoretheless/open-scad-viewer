import { McpServer } from '@modelcontextprotocol/server'
import { beforeAll, afterAll, describe, expect, it } from 'vitest'
import { registerCadKernelTools } from '../src/mcp/cadKernel/tools'
import { CodeModeBackendBridge } from '../src/mcp/codeMode/backendBridge'
import { executeCodeModeScript } from '../src/mcp/codeMode/executeSandbox'
import { generateOpenCliSpec } from '../src/mcp/openCli/openCliSpec'

let bridge: CodeModeBackendBridge
beforeAll(async () => {
  const server = new McpServer({ name: 'wall-test', version: '1' })
  registerCadKernelTools(server)
  bridge = await CodeModeBackendBridge.connect(server)
})
afterAll(async () => {
  await bridge?.close()
})

const first = { kind: 'cylinder', origin: [0, 0, 0], axis: [0, 0, 1], heights: [0, 16], radius: 2 }
const second = {
  kind: 'frustum',
  origin: [0.3, 0.12 + 0.96 * 8, 8.13 - 0.28 * 8],
  axis: [0, -0.96, 0.28],
  height: 16,
  bottomRadius: 1.45,
  topRadius: 0.95,
}
const query = { kind: 'revolution_walls', first, second }
const options = { distanceTolerance: 1e-7, maxBoxes: 8192 }

describe('finite wall sections', () => {
  it('publishes both loops and their lifts on both surfaces through MCP', async () => {
    const response = await bridge.invokeTool('nurbs_intersect', { query, options })
    if (!response.ok) throw new Error(JSON.stringify(response.value))
    expect(response.value).toMatchObject({
      permitsTopologyChange: false,
      coverage: 'numerically_resolved',
      unresolved: [],
    })
    const { components, boxesVisited } = response.value as {
      components: {
        kind: string
        complete: boolean
        distanceBound: number
        liftDeviation: number
        spans: number
        firstUv: unknown[]
        secondUv: unknown[]
      }[]
      boxesVisited: number
    }
    expect(boxesVisited).toBeLessThanOrEqual(8192)
    expect(components).toHaveLength(2)
    for (const c of components) {
      expect(c.kind).toBe('traced')
      expect(c.complete).toBe(true)
      expect(c.spans).toBeGreaterThan(0)
      expect(c.distanceBound).toBeLessThanOrEqual(options.distanceTolerance)
      expect(c.liftDeviation).toBeLessThanOrEqual(1e-6)
      expect(c.firstUv.length).toBeGreaterThan(1)
      expect(c.secondUv.length).toBeGreaterThan(1)
    }
  }, 150000)
  it('retains budget failures in Code Mode and includes the variant in the direct OpenCLI command', async () => {
    const args = { query, options: { ...options, maxBoxes: 1 } }
    const result = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30000,
      code: `return await tools.nurbs_intersect(${JSON.stringify(args)})`,
    })
    expect(result.result).toMatchObject({
      coverage: 'incomplete',
      components: [],
      unresolved: [{ reason: 'budget_exceeded' }],
      permitsTopologyChange: false,
    })
    const spec = await generateOpenCliSpec(bridge)
    const direct = spec.commands.find(c => c.name === 'call')?.commands?.find(c => c.name === 'direct')
    const command = direct?.commands?.find(c => c.name === 'nurbs_intersect')
    expect(JSON.stringify(command)).toContain('revolution_walls')
  }, 45000)
  it('rejects a sphere in the wall-specific variant', async () => {
    const response = await bridge.invokeTool('nurbs_intersect', {
      query: { ...query, first: { kind: 'sphere', center: [0, 0, 0], radius: 2 } },
    })
    expect(response.ok).toBe(false)
  })
})

describe('infinite carrier recognition', () => {
  const surface = {
    degreeU: 2,
    degreeV: 1,
    knotsU: [0, 0, 0, 1, 1, 1],
    knotsV: [0, 0, 1, 1],
    controlPoints: [
      [1, 0],
      [1, 1],
      [0, 1],
    ].map(([x, y]) => [
      [5 * x!, 5 * y!, 0],
      [0, 0, 6],
    ]),
    weights: [
      [1, 1],
      [Math.SQRT1_2, Math.SQRT1_2],
      [1, 1],
    ],
  }
  it('checks a Code Mode result against a second request and refuses an unrelated cone', async () => {
    const run = await executeCodeModeScript(bridge, {
      readOnly: true,
      timeoutMs: 30000,
      code: `
      const surface=${JSON.stringify(surface)}
      const r=await tools.nurbs_recognize_surface({surface})
      const same=await tools.nurbs_recognize_surface({surface,carrier:r.carrier})
      const shifted=await tools.nurbs_recognize_surface({surface,carrier:{...r.carrier,apex:[0,0,5]}})
      return {r,same,shifted}
      `,
    })
    expect(run.result).toMatchObject({
      r: { carrier: { kind: 'cone' }, withinTolerance: true, permitsTopologyChange: false },
      same: { withinTolerance: true },
      shifted: { withinTolerance: false },
    })
  }, 45000)
  it('keeps the section plane offset convention for unnormalized normals', async () => {
    const plane = { ...surface, controlPoints: surface.controlPoints.map((row, i) => row.map((_, j) => [i, j, 3])) }
    const checked = await bridge.invokeTool('nurbs_recognize_surface', {
      surface: plane,
      carrier: { kind: 'plane', normal: [0, 0, 2], offset: 6 },
    })
    expect(checked.value).toMatchObject({
      carrier: { kind: 'plane', normal: [0, 0, 1], offset: 3 },
      withinTolerance: true,
    })
    const wrong = await bridge.invokeTool('nurbs_recognize_surface', {
      surface: plane,
      carrier: { kind: 'plane', normal: [0, 0, 1], offset: -3 },
    })
    expect(wrong.value).toMatchObject({ withinTolerance: false })
    const invalid = await bridge.invokeTool('nurbs_recognize_surface', {
      surface: plane,
      carrier: { kind: 'cone', apex: [0, 0, 0], axis: [0, 0, 1], halfAngleRad: Math.PI },
    })
    expect(invalid.ok).toBe(false)
  })
})
