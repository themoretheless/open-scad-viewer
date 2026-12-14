import { beforeAll, expect, it, vi } from 'vitest'
import { createRenderer, h, nextTick, ref, shallowRef } from 'svet'
import Panel from '../src/components/SurfaceInspectionPanel.svt'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import type { NurbsSurface } from '../src/kernel/nurbsSurface'
import { surfaceInspectionGuide, type InspectionGuide } from '../src/kernel/surfaceInspectionGuide'
import { inspectSurface, validSurfaceEvidence } from '../src/kernel/surfaceInspection'
import * as client from '../src/kernel/retainedCadClient'
import { createMainSolidWorkerHandler } from '../src/kernel/mainSolidWorkerRuntime'
import { mainSolidExpectation, mainSolidResult, type MainSolidResponse } from '../src/kernel/mainSolidProtocol'
import { McpServer } from '@modelcontextprotocol/server'
import { registerCadKernelTools } from '../src/mcp/cadKernel/tools'
import { CodeModeBackendBridge } from '../src/mcp/codeMode/backendBridge'
import { executeCodeModeScript } from '../src/mcp/codeMode/executeSandbox'

beforeAll(async () => {
  await warmGeometryKernel()
})

const patch = (fold = false): NurbsSurface => ({
  degreeU: 2,
  degreeV: 1,
  knotsU: [2, 2, 2, 5, 5, 5],
  knotsV: [-1, -1, 3, 3],
  controlPoints: (fold ? [0, 1, 0] : [0, 0.5, 1]).map(x => [0, 1].map(y => [x, y, 0])),
  weights: [
    [1, 1],
    [1, 1],
    [1, 1],
  ],
})
const complete = { scope: 'surface' as const, maxSpans: 100 }
const iso = { scope: 'iso' as const, axis: 0 as const, parameter: 0.25, tolerance: 1e-8, maxSpans: 100 }
it('draws the two distinct preimages on a non-unit chart and uses the fixed V coordinate for a U fiber', () => {
  const source = patch(true)
  const report = inspectSurface(source, complete)
  expect(report.status).toBe('present')
  const g = surfaceInspectionGuide(source, report)
  expect(g.lines).toHaveLength(2)
  expect(g.witness).toEqual([0.375, 0.5, 0])
  const original = patch()
  const line = inspectSurface(original, iso)
  expect(line).toMatchObject({ status: 'iso-simple', surfaceAbsenceProven: false })
  expect(validSurfaceEvidence(line, complete)).toBe(false)
  expect(validSurfaceEvidence(line, { ...iso, axis: 1 })).toBe(false)
  expect(validSurfaceEvidence(line, { ...iso, parameter: 0.4 })).toBe(false)
  const points = surfaceInspectionGuide(original, line).lines[0]!
  expect(points[0]).toEqual([0, 0.25, 0])
  expect(points.at(-1)).toEqual([1, 0.25, 0])
  const alongV = inspectSurface(original, { ...iso, axis: 1 })
  const other = surfaceInspectionGuide(original, alongV).lines[0]!
  expect(other[0]).toEqual([0.25, 0, 0])
  expect(other.at(-1)).toEqual([0.25, 1, 0])
})
it('delivers equivalent evidence in the worker, Code Mode and MCP', async () => {
  const replies: MainSolidResponse[] = []
  const handle = createMainSolidWorkerHandler(m => replies.push(m))
  const server = new McpServer({ name: 'surface-test', version: '1' })
  registerCadKernelTools(server)
  const bridge = await CodeModeBackendBridge.connect(server)
  try {
    for (const query of [complete, iso]) {
      const surface = patch(query.scope === 'surface')
      const job = { kind: 'surfaceAudit' as const, query, surface }
      await handle({ version: 1, id: replies.length + 1, job })
      const r = replies.at(-1)!
      if (!r.ok) throw Error(JSON.stringify(r.error))
      expect(mainSolidResult(mainSolidExpectation(job), r.result)).toBe(true)
      const { scope, ...opts } = query
      const name =
        scope === 'iso' ? 'nurbs_surface_iso_self_intersection_audit' : 'nurbs_surface_self_intersection_audit'
      const input = { surface, ...opts }
      const tool = await bridge.invokeTool(name, input)
      expect(tool.ok).toBe(true)
      expect(tool.value).toEqual(r.result)
      const scripted = await executeCodeModeScript(bridge, {
        readOnly: true,
        timeoutMs: 30000,
        code: `return await tools.${name}(${JSON.stringify(input)})`,
      })
      expect(scripted.result).toEqual(r.result)
      expect((await bridge.invokeTool(name, { ...input, presenceProven: true })).ok).toBe(false)
    }
  } finally {
    await bridge.close()
  }
}, 90000)

type Ui = {
  tag: string
  parent: Ui | null
  text: string
  children: Ui[]
  props: Record<string, unknown> & { onClick: () => Promise<void> }
}
function host() {
  const node = (tag: string): Ui => ({ tag, parent: null, text: '', children: [], props: {} as Ui['props'] })
  const renderer = createRenderer<Ui, Ui>({
    createElement: node,
    createComment: node,
    createText: t => ({ ...node('#text'), text: t }),
    setText: (n, t) => {
      n.text = t
    },
    setElementText: (n, t) => {
      n.text = t
    },
    parentNode: n => n.parent,
    nextSibling: () => null,
    insert(n, p) {
      n.parent = p
      p.children.push(n)
    },
    remove(n) {
      if (n.parent) n.parent.children = n.parent.children.filter(x => x !== n)
    },
    patchProp: (n, key, _, v) => {
      n.props[key] = v
    },
  })
  const surface = shallowRef(patch(true)),
    ru = ref(false),
    active = ref(true),
    root = node('root'),
    displays: (InspectionGuide | null)[] = []
  const app = renderer.createApp({
    render: () =>
      h(Panel, {
        surface: surface.value,
        ru: ru.value,
        active: active.value,
        onDisplay: (v: InspectionGuide | null) => displays.push(v),
      }),
  })
  app.mount(root)
  const nodes = (n: Ui): Ui[] => [n, ...n.children.flatMap(nodes)]
  const button = (text: string) => nodes(root).find(n => n.tag === 'button' && n.text === text)!
  return { app, surface, ru, active, displays, button, all: () => nodes(root) }
}
it('clears the 3D guide on source changes and never publishes a stale response after cancellation', async () => {
  const { app, surface, ru, active, displays, button, all } = host()
  const run = vi.spyOn(client, 'surfaceAudit')
  try {
    button('Surface self-intersections').props.onClick()
    await nextTick()
    await button('Check for self-intersections').props.onClick()
    await nextTick()
    expect(displays.at(-1)?.lines).toHaveLength(2)
    expect(all().some(n => n.text === 'Self-intersection confirmed.')).toBe(true)
    const old = inspectSurface(surface.value, complete)
    surface.value = patch()
    ru.value = true
    await nextTick()
    expect(displays.at(-1)).toBeNull()
    let finish!: () => void
    run.mockImplementationOnce(
      () =>
        new Promise(resolve => {
          finish = () => resolve(old)
        }),
    )
    const pending = button('Проверить самопересечения').props.onClick()
    await nextTick()
    const signal = run.mock.calls.at(-1)![2]
    expect(signal?.aborted).toBe(false)
    active.value = false
    await nextTick()
    expect(signal?.aborted).toBe(true)
    finish()
    await pending
    expect(displays.at(-1)).toBeNull()
    expect(all().some(n => n.props['data-status'] === 'present')).toBe(false)
    active.value = true
    await nextTick()
    await button('Проверить самопересечения').props.onClick()
    await nextTick()
    expect(all().some(n => n.text === 'На всей поверхности самопересечений нет.')).toBe(true)
  } finally {
    run.mockRestore()
    app.unmount()
  }
})
