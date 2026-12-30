import { setImmediate as realSetImmediate } from 'node:timers'
import { sketchCurveConstraintResidual } from '../src/app/sketchCurveConstraints'
import { createSolidNurbsCurve } from '../src/kernel/solidNurbs'
import { createRenderer, h, nextTick, shallowReactive, shallowRef } from 'svet'
import { describe, it, expect, vi, afterEach, beforeAll } from 'vitest'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { IDBFactory } from 'fake-indexeddb'
import * as stepStore from '../src/kernel/cadStepIndexedDb'
import * as geometryKernel from '../src/kernel/geometry/kernel'
import * as transparencyKernel from '../src/kernel/geometry/transparentBspKernel'
import { useModelingGrid } from '../src/app/modelingGrid'
import { cylindricalDiameter } from '../src/features/directModeler/diameterEdit'
import DirectModeler from '../src/features/DirectModeler.svt'
import type { MainSolidJob } from '../src/kernel/mainSolidProtocol'
import type { MainSolidRunOptions } from '../src/kernel/mainSolidWorkerClient'
beforeAll(async () => {
  await import('../src/components/CurvePointTrimControls.svt')
  await import('../src/components/ProfileIntersectionPresentation.svt')
})

beforeAll(async () => {
  // Native geometry fixtures need the same initialized runtime as interactions
  // in the browser; cold compilation belongs to setup, not one selected test.
  await geometryKernel.warmGeometryKernel()
  // Scene rows load asynchronously; selected tests must not rely on earlier mounts.
  await import('../src/components/SceneVirtualList.svt')
  await import('../src/components/CurvePointTrimControls.svt')
  await import('../src/components/CadDimensionOverlay.svt')
  await import('../src/components/SketchDimensionPanel.svt')
  await import('../src/components/SurfaceDistanceCheck.svt')
  await import('../src/components/ExpressionShellCheck.svt')
  await import('../src/components/SurfacePairChecks.svt')
  await import('../src/components/ProfileBridgeCheck.svt')
  await import('../src/components/FrozenGraphBodyPanel.svt')
  await import('../src/components/SourceGraphG2Preview.svt')
  await import('../src/components/SourceBodyFailureNotice.svt')
  await import('../src/components/ShellDistanceSummary.svt')
  await import('../src/components/SolidVolumeWitness.svt')
  await import('../src/components/SolidVolumeDistance.svt')
  await import('../src/components/MaterialPathCheck.svt')
  await import('../src/components/BodyArrayRoundControls.svt')
  await import('../src/components/NurbsSweepRebuildControls.svt')
  await import('../src/components/VrControls.svt')
  await import('../src/features/GcodePanel.svt')
  await import('../src/features/LaserCamPanel.svt')
})
import {
  extrudeDirectSketch,
  parseDirectDocument,
  type DirectBody,
  type DirectDocument,
} from '../src/app/directModeling'
import { projectDirectPoint, unprojectDirectXY, defaultDirectCamera } from '../src/app/directModelingTools'
import { solidTopology } from '../src/app/directSolidTools'
import { sampleCurve } from '../src/app/directSketchGeometry'
import { inspectPolygonMesh } from '../src/kernel/geometry/polygon'
import { stringifyMeshJson } from '../src/exchange/meshJson'
import {
  createBrepBox,
  createBrepTube,
  analyzeNurbsBrep,
  createBrepCylinder,
  transformNurbsBrep,
  tessellateNurbsBrep,
} from '../src/kernel/geometry/brep'
import {
  extrudeHeightUpToBody,
  extrudeHeightUpToPlane,
  planarFaceTargets,
  planarFaceTargetAtTriangle,
} from '../src/app/directExtrusion'
vi.mock('../src/kernel/solidDraftHeadStore', () => ({
  readSolidDraftHead: async () => null,
  writeSolidDraftHead: async (key: string, _expected: string | null, text: string) => ({
    key,
    revision: crypto.randomUUID(),
    text,
  }),
}))
const previewWorkerRun = vi.hoisted(() => vi.fn())
const downloadArtifactBytes = vi.hoisted(() => vi.fn())
vi.mock('../src/exchange/downloadArtifact', () => ({ downloadBytes: downloadArtifactBytes }))
const displayWorkerRun = vi.hoisted(() => vi.fn())
const primitiveWorkerRun = vi.hoisted(() => vi.fn())
const measurementWorkerRun = vi.hoisted(() => vi.fn())
const boundaryWorkerRun = vi.hoisted(() => vi.fn())
const surfaceDisplayWorkerRun = vi.hoisted(() => vi.fn())
const topologyWorkerRun = vi.hoisted(() => vi.fn())
const bodyEdgesWorkerRun = vi.hoisted(() => vi.fn())
const faceSketchWorkerRun = vi.hoisted(() => vi.fn())
const bodySnapsWorkerRun = vi.hoisted(() => vi.fn())
const sketchSnapsWorkerRun = vi.hoisted(() => vi.fn())
vi.mock('../src/kernel/solidPreviewWorker', async () => {
  const { bodySnapGeometry } = await import('../src/kernel/solidSnapGeometry')
  const { sketchSnapGeometry } = await import('../src/app/modelingSnaps')
  const { prepareSolidFaceSketch } = await import('../src/kernel/solidFaceSketch')
  const { solidBodyEdges } = await import('../src/kernel/solidBodyEdges')
  const { solidTopology } = await import('../src/app/directSolidTools')
  const { retainedProfileDisplay } = await import('../src/app/retainedSketchProfile')
  const { tessellateSolidNurbsSurface, sampleSolidNurbsCurve } = await import('../src/kernel/solidNurbs')
  const { measureSurfaceBoundaries } = await import('../src/kernel/solidSurfaceDiagnostics')
  const { measureFaceDistance, measureShellDistance } = await import('../src/kernel/solidMeasurements')
  const { measureNurbsSurfaceDistance } = await import('../src/kernel/nurbsSurface')
  const { measureNurbsCurveDistance } = await import('../src/kernel/nurbsCurve')
  const { measureSolidVertices, measureSolidEdgeCurvature } = await import('../src/kernel/solidMeasurements')
  const { addSolidPrimitive } = await import('../src/kernel/solidPrimitive')
  const { importSolidRushGraph } = await import('../src/exchange/solidRushGraphImport')
  const { prepareSolidDisplay } = await import('../src/kernel/solidDisplayPreparation')
  const { parseDirectDocument } = await import('../src/app/directModeling')
  const { applyDirectExtrusionProfile } = await import('../src/app/directExtrusion')
  const { applySolidRevolve } = await import('../src/kernel/solidRevolve')
  const { applySolidBodyEdit } = await import('../src/kernel/solidBodyEdit')
  const { applySolidFullRound } = await import('../src/kernel/solidFullRound')
  const { applySolidProfileEdit } = await import('../src/kernel/solidProfileEdit')
  const { prepareSolidProfile } = await import('../src/kernel/solidProfilePreparation')
  const { refitSolidNurbs } = await import('../src/kernel/solidCurveReduction')
  const { buildSolidSurface } = await import('../src/kernel/solidSurfaceConstruction')
  const { matchSolidCurve } = await import('../src/kernel/solidCurveMatching')
  const { matchSolidSurface, prepareSolidSurfaceSeams } = await import('../src/kernel/solidSurfaceMatching')
  const { applySolidPointEdit } = await import('../src/kernel/solidPointEdit')
  const { applySolidSketchEdit } = await import('../src/kernel/solidSketchEdit')
  const { applySolidBoolean } = await import('../src/kernel/solidBoolean')
  const { applySolidMinkowski } = await import('../src/kernel/solidMinkowski')
  const { applySolidSceneEdit } = await import('../src/kernel/solidSceneEdit')
  const { applySolidBrepTool } = await import('../src/kernel/solidBrepTool')
  const { applySolidNurbsEdit } = await import('../src/kernel/solidNurbsEdit')
  const { offsetSolidCurve } = await import('../src/kernel/solidCurveOffset')
  return {
    releaseIdleSolidWorkers: () => {},
    createSolidPreviewWorker: () => ({
      run: (job: MainSolidJob, options: MainSolidRunOptions) =>
        (job.kind === 'sketchSnaps'
          ? sketchSnapsWorkerRun(job)
          : job.kind === 'bodySnaps'
            ? bodySnapsWorkerRun(job)
            : job.kind === 'faceSketch'
              ? faceSketchWorkerRun(job)
              : job.kind === 'bodyEdges'
                ? bodyEdgesWorkerRun(job)
                : job.kind === 'topology'
                  ? topologyWorkerRun(job)
                  : job.kind === 'curveDisplay'
                    ? undefined
                    : job.kind === 'profileDisplay'
                      ? undefined
                      : job.kind === 'surfaceMesh'
                        ? surfaceDisplayWorkerRun(job)
                        : job.kind === 'surfaceBoundary'
                          ? boundaryWorkerRun(job)
                          : [
                                'shellDistance',
                                'faceDistance',
                                'surfaceDistance',
                                'curveDistance',
                                'measureVertices',
                                'measureEdge',
                                'manifoldMetrics',
                              ].includes(job.kind)
                            ? measurementWorkerRun(job)
                            : job.kind === 'primitive'
                              ? primitiveWorkerRun(job)
                              : job.kind === 'displayMesh'
                                ? displayWorkerRun(job)
                                : previewWorkerRun(job, options)) ??
        Promise.resolve().then(() =>
          job.kind === 'fullRound'
            ? applySolidFullRound(job.document, job.options)
            : job.kind === 'sketchSnaps'
              ? sketchSnapGeometry(structuredClone(job.sketch))
              : job.kind === 'bodySnaps'
                ? bodySnapGeometry(job.body)
                : job.kind === 'faceSketch'
                  ? prepareSolidFaceSketch(job.body, job.face)
                  : job.kind === 'bodyEdges'
                    ? solidBodyEdges(job.body)
                    : job.kind === 'topology'
                      ? solidTopology(job.mesh)
                      : job.kind === 'curveDisplay'
                        ? sampleSolidNurbsCurve(job.curve)
                        : job.kind === 'profileDisplay'
                          ? retainedProfileDisplay(job.profile)
                          : job.kind === 'surfaceMesh'
                            ? tessellateSolidNurbsSurface(job.item)
                            : job.kind === 'surfaceBoundary'
                              ? measureSurfaceBoundaries(job.a, job.b, job.options)
                              : job.kind === 'shellDistance'
                                ? measureShellDistance(job.options)
                                : job.kind === 'faceDistance'
                                  ? measureFaceDistance(job.options)
                                  : job.kind === 'surfaceDistance'
                                    ? measureNurbsSurfaceDistance(job.a, job.b, job.toleranceMm, job.maxCells)
                                    : job.kind === 'curveDistance'
                                      ? measureNurbsCurveDistance(job.a, job.b, job.toleranceMm, job.maxCells)
                                      : job.kind === 'measureVertices'
                                        ? measureSolidVertices(job.a, job.indexA, job.b, job.indexB)
                                        : job.kind === 'measureEdge'
                                          ? measureSolidEdgeCurvature(job.body, job.edge, job.parameter)
                                          : job.kind === 'primitive'
                                            ? addSolidPrimitive(job.document, job.options)
                                            : job.kind === 'rushGraphImport'
                                              ? importSolidRushGraph(job.document, job.text, job.group)
                                              : job.kind === 'displayMesh'
                                                ? prepareSolidDisplay(job.mesh, job.brep, job.segments)
                                                : job.kind === 'restoreDocument'
                                                  ? parseDirectDocument(job.text)
                                                  : job.kind === 'curveOffset'
                                                    ? offsetSolidCurve(job.document, job.options)
                                                    : job.kind === 'brepTool'
                                                      ? applySolidBrepTool(job.document, job.options)
                                                      : job.kind === 'nurbsEdit'
                                                        ? applySolidNurbsEdit(job.document, job.options)
                                                        : job.kind === 'pointEdit'
                                                          ? applySolidPointEdit(job.document, job.options)
                                                          : job.kind === 'sketchEdit'
                                                            ? applySolidSketchEdit(job.document, job.options)
                                                            : job.kind === 'minkowski3d'
                                                              ? applySolidMinkowski(job.document, job.options)
                                                              : job.kind === 'boolean'
                                                                ? applySolidBoolean(job.document, job.options)
                                                                : job.kind === 'sceneEdit'
                                                                  ? applySolidSceneEdit(
                                                                      typeof job.document === 'string'
                                                                        ? parseDirectDocument(job.document)
                                                                        : job.document,
                                                                      job.options,
                                                                    )
                                                                  : job.kind === 'curveMatch'
                                                                    ? matchSolidCurve(...job.args)
                                                                    : job.kind === 'surfaceMatch'
                                                                      ? matchSolidSurface(...job.args)
                                                                      : job.kind === 'seamPrepare'
                                                                        ? prepareSolidSurfaceSeams(...job.args)
                                                                        : job.kind === 'surfaceBuild'
                                                                          ? buildSolidSurface(job.document, job.options)
                                                                          : job.kind === 'nurbsRefit'
                                                                            ? refitSolidNurbs(job.document, job.options)
                                                                            : job.kind === 'profilePrepare'
                                                                              ? prepareSolidProfile(
                                                                                  job.document,
                                                                                  job.ids,
                                                                                  job.tolerance,
                                                                                )
                                                                              : job.kind === 'profileEdit'
                                                                                ? applySolidProfileEdit(
                                                                                    job.document,
                                                                                    job.options,
                                                                                  )
                                                                                : job.kind === 'bodyEdit'
                                                                                  ? applySolidBodyEdit(
                                                                                      job.document,
                                                                                      job.options,
                                                                                    )
                                                                                  : job.kind === 'revolve'
                                                                                    ? applySolidRevolve(
                                                                                        job.document,
                                                                                        job.options,
                                                                                      )
                                                                                    : applyDirectExtrusionProfile(
                                                                                        job.document,
                                                                                        job.options,
                                                                                      ),
        ),
      cancel: () => {},
      dispose: () => {},
    }),
  }
})
afterEach(() => {
  previewWorkerRun.mockReset()
  downloadArtifactBytes.mockReset()
  displayWorkerRun.mockReset()
  primitiveWorkerRun.mockReset()
  measurementWorkerRun.mockReset()
  boundaryWorkerRun.mockReset()
  surfaceDisplayWorkerRun.mockReset()
  topologyWorkerRun.mockReset()
  bodyEdgesWorkerRun.mockReset()
  faceSketchWorkerRun.mockReset()
  bodySnapsWorkerRun.mockReset()
  sketchSnapsWorkerRun.mockReset()
})
const svgWorkerRun = vi.hoisted(() => vi.fn())
vi.mock('../src/exchange/svgWorkerClient', () => ({
  createSvgWorkerClient: () => ({ run: svgWorkerRun, dispose: () => {} }),
}))
afterEach(() => svgWorkerRun.mockReset())
const contactWorkerRun = vi.hoisted(() => vi.fn())
const clearanceWorkerRun = vi.hoisted(() => vi.fn())
vi.mock('../src/kernel/solidClearanceWorker', async () => {
  const { inspectCadPairs } = await import('../src/kernel/cadInspection')
  const { inspectSolidIntersections } = await import('../src/kernel/solidDiagnostics')
  return {
    createSolidClearanceWorker: () => ({
      run: (job: MainSolidJob) =>
        job.kind === 'meshContacts'
          ? (contactWorkerRun(job) ??
            Promise.resolve().then(() =>
              inspectSolidIntersections(job.mesh, { maxWork: job.maxWork, maxContacts: job.maxContacts }),
            ))
          : (clearanceWorkerRun(job) ?? Promise.resolve(inspectCadPairs(job.bodies))),
      cancel: () => {},
      dispose: () => {},
    }),
  }
})
afterEach(() => {
  clearanceWorkerRun.mockReset()
  contactWorkerRun.mockReset()
})
async function flushClearance() {
  await new Promise<void>(resolve => realSetImmediate(resolve))
  for (let i = 0; i < 6; i++) {
    await Promise.resolve()
    await nextTick()
  }
}
class Node {
  parent: Node | null = null
  props: Record<string, unknown> = {}
  style: Record<string, unknown> = {}
  text = ''
  value: unknown = ''
  selected = false
  // Children are a doubly linked list so Vue's per-child insert/remove/nextSibling stay O(1);
  // unmounting a large preview fragment was quadratic with array filtering and indexOf.
  first: Node | null = null
  last: Node | null = null
  prev: Node | null = null
  next: Node | null = null
  private cached: Node[] | null = []
  get children(): Node[] {
    if (!this.cached) {
      this.cached = []
      for (let c = this.first; c; c = c.next) this.cached.push(c)
    }
    return this.cached
  }
  detach() {
    const p = this.parent
    if (!p) return
    if (this.prev) this.prev.next = this.next
    else p.first = this.next
    if (this.next) this.next.prev = this.prev
    else p.last = this.prev
    this.prev = this.next = this.parent = null
    p.cached = null
  }
  attach(p: Node, anchor: Node | null) {
    this.detach()
    const before = anchor?.parent === p ? anchor : null
    this.parent = p
    this.next = before
    this.prev = before ? before.prev : p.last
    if (this.prev) this.prev.next = this
    else p.first = this
    if (before) before.prev = this
    else p.last = this
    p.cached = null
  }
  clear() {
    for (let c = this.first; c;) {
      const next = c.next
      c.prev = c.next = c.parent = null
      c = next
    }
    this.first = this.last = null
    this.cached = []
  }
  constructor(public tag: string) {}
  get tagName() {
    return this.tag.toUpperCase()
  }
  get options() {
    return this.children.filter(n => n.tag === 'option')
  }
  get ownerSVGElement(): Node | null {
    return this.tag === 'svg' ? this : (this.parent?.ownerSVGElement ?? null)
  }
  get clientWidth() {
    return 1000
  }
  get clientHeight() {
    return 1000
  }
  getRootNode() {
    return { activeElement: null }
  }
  focus() {}
  select() {}
  scrollIntoView() {}
  querySelectorAll(): Node[] {
    return []
  }
  querySelector() {
    return null
  }
  addEventListener() {}
  removeEventListener() {}
  setPointerCapture() {}
  hasPointerCapture() {
    return false
  }
  getScreenCTM() {
    return { inverse: () => ({}) }
  }
  setAttribute(key: string, v: unknown) {
    this.props[key] = v
  }
  removeAttribute(key: string) {
    delete this.props[key]
  }
}
const renderer = createRenderer<Node, Node>({
  createElement: tag => new Node(tag),
  createText: text => {
    const n = new Node('#text')
    n.text = text
    return n
  },
  createComment: () => new Node('#comment'),
  setText: (n, t) => {
    n.text = t
  },
  setElementText: (n, t) => {
    n.clear()
    n.text = t
  },
  parentNode: n => n.parent,
  nextSibling: n => n.next,
  patchProp: (n, k, _old, v) => {
    n.props[k] = v
    if (k === 'value') n.value = v
  },
  insert: (n, p, anchor) => n.attach(p, anchor ?? null),
  remove: n => n.detach(),
  setScopeId: () => {},
  insertStaticContent: () => {
    throw Error('Unexpected static content')
  },
})
const mounts: Array<() => void> = []
afterEach(() => {
  mounts.splice(0).forEach(f => f())
  const settings = useModelingGrid()
  settings.enabled.value = true
  settings.grid.value = true
  settings.geometry.value = true
  settings.guides.value = true
  settings.step.value = 10
  settings.unit.value = 'mm'
  vi.unstubAllGlobals()
})
async function mount(
  props: Record<string, unknown> = {},
  savedDraft?: string,
  preferences: Record<string, string> = { 'scad-solid-dock': 'true' },
) {
  const sketch = {
    id: 's',
    name: 'Profile',
    closed: true,
    points: [
      [0, 0],
      [10, 0],
      [10, 10],
      [0, 10],
    ] as [number, number][],
  }
  let stored =
    savedDraft ??
    stringifyMeshJson({
      version: 1,
      sketches: [
        sketch,
        {
          id: 'circle',
          name: 'Circle',
          closed: true,
          analytic: { kind: 'circle', center: [20, 5], radius: 3, start: 0, sweep: 360 },
          points: sampleCurve({ kind: 'circle', center: [20, 5], radius: 3, start: 0, sweep: 360 }),
        },
        {
          id: 'line',
          name: 'Line',
          closed: false,
          points: [
            [0, -5],
            [2, -5],
          ],
        },
        {
          id: 'boundary',
          name: 'Boundary',
          closed: false,
          points: [
            [5, -10],
            [5, 0],
          ],
        },
      ],
      bodies: [{ ...extrudeDirectSketch(sketch, 10, 'b'), name: 'Cube' }],
    })
  vi.stubGlobal('navigator', {
    locks: { request: (_name: string, _options: unknown, action: () => unknown) => Promise.resolve(action()) },
  })
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => (k.includes('modeler') ? stored : (preferences[k] ?? null)),
    setItem: (k: string, v: string) => {
      if (k.includes('modeler')) stored = v
      else preferences[k] = v
    },
  })
  const windowListeners = new Map<string, (e: unknown) => void>()
  vi.stubGlobal('Document', class {})
  vi.stubGlobal('ShadowRoot', class {})
  vi.stubGlobal('document', { activeElement: null, getElementById: () => null })
  vi.stubGlobal('window', {
    document: { activeElement: null },
    addEventListener: (name: string, fn: (e: unknown) => void) => windowListeners.set(name, fn),
    removeEventListener: (name: string) => windowListeners.delete(name),
  })
  vi.stubGlobal('SVGSVGElement', Node)
  vi.stubGlobal(
    'DOMPoint',
    class {
      constructor(
        public x: number,
        public y: number,
      ) {}
      matrixTransform() {
        return this
      }
    },
  )
  const currentProps = shallowReactive({ open: true, locale: 'en', canAppend: true, remainingSource: 100000, ...props })
  const instance = shallowRef<{ solidCommands: unknown; executeSolidCommand: (id: string) => void } | null>(null)
  const root = new Node('root'),
    app = renderer.createApp({ setup: () => () => h(DirectModeler, { ...currentProps, ref: instance }) })
  app.mount(root)
  mounts.push(() => app.unmount())
  await nextTick()
  await flushClearance()
  const all = (n: Node = root): Node[] => [n, ...n.children.flatMap(all)]
  const text = (n: Node): string => n.text + n.children.map(text).join('')
  const findButton = (name: string) =>
    all().find(
      n =>
        n.tag === 'button' &&
        (text(n) === name ||
          n.props['aria-label'] === name ||
          n.props['aria-label'] === name.replace(/^\+ /, '') ||
          (name === '↶' && n.props['data-solid-control'] === 'history.undo') ||
          (name === '↷' && n.props['data-solid-control'] === 'history.redo')),
    )
  const button = (name: string) => {
    const n = findButton(name)
    if (!n) throw Error('Missing button ' + name)
    return n
  }
  // Context actions live in the command palette; fall back to executing the matching command by its label.
  const command = (name: string) => {
    const label = name.replace(/ · .*$/, '')
    return (
      instance.value?.solidCommands as Array<{ id: string; label: string; aliases?: readonly string[] }> | undefined
    )?.find(c => c.label === label || c.aliases?.includes(label))
  }
  const click = async (name: string, shiftKey = false) => {
    const n = findButton(name)
    if (n) {
      n.props.onClick({ shiftKey })
      await flushClearance()
      return
    }
    const c = command(name)
    if (!c) throw Error('Missing button ' + name)
    instance.value.executeSolidCommand(c.id)
    await flushClearance()
  }
  const svg = () => all().find(n => n.tag === 'svg' && n.props['aria-label'] === '3D body canvas')!
  const event = (n: Node, x = 0, y = 0) => ({
    button: 0,
    target: n,
    currentTarget: n,
    clientX: x,
    clientY: y,
    pointerId: 1,
    preventDefault() {},
    stopPropagation() {},
  })
  const pointer = async (n: Node, x = 0, y = 0) => {
    n.props.onPointerdown(event(n, x, y))
    await nextTick()
  }
  return {
    commands: () =>
      instance.value.solidCommands as Array<{ id: string; label: string; enabled?: boolean; disabledReason?: string }>,
    storageChanged: () => windowListeners.get('storage')?.({ key: 'scad-solid-modeler-v1' }),
    all,
    text,
    button,
    click,
    svg,
    pointer,
    event,
    setProps: async (next: Record<string, unknown>) => {
      Object.assign(currentProps, next)
      await nextTick()
    },
    preferences,
    serialized: () => stored,
    doc: () => {
      const parsed = JSON.parse(stored) as DirectDocument
      return parsed.bodies.some(body => body.instance && !body.mesh)
        ? (JSON.parse(stringifyMeshJson(parseDirectDocument(stored))) as DirectDocument)
        : parsed
    },
    field: async (value: number) => {
      const input =
        all().find(n => n.tag === 'input' && n.props['onUpdate:modelValue'] && n.props.step === 0.5) ??
        all().find(n => n.tag === 'input' && n.props.type === 'number' && n.props['onUpdate:modelValue'])
      if (!input) throw Error('Missing field')
      input.props['onUpdate:modelValue'](value)
      await flushClearance()
    },
  }
}

function meshExportSeed(): DirectDocument {
  const sketch = {
    id: 'export-sketch',
    name: 'Export profile',
    closed: true,
    points: [
      [0, 0],
      [10, 0],
      [10, 10],
      [0, 10],
    ] as [number, number][],
  }
  return { version: 1, sketches: [], bodies: [{ ...extrudeDirectSketch(sketch, 10, 'export-body'), name: 'Cube' }] }
}

function cylinderSeed(): DirectDocument {
  const brep = createBrepCylinder(3, 5),
    built = tessellateNurbsBrep(brep, 2)
  return {
    version: 1,
    sketches: [],
    bodies: [
      {
        id: 'imported-cylinder',
        name: 'Imported cylinder',
        brep,
        mesh: { positions: built.positions, indices: built.indices },
      },
    ],
  }
}

it('edits physical material parameters without losing color or history, then restores the saved document', async () => {
  const ui = await mount()
  await vi.waitFor(() => expect(ui.all().some(n => n.tag === 'button' && n.props['aria-label'] === 'Cube')).toBe(true))
  await ui.click('Cube')
  await ui.click('Properties')
  const change = async (label: string, value: string) => {
    const input = ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === label)!
    expect(input).toBeDefined()
    // Material edits validate in the CAD worker and commit in order.
    input.props.onChange({ target: { value } })
    await flushClearance()
  }
  await change('Metallic', '1')
  await change('Roughness', '0.2')
  await change('Material color', '#b87333')
  expect(ui.doc().bodies[0].material).toEqual({ name: 'Custom', color: '#b87333', metallic: 1, roughness: 0.2 })
  await ui.click('↶')
  expect(ui.doc().bodies[0].material).toMatchObject({ color: '#7094ba', metallic: 1, roughness: 0.2 })
  await ui.click('↷')
  const saved = ui.serialized(),
    restored = await mount({}, saved)
  expect(restored.doc().bodies[0].material).toEqual({ name: 'Custom', color: '#b87333', metallic: 1, roughness: 0.2 })
})

it('puts a pattern on the selected body, keeps it when the color changes and lights the scene', async () => {
  const ui = await mount()
  await vi.waitFor(() => expect(ui.all().some(n => n.tag === 'button' && n.props['aria-label'] === 'Cube')).toBe(true))
  await ui.click('Cube')
  await ui.click('Properties')
  const control = (name: string) => ui.all().find(n => name in n.props)!
  const change = async (name: string, target: object) => {
    await vi.waitFor(() => expect(control(name)).toBeDefined())
    control(name).props.onChange({ target })
    await flushClearance()
  }
  await change('data-material-pattern', { value: 'carbon' })
  await change('data-material-turn', { valueAsNumber: 45 })
  ui.all()
    .find(n => n.props['aria-label'] === 'Material color')!
    .props.onChange({ target: { value: '#b87333' } })
  await flushClearance()
  expect(ui.doc().bodies[0].material).toEqual({
    name: 'Custom',
    color: '#b87333',
    texture: { pattern: 'carbon', sizeMm: 8, angleDeg: 45 },
  })
  await change('data-scene-environment', { value: 'outdoor-sky' })
  expect(ui.doc().environment).toBe('outdoor-sky')
  await change('data-scene-environment', { value: 'none' })
  expect('environment' in ui.doc()).toBe(false)
  await change('data-material-pattern', { value: '' })
  expect(ui.doc().bodies[0].material).toEqual({ name: 'Custom', color: '#b87333' })
})

it('queues worker-validated material commits in order and drops a commit overtaken by Undo', async () => {
  const ui = await mount()
  await vi.waitFor(() => expect(ui.all().some(n => n.tag === 'button' && n.props['aria-label'] === 'Cube')).toBe(true))
  await ui.click('Cube')
  await ui.click('Properties')
  const input = (label: string) => ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === label)!
  // Both edits are issued before either validation finishes; the second builds on the first.
  input('Metallic').props.onChange({ target: { value: '1' } })
  input('Roughness').props.onChange({ target: { value: '0.3' } })
  await flushClearance()
  expect(ui.doc().bodies[0].material).toMatchObject({ metallic: 1, roughness: 0.3 })
  const before = ui.serialized()
  // A delete whose validation is overtaken by Undo is discarded, not applied over the restored state.
  let release!: () => void
  previewWorkerRun.mockImplementationOnce(async (job: { kind: string; text: string }) => {
    const { parseDirectDocument } = await import('../src/app/directModeling')
    await new Promise<void>(resolve => {
      release = resolve
    })
    return parseDirectDocument(job.text)
  })
  await ui.click('Delete')
  await ui.click('↶')
  release()
  await flushClearance()
  expect(ui.doc().bodies).toHaveLength(1)
  expect(ui.serialized()).not.toBe(before)
})

it('imports a mesh through the Solid worker with Full manifold repair', async () => {
  const { importMeshFile } = await import('../src/exchange/meshImport')
  previewWorkerRun.mockImplementation((job, options) =>
    job.kind === 'meshImport' ? importMeshFile(job.fileName, job.input, job.options, options.onProgress) : undefined,
  )
  const ui = await mount(),
    before = ui.doc()
  const source = ['v 0 0 0', 'v 1 0 0', 'v 0 1 0', 'v 0 0 1', 'f 1 3 2', 'f 1 2 4', 'f 2 3 4'].join('\n'),
    bytes = new TextEncoder().encode(source)
  const input = ui.all().find(n => n.tag === 'input' && n.props.type === 'file' && n.props.accept?.includes('.stl'))!
  const mode = ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Import repair mode')!
  mode.props['onUpdate:modelValue']('full')
  const target = { files: [{ name: 'open.obj', arrayBuffer: async () => bytes.buffer }], value: 'open.obj' }
  await input.props.onChange({ target })
  await nextTick()
  expect(previewWorkerRun).toHaveBeenCalledWith(
    expect.objectContaining({
      kind: 'meshImport',
      fileName: 'open.obj',
      options: { weld: 1e-4, repair: 'full', unit: 'mm' },
    }),
    expect.objectContaining({ onProgress: expect.any(Function) }),
  )
  expect(target.value).toBe('')
  expect(ui.doc().bodies).toHaveLength(before.bodies.length + 1)
  expect(ui.doc().bodies.at(-1)?.name).toBe('open')
  expect(ui.doc().bodies.at(-1)?.mesh.indices).toHaveLength(12)
  expect(ui.all().some(n => n.props.role === 'alert')).toBe(false)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('shows mesh import phases and ignores completion after cancellation', async () => {
  let resolveImport: (value: unknown) => void, request: { job: MainSolidJob; options: MainSolidRunOptions } | undefined
  previewWorkerRun.mockImplementation((job, options) =>
    job.kind === 'meshImport'
      ? new Promise(resolve => {
          request = { job, options }
          resolveImport = resolve
        })
      : undefined,
  )
  const ui = await mount(),
    before = ui.doc()
  const input = ui.all().find(n => n.tag === 'input' && n.props.type === 'file' && n.props.accept?.includes('.stl'))!
  const bytes = new TextEncoder().encode('mesh')
  const importing = input.props.onChange({
    target: { files: [{ name: 'pending.obj', arrayBuffer: async () => bytes.buffer }], value: 'pending.obj' },
  })
  await flushClearance()
  expect(request).toBeDefined()
  request!.options.onProgress({ phase: 'repair', completed: 3, total: 5 })
  await nextTick()
  const status = ui.all().find(n => n.props['aria-label'] === 'history-restore')!
  expect(ui.text(status)).toContain('Repairing topology · 3/5')
  const progress = ui.all(status).find(n => n.tag === 'progress')!
  expect(progress.props.value).toBe(3)
  expect(progress.props.max).toBe(5)
  ui.all(status)
    .find(n => n.tag === 'button')!
    .props.onClick()
  request!.options.onProgress({ phase: 'verify', completed: 4, total: 5 })
  resolveImport({})
  await importing
  await nextTick()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['aria-label'] === 'history-restore')).toBe(false)
  expect(ui.all().some(n => n.props.role === 'alert')).toBe(false)
})

it('exports the selected Solid body through the worker', async () => {
  previewWorkerRun.mockImplementation((job, options) =>
    job.kind === 'meshExport'
      ? Promise.resolve().then(() => {
          options.onProgress({ phase: 'inspect', completed: 0, total: 2 })
          options.onProgress({ phase: 'export', completed: 1, total: 2 })
          return { data: new Uint8Array([1]), mimeType: 'model/stl', extension: 'stl' }
        })
      : undefined,
  )
  const ui = await mount({ initialDocument: meshExportSeed() })
  await vi.waitFor(() => expect(ui.all().some(n => n.tag === 'button' && n.props['aria-label'] === 'Cube')).toBe(true))
  await ui.click('Cube')
  await ui.click('Download')
  expect(previewWorkerRun).toHaveBeenCalledWith(
    expect.objectContaining({ kind: 'meshExport', target: 'stl_binary', options: { unit: 'mm' } }),
    expect.objectContaining({ onProgress: expect.any(Function) }),
  )
  expect(downloadArtifactBytes).toHaveBeenCalledWith(expect.any(Uint8Array), expect.any(String), 'Cube.stl')
  expect(ui.all().some(n => n.props['aria-label'] === 'history-restore')).toBe(false)
  expect(ui.all().some(n => n.props.role === 'alert')).toBe(false)
})

it('shows Solid export progress and ignores a late result after cancellation', async () => {
  let resolveExport: (value: unknown) => void, request: { job: MainSolidJob; options: MainSolidRunOptions } | undefined
  previewWorkerRun.mockImplementation((job, options) =>
    job.kind === 'meshExport'
      ? new Promise(resolve => {
          request = { job, options }
          resolveExport = resolve
        })
      : undefined,
  )
  const ui = await mount({ initialDocument: meshExportSeed() })
  await vi.waitFor(() => expect(ui.all().some(n => n.tag === 'button' && n.props['aria-label'] === 'Cube')).toBe(true))
  await ui.click('Cube')
  const exporting = ui.button('Download').props.onClick()
  await flushClearance()
  expect(request).toBeDefined()
  request!.options.onProgress({ phase: 'inspect', completed: 0, total: 2 })
  await nextTick()
  const status = ui.all().find(n => n.props['aria-label'] === 'history-restore')!
  expect(ui.text(status)).toContain('Inspecting mesh · 0/2')
  const progress = ui.all(status).find(n => n.tag === 'progress')!
  expect(progress.props['aria-label']).toBe('Mesh export progress')
  expect(progress.props.value).toBe(0)
  expect(progress.props.max).toBe(2)
  expect(ui.button('Download').props.disabled).toBe(true)
  expect(ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Body export format')!.props.disabled).toBe(
    true,
  )
  ui.all(status)
    .find(n => n.tag === 'button')!
    .props.onClick()
  request!.options.onProgress({ phase: 'export', completed: 1, total: 2 })
  resolveExport({ data: new Uint8Array([1]), mimeType: 'model/stl', extension: 'stl' })
  await exporting
  await nextTick()
  expect(downloadArtifactBytes).not.toHaveBeenCalled()
  expect(ui.all().some(n => n.props['aria-label'] === 'history-restore')).toBe(false)
  expect(ui.all().some(n => n.props.role === 'alert')).toBe(false)
})

it('does not add a late imported mesh after the Solid document changes', async () => {
  let resolveImport: (value: unknown) => void, started!: () => void
  const running = new Promise<void>(resolve => {
    started = resolve
  })
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'meshImport'
      ? new Promise(resolve => {
          resolveImport = resolve
          started()
        })
      : undefined,
  )
  const ui = await mount()
  const input = ui.all().find(n => n.tag === 'input' && n.props.type === 'file' && n.props.accept?.includes('.stl'))!
  const bytes = new TextEncoder().encode('mesh')
  const importing = input.props.onChange({
    target: { files: [{ name: 'late.obj', arrayBuffer: async () => bytes.buffer }], value: 'late.obj' },
  })
  await running
  await ui.click('Box')
  const edited = ui.doc()
  resolveImport({})
  await importing
  await nextTick()
  expect(ui.doc()).toEqual(edited)
  expect(ui.all().some(n => n.props.role === 'alert')).toBe(false)
})

it('imports STEP through the Solid file input and keeps Undo independent of the saved original', async () => {
  const ui = await mount(),
    before = ui.doc()
  vi.stubGlobal('indexedDB', new IDBFactory())
  const text = readFileSync(resolve('tests/fixtures/step-v6/self-authored-ap242-assembly.step'), 'utf8')
  const input = ui
    .all()
    .find(n => n.tag === 'input' && n.props['data-testid'] === 'solid-step-input' && n.props.accept === '.step,.stp')!
  const target = { files: [{ size: Buffer.byteLength(text), text: async () => text }], value: 'assembly.step' }
  await input.props.onChange({ target })
  await nextTick()
  expect(target.value).toBe('')
  expect(ui.doc().bodies).toHaveLength(before.bodies.length + 1)
  expect(ui.doc().bodies[0]).toEqual(before.bodies[0])
  expect(ui.all().some(n => n.props.role === 'alert')).toBe(false)
  expect((await stepStore.loadProjectStepModel())?.document?.occurrenceIdentities).toHaveLength(3)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  expect((await stepStore.loadProjectStepModel())?.document?.occurrenceIdentities).toHaveLength(3)
})

it('does not overwrite scene edits made while a STEP original is being saved', async () => {
  const ui = await mount()
  let started!: () => void, finish!: () => void
  const saving = new Promise<void>(resolve => {
    started = resolve
  })
  const pending = new Promise<void>(resolve => {
    finish = resolve
  })
  const save = vi.spyOn(stepStore, 'saveProjectStepModel').mockImplementation(() => {
    started()
    return pending
  })
  try {
    const text = readFileSync(resolve('tests/fixtures/step-v6/self-authored-ap242-assembly.step'), 'utf8')
    const input = ui
      .all()
      .find(n => n.tag === 'input' && n.props['data-testid'] === 'solid-step-input' && n.props.accept === '.step,.stp')!
    const importing = input.props.onChange({
      target: { files: [{ size: Buffer.byteLength(text), text: async () => text }], value: '' },
    })
    await saving
    await ui.click('Box')
    const edited = ui.doc()
    finish()
    await importing
    await nextTick()
    expect(ui.doc()).toEqual(edited)
    expect(ui.all().some(n => n.props.role === 'alert' && ui.text(n).includes('scene changed'))).toBe(true)
  } finally {
    finish()
    save.mockRestore()
  }
})

it('refuses oversized and malformed STEP files without changing the scene or leaving import busy', async () => {
  const ui = await mount(),
    before = ui.doc()
  const input = ui
    .all()
    .find(n => n.tag === 'input' && n.props['data-testid'] === 'solid-step-input' && n.props.accept === '.step,.stp')!
  const read = vi.fn(async () => 'not STEP')
  const target = { files: [{ size: 16 * 1024 * 1024 + 1, text: read }], value: 'large.step' }
  await input.props.onChange({ target })
  await nextTick()
  expect(read).not.toHaveBeenCalled()
  expect(target.value).toBe('')
  expect(ui.doc()).toEqual(before)
  target.files[0]!.size = 8
  await input.props.onChange({ target })
  await nextTick()
  expect(read).toHaveBeenCalledOnce()
  expect(ui.doc()).toEqual(before)
  expect(ui.button('Import STEP').props.disabled).toBe(false)
})

it('changes retained B-rep display detail and restores the previous mesh with Undo', async () => {
  const seed = cylinderSeed(),
    before = JSON.parse(stringifyMeshJson(seed.bodies[0]))
  const ui = await mount({ seedDocument: seed })
  await ui.click('Imported cylinder')
  await ui.click('B-rep detail')
  const field = ui.all().find(n => n.tag === 'input' && n.parent && ui.text(n.parent).startsWith('B-rep detail'))!
  field.props['onUpdate:modelValue'](8)
  await nextTick()
  await ui.click('Retessellate')
  expect(ui.doc().bodies[0].mesh.indices.length).toBeGreaterThan(before.mesh.indices.length)
  expect(ui.doc().bodies[0].brep).toEqual(before.brep)
  expect(ui.button('↶').props.disabled).toBe(false)
  await ui.click('↶')
  expect(ui.doc().bodies[0]).toEqual(before)
  expect(JSON.parse(stringifyMeshJson(seed.bodies[0]))).toEqual(before)
})

it('applies a seed already present at mount and preserves Undo across reopening', async () => {
  const seed = cylinderSeed(),
    ui = await mount({ seedDocument: seed })
  expect(ui.doc().bodies.map(body => body.id)).toEqual(['imported-cylinder'])
  expect(ui.doc().bodies[0].brep).toEqual(seed.bodies[0].brep)
  expect(ui.button('↶').props.disabled).toBe(false)
  await ui.click('↶')
  expect(ui.doc().bodies.map(body => body.id)).toEqual(['b'])
  expect(ui.doc().sketches.map(sketch => sketch.id)).toEqual(['s', 'circle', 'line', 'boundary'])
  const undone = ui.doc()
  await ui.setProps({ open: false })
  await ui.setProps({ open: true })
  expect(ui.doc()).toEqual(undone)
})

it('C1 applies a seed with one parse (commitParsed, no synchronous commit) and keeps Undo', async () => {
  const { DirectHistory } = await import('../src/app/directModeling')
  const commit = vi.spyOn(DirectHistory.prototype, 'commit'),
    parsed = vi.spyOn(DirectHistory.prototype, 'commitParsed')
  try {
    const seed = cylinderSeed(),
      ui = await mount({ seedDocument: seed })
    expect(parsed).toHaveBeenCalledTimes(1)
    expect(commit).not.toHaveBeenCalled()
    expect(ui.doc().bodies.map(body => body.id)).toEqual(['imported-cylinder'])
    expect(ui.doc().bodies[0].brep).toEqual(seed.bodies[0].brep)
    await ui.click('↶')
    expect(ui.doc().bodies.map(body => body.id)).toEqual(['b'])
  } finally {
    commit.mockRestore()
    parsed.mockRestore()
  }
})

it('defers a closed workspace seed until opening and does not replay it over later edits', async () => {
  const ui = await mount({ open: false, seedDocument: cylinderSeed() })
  expect(ui.doc().bodies.map(body => body.id)).toEqual(['b'])
  await ui.setProps({ open: true })
  expect(ui.doc().bodies.map(body => body.id)).toEqual(['imported-cylinder'])
  await ui.click('Box')
  const edited = ui.doc()
  expect(edited.bodies).toHaveLength(2)
  await ui.setProps({ open: false })
  await ui.setProps({ open: true })
  expect(ui.doc()).toEqual(edited)
  await ui.setProps({ open: false, seedDocument: { version: 1, sketches: [], bodies: [] } })
  expect(ui.doc()).toEqual(edited)
  await ui.setProps({ open: true })
  expect(ui.doc().bodies).toEqual([])
  await ui.click('↶')
  expect(ui.doc()).toEqual(edited)
})
it('binds face selection, Push/Pull preview, confirm and undo to the document', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Faces')
  const polygon = ui.all(ui.svg()).find(n => n.tag === 'polygon')!
  await ui.pointer(polygon)
  await ui.click('Push / Pull')
  expect(ui.doc().bodies[0].mesh).toBeDefined()
  await ui.click('Apply · Enter')
  expect(inspectPolygonMesh(ui.doc().bodies[0].mesh).signedVolumeMm3).toBeCloseTo(1200)
  await ui.click('↶')
  expect(inspectPolygonMesh(ui.doc().bodies[0].mesh).signedVolumeMm3).toBeCloseTo(1000)
})
const c15HighlightedTriangles = (ui: Awaited<ReturnType<typeof mount>>) =>
  [
    ...new Set(
      ui
        .all(ui.svg())
        .filter(n => n.tag === 'polygon' && String(n.props.style?.color).startsWith('hsl(40 '))
        .map(n => Number(n.props['data-triangle'])),
    ),
  ].sort((x, y) => x - y)
it('C15 restores the picked face on Undo and drops it on Redo once that face no longer exists', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Faces')
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polygon')!)
  await flushClearance()
  const faces = solidTopology(ui.doc().bodies[0].mesh).faces,
    picked = c15HighlightedTriangles(ui)
  const face = faces.find(f => [...f.triangles].sort((x, y) => x - y).join() === picked.join())!
  expect(face).toBeDefined()
  await ui.click('Push / Pull')
  await ui.click('Apply · Enter')
  await flushClearance()
  // The pushed face moved: its old identity is gone, so nothing (and no other face) is selected.
  expect(c15HighlightedTriangles(ui)).toEqual([])
  await ui.click('↶')
  await flushClearance()
  const restored = solidTopology(ui.doc().bodies[0].mesh).faces.find(
    f => [...f.triangles].sort((x, y) => x - y).join() === c15HighlightedTriangles(ui).join(),
  )!
  expect(restored.center).toEqual(face.center)
  expect(restored.normal).toEqual(face.normal)
  await ui.click('↷')
  await flushClearance()
  expect(c15HighlightedTriangles(ui)).toEqual([])
})
it('C15 keeps a picked B-rep edge by its topology id across an unrelated edit, Undo and Redo', async () => {
  const ui = await mount()
  await ui.click('Box')
  await ui.click('Properties')
  const body = ui.doc().bodies.at(-1)!,
    brep = body.brep!,
    id = brep.topologyIds!.edges[3]
  await ui.click('Edges')
  await flushClearance()
  const edge = () => ui.all(ui.svg()).find(n => n.props['data-topology-edge'] === id)!
  await ui.pointer(edge())
  await flushClearance()
  expect(edge().props['aria-pressed']).toBe(true)
  ui.all()
    .find(n => n.tag === 'input' && n.props['aria-label'] === 'Opacity')!
    .props.onChange({ target: { value: '0.35' } })
  await flushClearance()
  expect(ui.doc().bodies.at(-1)!.brep).toBeDefined()
  expect(edge().props['aria-pressed']).toBe(true)
  const pressed = () =>
    ui
      .all(ui.svg())
      .filter(n => n.props['data-topology-edge'] && n.props['aria-pressed'])
      .map(n => n.props['data-topology-edge'])
  expect(pressed()).toEqual([id])
  await ui.click('↶')
  await flushClearance()
  expect(pressed()).toEqual([id])
  await ui.click('↷')
  await flushClearance()
  expect(pressed()).toEqual([id])
})
it('C15 drops a remembered face selection when Undo restores a state without that body', async () => {
  const ui = await mount()
  await ui.click('Box')
  const count = ui.doc().bodies.length
  await ui.click('Box')
  await ui.click('Faces')
  expect(ui.doc().bodies).toHaveLength(count + 1)
  const second = ui.doc().bodies.at(-1)!.id
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polygon' && n.props['data-body'] === second)!)
  await flushClearance()
  expect(c15HighlightedTriangles(ui).length).toBeGreaterThan(0)
  await ui.click('↶')
  await flushClearance()
  expect(ui.doc().bodies.map(b => b.id)).not.toContain(second)
  expect(c15HighlightedTriangles(ui)).toEqual([])
})

it('removes a fully subtracted B-rep body and restores it with Undo', async () => {
  const brep = createBrepCylinder(3, 5),
    built = tessellateNurbsBrep(brep, 4)
  const body = (id: string) => ({
    id,
    name: id,
    brep: structuredClone(brep),
    mesh: { positions: built.positions, indices: built.indices },
  })
  const ui = await mount({ initialDocument: { version: 1, sketches: [], bodies: [body('Stock'), body('Cutter')] } })
  // The command opens the guided panel with A and B prefilled from the selection; OK runs it.
  await ui.click('Stock')
  await ui.click('Cutter', true)
  await ui.click('B-rep A − B')
  await ui.click('Apply · Enter')
  expect(ui.doc().bodies).toEqual([])
  await ui.click('↶')
  expect(ui.doc().bodies.map(b => b.id)).toEqual(['Stock', 'Cutter'])
})
it('reports the worker tolerance for a subtraction and clears it after an exact result', async () => {
  // Exercise the UI transaction at the worker boundary. The actual off-axis
  // cylinder/sphere candidate and fitted-edge tolerance are audited by Rust's
  // tolerant_ssi::short_cylinder_with_a_wall_sphere_as_in_the_solid_workspace.
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'boolean' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const body = (id: string) => {
    const brep = createBrepBox([0, 0, 0], [3, 3, 5]),
      built = tessellateNurbsBrep(brep, 1)
    return { id, name: id, brep, mesh: { positions: built.positions, indices: built.indices } }
  }
  const initialDocument = { version: 1 as const, sketches: [], bodies: [body('Stock'), body('Cutter')] }
  const ui = await mount({ initialDocument }, stringifyMeshJson(initialDocument))
  const subtract = async () => {
    await ui.click('Stock')
    await ui.click('Cutter', true)
    await ui.click('B-rep A − B')
    await ui.click('Apply · Enter')
  }
  await subtract()
  expect(requests).toHaveLength(1)
  expect(requests[0].job.options).toMatchObject({ operation: 'difference', a: ['Stock'], b: ['Cutter'] })
  expect(ui.doc().bodies).toHaveLength(2)
  const toleranceMm = 0.002
  const { toleranceContext: _context, ...legacyBrep } = initialDocument.bodies[0]
    .brep as (typeof initialDocument.bodies)[0]['brep'] & { toleranceContext?: unknown }
  const resultBody = { ...body('Stock'), brep: { ...legacyBrep, toleranceMm } }
  requests[0].resolve({
    document: { version: 1, sketches: [], bodies: [resultBody] },
    resultId: 'Stock',
    exact: true,
    toleranceMm,
  })
  await flushClearance()
  expect(ui.doc().bodies, ui.text(ui.all()[0])).toHaveLength(1)
  expect(ui.doc().bodies[0].brep!.toleranceMm).toBe(toleranceMm)
  expect(ui.text(ui.all()[0])).toContain('traced numerically within')
  expect(ui.text(ui.all()[0])).toContain(String(toleranceMm))
  await ui.click('↶')
  expect(ui.doc().bodies.map(b => b.id)).toEqual(['Stock', 'Cutter'])
  await subtract()
  expect(requests).toHaveLength(2)
  requests[1].resolve({
    document: { version: 1, sketches: [], bodies: [body('Stock')] },
    resultId: 'Stock',
    exact: true,
    toleranceMm: 0,
  })
  await flushClearance()
  expect(ui.doc().bodies).toHaveLength(1)
  expect(ui.doc().bodies[0].brep!.toleranceMm).toBeLessThan(1e-6)
  expect(ui.text(ui.all()[0])).not.toContain('traced numerically')
})
it('binds an edge selection to chamfer and creates a shell with the selected opening', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Edges')
  const edge = ui.all(ui.svg()).find(n => n.tag === 'polyline' && n.props.onPointerdown)!
  await ui.pointer(edge)
  await ui.click('Chamfer 3D')
  await ui.click('Apply · Enter')
  expect(inspectPolygonMesh(ui.doc().bodies[0].mesh).signedVolumeMm3).toBeCloseTo(980)
  await ui.click('↶')
  await ui.click('Faces')
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polygon')!)
  await ui.click('Shell')
  await ui.click('Apply · Enter')
  expect(inspectPolygonMesh(ui.doc().bodies[0].mesh).signedVolumeMm3).toBeCloseTo(1000 - 6 * 6 * 8)
})
it('fillets two edges of a united body and refuses them in a mode for one corner', async () => {
  const ui = await mount()
  await ui.click('Box')
  await ui.click('Box')
  const objectBoxes = ui.all().filter(n => n.tag === 'button' && ui.text(n).startsWith('Box · 3D'))
  objectBoxes[0].props.onClick({ shiftKey: false })
  await nextTick()
  objectBoxes[1].props.onClick({ shiftKey: true })
  await nextTick()
  await ui.click('B-rep Union')
  expect(ui.doc().bodies.filter(b => b.brep)).toHaveLength(1)
  const before = ui.doc()
  await ui.click('Edges')
  const edges = ui.all(ui.svg()).filter(n => n.tag === 'polyline' && n.props.onPointerdown),
    edge = edges[0],
    ends = new Set(String(edge.props.points).split(' '))
  await ui.pointer(edge)
  const connected = edges.slice(1).find(item =>
    String(item.props.points)
      .split(' ')
      .some(point => ends.has(point)),
  )!
  connected.props.onPointerdown({ ...ui.event(connected), shiftKey: true })
  await nextTick()
  await ui.click('Fillet 3D')
  const mode = () => ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Fillet type')!
  mode().props['onUpdate:modelValue']('corner')
  await flushClearance()
  await ui.click('Apply · Enter')
  expect(ui.text(ui.all()[0])).toContain('The feature is unproven for this geometry')
  expect(ui.text(ui.all()[0])).toContain('select suitable edges')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(ui.doc()).toEqual(before)
  mode().props['onUpdate:modelValue']('constant')
  await flushClearance()
  await ui.click('Apply · Enter')
  const faces = (doc: typeof before) => doc.bodies.find(b => b.brep)!.brep!.faces.length
  expect(faces(ui.doc())).toBe(faces(before) + 2)
  await ui.click('↶')
  expect(ui.doc().bodies).toEqual(before.bodies)
})
it('previews, applies and undoes a qualified exact fillet from an edge pick', async () => {
  const ui = await mount()
  await ui.click('Box')
  const before = ui.doc()
  await ui.click('Edges')
  const edge = ui.all(ui.svg()).find(n => n.tag === 'polyline' && n.props.onPointerdown)!
  await ui.pointer(edge)
  await ui.click('Fillet 3D')
  expect(ui.button('Apply · Enter').props.disabled).toBe(false)
  expect(ui.doc()).toEqual(before)
  await ui.click('Apply · Enter')
  const body = ui.doc().bodies.at(-1)!
  expect(body.brep).toBeDefined()
  expect(analyzeNurbsBrep(body.brep!).signedVolumeMm3).toBeCloseTo(8000 - (1 - Math.PI / 4) * 80, 5)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc().bodies.at(-1)!.brep).toEqual(body.brep)
})

it.each([1, 2])(
  'lets navigation button %i over an edge reach the canvas without changing selection or geometry',
  async button => {
    const ui = await mount()
    await ui.click('Box')
    await ui.click('Edges')
    const before = ui.doc(),
      svg = ui.svg(),
      edge = ui.all(svg).find(n => n.props['data-topology-edge'])!
    const stopPropagation = vi.fn(),
      event = { ...ui.event(edge), button, stopPropagation }
    edge.props.onPointerdown(event)
    await nextTick()
    expect(stopPropagation).not.toHaveBeenCalled()
    expect(edge.props['aria-pressed']).toBe(false)
    // This renderer does not bubble DOM events. Deliver the unconsumed event
    // to its SVG parent, then exercise the actual camera gesture.
    const initialPoints = edge.props.points,
      initialView = svg.props.viewBox
    svg.props.onPointerdown({ ...event, currentTarget: svg })
    await flushClearance()
    svg.props.onPointermove({ ...ui.event(svg, 30, 15), button })
    await flushClearance()
    if (button === 2) expect(edge.props.points).not.toEqual(initialPoints)
    else expect(svg.props.viewBox).not.toEqual(initialView)
    svg.props.onPointerup({ ...ui.event(svg, 30, 15), button })
    await flushClearance()
    expect(ui.doc()).toEqual(before)
    edge.props.onPointerdown({ ...ui.event(edge), stopPropagation })
    await nextTick()
    expect(stopPropagation).toHaveBeenCalledOnce()
    expect(edge.props['aria-pressed']).toBe(true)
  },
)

it('locates an oversized fillet and recovers after reducing its radius', async () => {
  const ui = await mount()
  await ui.click('Box')
  const before = ui.doc(),
    body = before.bodies.at(-1)!,
    brep = body.brep!
  const index = brep.edges.findIndex(edge => {
    const [a, b] = edge.vertices.map(v => brep.vertices[v].point)
    return a[0] === b[0] && a[1] === b[1]
  })
  await ui.click('Edges')
  await ui.pointer(ui.all(ui.svg()).find(n => n.props['data-topology-edge'] === brep.topologyIds!.edges[index])!)
  await ui.click('Fillet 3D')
  quantityField(ui, 'Radius / size, mm').props['onUpdate:modelValue']('30')
  await flushClearance()
  const text = ui.text(ui.all()[0])
  expect(text).toContain(body.name + ' · edges ')
  expect(text).toContain('Reduce the radius or chamfer size')
  const keys = () => ui.all().find(n => String(n.props.class ?? '').includes('command-keys'))!
  expect(ui.text(keys())).not.toContain('Enter')
  expect(ui.text(keys())).toContain('Esc')
  expect(
    ui.all(ui.svg()).find(n => n.props['data-topology-edge'] === brep.topologyIds!.edges[index])!.props.stroke,
  ).toBe('#f87171')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(ui.doc()).toEqual(before)
  quantityField(ui, 'Radius / size, mm').props['onUpdate:modelValue']('1')
  await flushClearance()
  expect(ui.button('Apply · Enter').props.disabled).toBe(false)
  expect(ui.text(ui.all()[0])).not.toContain('The feature does not fit')
  expect(ui.text(keys())).toContain('Enter')
  expect(
    ui.all(ui.svg()).find(n => n.props['data-topology-edge'] === brep.topologyIds!.edges[index])!.props.stroke,
  ).toBe('#ffc977')
  await ui.click('Apply · Enter')
  expect(ui.doc().bodies.at(-1)!.brep).not.toEqual(brep)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})
it('authors a full sketch revolve as an explicitly faceted B-rep', async () => {
  const ui = await mount()
  await ui.click('Profile')
  await ui.click('Revolve')
  await vi.waitFor(() => expect(ui.button('Apply · Enter').props.disabled).toBe(false), { timeout: 3000 })
  await ui.click('Apply · Enter')
  const body = ui.doc().bodies.at(-1)!
  expect(body.name).toMatch(/faceted B-rep/)
  expect(body.brep).toBeDefined()
  expect(body.brep?.faces.length).toBeGreaterThan(6)
  expect(inspectPolygonMesh(body.mesh).closed).toBe(true)
})
it.each(['x', 'y'])(
  'keeps exact partial revolve outward oriented around %s and refuses implicit mesh combination',
  async axis => {
    const ui = await mount()
    await ui.click('Profile')
    await ui.click('Revolve')
    const set = async (label: string, value: unknown) => {
      const field = ui
        .all()
        .find(
          n =>
            ['input', 'select'].includes(n.tag) &&
            n.parent &&
            ui.text(n.parent.tag === 'span' ? n.parent.parent! : n.parent).startsWith(label) &&
            n.props['onUpdate:modelValue'],
        )!
      field.props['onUpdate:modelValue'](value)
      await nextTick()
    }
    await set('Sketch axis', axis)
    await set('Axis offset, mm', -5)
    await set('Revolve surfaces', 'exact')
    await set('Angle, °', 180)
    await ui.click('Add')
    await vi.waitFor(
      () =>
        expect(ui.text(ui.all()[0])).toContain('Exact B-rep revolve combination requires an authored B-rep target.'),
      { timeout: 3000 },
    )
    await ui.click('Apply · Enter')
    expect(ui.doc().bodies).toHaveLength(1)
    await ui.click('New')
    await vi.waitFor(() => expect(ui.button('Apply · Enter').props.disabled).toBe(false), { timeout: 3000 })
    await ui.click('Apply · Enter')
    const body = ui.doc().bodies.at(-1)!
    expect(body.name).toMatch(/exact B-rep/)
    expect(body.brep?.faces).toHaveLength(10)
    const report = inspectPolygonMesh(body.mesh)
    expect(report.closed).toBe(true)
    expect(report.signedVolumeMm3).toBeGreaterThan(3000)
  },
)
it('binds splitting and Shift selection to shared transforms', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Split')
  await ui.click('Apply · Enter')
  expect(ui.doc().bodies).toHaveLength(2)
  const names = ui.doc().bodies.map(b => b.name)
  await ui.click(names[0])
  await ui.click(names[1], true)
  await ui.click('Transform selection')
  await ui.click('Cancel · Esc')
  expect(ui.doc().bodies).toHaveLength(2)
  await ui.click('Duplicate · ⌘/Ctrl D')
  expect(ui.doc().bodies).toHaveLength(4)
})
it('binds analytic radius editing and offset without baking the curve', async () => {
  const ui = await mount()
  await ui.click('Circle')
  await ui.click('Curve parameters')
  const inputs = ui.all().filter(n => n.tag === 'input' && n.props['onUpdate:modelValue'])
  const radius = inputs.find(
    n => n.parent && ui.text(n.parent.tag === 'span' ? n.parent.parent! : n.parent).startsWith('Radius / size, mm'),
  )!
  radius.props['onUpdate:modelValue'](5)
  await flushClearance()
  await ui.click('Apply · Enter')
  expect(ui.doc().sketches.find(s => s.id === 'circle')?.analytic?.radius).toBe(5)
  await ui.click('Offset')
  await ui.click('Apply · Enter')
  expect(ui.doc().sketches.find(s => s.id === 'circle')?.analytic?.radius).toBe(7)
  await ui.click('↶')
  expect(ui.doc().sketches.find(s => s.id === 'circle')?.analytic?.radius).toBe(5)
})
it('binds extend and trim to the selected 2D edge', async () => {
  const ui = await mount()
  await ui.click('Line')
  await ui.click('Extend')
  await ui.click('Apply · Enter')
  expect(
    ui
      .doc()
      .sketches.find(s => s.id === 'line')
      ?.points.at(-1),
  ).toEqual([5, -5])
  await ui.click('Trim')
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!,
    path = ui.all(svg).find(n => n.tag === 'path' && n.props.d === 'M 0,5 L 5,5')!
  await ui.pointer(path, 2, 5)
  await flushClearance()
  expect(ui.doc().sketches.some(s => s.id === 'line')).toBe(false)
  await ui.click('↶')
  expect(
    ui
      .doc()
      .sketches.find(s => s.id === 'line')
      ?.points.at(-1),
  ).toEqual([5, -5])
})
it('creates a sketch on the selected face and preserves its plane through extrusion', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Faces')
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polygon')!)
  await ui.click('Sketch on face')
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  svg.props.onPointerdown({ ...ui.event(svg, 1, -1), altKey: true })
  svg.props.onPointermove({ ...ui.event(svg, 3, -3), altKey: true })
  svg.props.onPointerup({ ...ui.event(svg, 3, -3), altKey: true })
  await flushClearance()
  const sketch = ui.doc().sketches.at(-1)!
  expect(sketch.plane).toBeDefined()
  expect(sketch.points).toHaveLength(4)
  await ui.click('Extrude · E')
  await ui.click('New')
  await new Promise(resolve => setTimeout(resolve, 80))
  await nextTick()
  await ui.click('Apply · Enter')
  expect(ui.doc().bodies).toHaveLength(2)
  expect(inspectPolygonMesh(ui.doc().bodies[1].mesh).signedVolumeMm3).toBeCloseTo(40)
})
it('commits a gizmo drag once and undoes it', async () => {
  const ui = await mount()
  await ui.click('Cube')
  const svg = ui.svg(),
    gizmo = ui.all(svg).find(n => n.tag === 'g' && n.props.onPointerdown && n.children.some(c => c.tag === 'line'))!
  const before = ui.doc()
  await ui.pointer(gizmo, 0, 0)
  svg.props.onPointermove({ ...ui.event(svg, 20, 0), altKey: true })
  svg.props.onPointerup({ ...ui.event(svg, 20, 0), altKey: true })
  await flushClearance()
  expect(ui.doc().bodies[0].mesh.positions).not.toEqual(before.bodies[0].mesh.positions)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})
it('drags a body itself, previewing in place and committing the exact move once', async () => {
  const ui = await mount()
  await ui.click('Cube')
  const svg = ui.svg()
  // In 3D a plain drag orbits the camera; moving a body is its own mode.
  await ui.click('Move · G')
  const before = ui.doc(),
    face = ui.all(svg).find(n => n.tag === 'polygon' && n.props.onPointerdown)!
  await ui.pointer(face, 0, 0)
  svg.props.onPointermove(ui.event(svg, 30, 0))
  await flushClearance()
  // The preview must not have been committed yet: the kernel runs once, on release.
  expect(ui.doc().bodies[0].mesh.positions).toEqual(before.bodies[0].mesh.positions)
  svg.props.onPointerup(ui.event(svg, 30, 0))
  await flushClearance()
  const moved = ui.doc().bodies[0]
  expect(moved.mesh.positions).not.toEqual(before.bodies[0].mesh.positions)
  // The exact translation keeps the body's B-rep rather than dropping it to a mesh.
  expect(Boolean(moved.brep)).toBe(Boolean(before.bodies[0].brep))
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})
it('keeps gizmo labels and the canvas out of native text drag', async () => {
  // A press on an axis label used to start a native text drag: macOS showed the copy badge
  // and a ghost of the label while the gizmo gesture underneath was cancelled.
  const ui = await mount()
  await ui.click('Cube')
  const svg = ui.svg()
  expect(svg.props.draggable).toBe('false')
  expect(typeof svg.props.onDragstart).toBe('function')
  expect(typeof svg.props.onSelectstart).toBe('function')
  // Axis labels live in the gizmo groups next to the axis line; every one must be inert.
  const gizmoGroups = ui.all(svg).filter(n => n.tag === 'g' && n.children?.some((c: Node) => c.tag === 'line'))
  expect(gizmoGroups.length).toBeGreaterThan(0)
  const labels = gizmoGroups.flatMap(g => ui.all(g).filter(n => n.tag === 'text'))
  expect(labels.length).toBe(gizmoGroups.length)
  for (const label of labels) expect(label.props['pointer-events']).toBe('none')
})
it('box-selects multiple sketches and deletes the selection atomically', async () => {
  const ui = await mount(),
    svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  await ui.click('Box select')
  await ui.pointer(svg, -1, -11)
  svg.props.onPointermove(ui.event(svg, 11, 11))
  svg.props.onPointerup(ui.event(svg, 11, 11))
  await flushClearance()
  await ui.click('Delete')
  expect(ui.doc().sketches.map(s => s.name)).toEqual(['Circle'])
  await ui.click('↶')
  expect(ui.doc().sketches).toHaveLength(4)
})

it('creates closed primitives with undo in the embedded main scene editor', async () => {
  const emitted: string[] = []
  const ui = await mount({
    embedded: true,
    initialDocument: { version: 1, sketches: [], bodies: [] },
    onAppend: (source: string) => emitted.push(source),
  })
  for (const name of ['Box', 'Wedge', 'Cylinder', 'Cone', 'Sphere']) {
    await ui.click(name)
    const body = ui.doc().bodies.at(-1)!,
      report = inspectPolygonMesh(body.mesh)
    expect(report.closed).toBe(true)
    expect(report.signedVolumeMm3).toBeGreaterThan(0)
  }
  expect(ui.doc().bodies).toHaveLength(5)
  expect(ui.doc().bodies.find(body => body.name.startsWith('Wedge'))?.brep?.faces).toHaveLength(5)
  expect(ui.doc().bodies.find(body => body.name.startsWith('Cylinder'))?.brep?.faces).toHaveLength(6)
  expect(ui.doc().bodies.find(body => body.name.startsWith('Sphere'))?.brep?.faces).toHaveLength(8)
  await ui.click('↶')
  expect(ui.doc().bodies).toHaveLength(4)
  await ui.click('Apply to code')
  expect(emitted).toHaveLength(1)
  expect(emitted[0].match(/polyhedron\(/g)).toHaveLength(4)
})
it('opens native NURBS CV tools without baking a body', async () => {
  const ui = await mount()
  await ui.click('+ NURBS surface')
  expect(ui.doc().surfaces).toHaveLength(1)
  expect(ui.doc().bodies).toHaveLength(1)
  expect(ui.button('Apply CV')).toBeDefined()
  expect(ui.button('Bake surface to mesh body')).toBeDefined()
})
it('drags a native NURBS CV in the 3D viewport and commits one undo step', async () => {
  const ui = await mount()
  await ui.click('+ NURBS surface')
  const before = ui.doc().surfaces![0].surface.controlPoints[0][0].slice()
  const svg = ui.svg(),
    cv = ui.all(svg).find(n => n.tag === 'circle' && n.props.onPointerdown)!
  await ui.pointer(cv, 0, 0)
  svg.props.onPointermove(ui.event(svg, 10, 5))
  svg.props.onPointerup(ui.event(svg, 10, 5))
  await flushClearance()
  expect(ui.doc().surfaces![0].surface.controlPoints[0][0]).not.toEqual(before)
  await ui.click('↶')
  expect(ui.doc().surfaces![0].surface.controlPoints[0][0]).toEqual(before)
})

it('creates rational tube/frustum solids and retains the faceted cylinder option', async () => {
  const ui = await mount({ initialDocument: { version: 1, sketches: [], bodies: [] } })
  for (const name of ['Tube', 'Frustum']) {
    await ui.click(name)
    const body = ui.doc().bodies.at(-1)!
    expect(body.brep?.faces.some(face => face.surface.degreeU === 2)).toBe(true)
    expect(inspectPolygonMesh(body.mesh).closed).toBe(true)
  }
  expect(ui.doc().bodies[0].brep!.faces.filter(face => face.holes.length)).toHaveLength(2)
  const selector = ui
    .all()
    .find(
      n =>
        n.tag === 'select' &&
        n.options.some(o => o.props.value === 'faceted') &&
        n.options.some(o => ui.text(o) === 'Exact surfaces'),
    )!
  selector.props['onUpdate:modelValue']('faceted')
  await nextTick()
  await ui.click('Cylinder')
  expect(ui.doc().bodies.at(-1)?.brep?.faces).toHaveLength(50)
})

it('selects a B-rep vertex without translating the body on click or pointer jitter', async () => {
  const ui = await mount()
  await ui.click('Box')
  await ui.click('Vertices')
  const svg = ui.svg(),
    before = ui.doc()
  const vertex = ui
    .all(svg)
    .find(n => n.tag === 'circle' && n.props.style?.cursor === 'grab' && Math.abs(n.props.cy) > 1)!
  expect(vertex).toBeDefined()
  const x = Number(vertex.props.cx),
    y = Number(vertex.props.cy)
  await ui.pointer(vertex, x, y)
  svg.props.onPointerup(ui.event(svg, x, y))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.pointer(vertex, x, y)
  svg.props.onPointermove(ui.event(svg, x + 1, y + 1))
  svg.props.onPointerup(ui.event(svg, x + 1, y + 1))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.click('↶')
  expect(ui.doc().bodies.some(b => b.id === before.bodies.at(-1)!.id)).toBe(false)
})

it('drags a B-rep vertex by the pointer delta without an initial coordinate jump', async () => {
  const ui = await mount()
  await ui.click('Box')
  await ui.click('Vertices')
  const svg = ui.svg(),
    before = ui.doc(),
    body = before.bodies.at(-1)!
  const vertex = ui
    .all(svg)
    .find(n => n.tag === 'circle' && n.props.style?.cursor === 'grab' && Math.abs(n.props.cy) > 1)!
  const x = Number(vertex.props.cx),
    y = Number(vertex.props.cy)
  const a = unprojectDirectXY([x, y], defaultDirectCamera()),
    b = unprojectDirectXY([x + 8, y + 5], defaultDirectCamera())
  await ui.pointer(vertex, x, y)
  const end = { ...ui.event(svg, x + 8, y + 5), altKey: true }
  svg.props.onPointermove(end)
  svg.props.onPointerup(end)
  await flushClearance()
  const moved = ui.doc().bodies.find(b => b.id === body.id)!
  expect(moved.brep!.topologyIds).toEqual(body.brep!.topologyIds)
  for (let i = 0; i < body.mesh.positions.length; i++)
    expect(moved.mesh.positions[i]).toBeCloseTo(body.mesh.positions[i] + (i % 3 === 2 ? 0 : b[i % 3] - a[i % 3]), 5)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('preserves authored B-rep for movement and push while refusing retained shell', async () => {
  const ui = await mount()
  await ui.click('Box')
  const original = ui.doc().bodies.at(-1)!
  await ui.click('Move · G')
  const svg = ui.svg()
  await ui.pointer(
    ui.all(svg).find(n => n.tag === 'polygon' && n.props['data-body'] === original.id && n.props.onPointerdown)!,
    0,
    0,
  )
  svg.props.onPointermove(ui.event(svg, 4, 3))
  svg.props.onPointerup(ui.event(svg, 4, 3))
  await flushClearance()
  const moved = ui.doc().bodies.find(b => b.id === original.id)!
  expect(moved.brep).toBeDefined()
  expect(moved.brep!.topologyIds).toEqual(original.brep!.topologyIds)
  expect(moved.brep!.vertices).not.toEqual(original.brep!.vertices)
  await ui.click('↶')
  await ui.click('Faces')
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polygon' && n.props['data-body'] === original.id)!)
  await ui.click('Push / Pull')
  await ui.click('Apply · Enter')
  expect(ui.doc().bodies.find(b => b.id === original.id)!.brep).toBeDefined()
  await ui.click('↶')
  await ui.click('Faces')
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polygon' && n.props['data-body'] === original.id)!)
  await ui.click('Shell')
  await ui.click('Apply · Enter')
  expect(ui.text(ui.all()[0])).toContain('An exact shell is unproven for this B-rep body')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(ui.doc().bodies.find(b => b.id === original.id)).toEqual(original)
})

it('previews and commits retained splits with positive-side identity and reversible history', async () => {
  const brep = createBrepBox([0, 0, 0], [10, 10, 10]),
    mesh = tessellateNurbsBrep(brep, 1)
  const seed: DirectDocument = {
    version: 1,
    sketches: [],
    bodies: [{ id: 'retained', name: 'Retained stock', brep, mesh }],
  }
  const before = JSON.parse(stringifyMeshJson(seed)),
    ui = await mount({ seedDocument: seed })
  const initialized = ui.doc()
  await ui.click('Retained stock')
  await ui.click('Split')
  expect(ui.doc()).toEqual(initialized)
  await ui.click('Apply · Enter')
  const result = ui.doc()
  expect(result.bodies).toHaveLength(2)
  expect(result.bodies[0].id).toBe('retained')
  expect(result.bodies[1].id).not.toBe('preview-split')
  expect(result.bodies[1].id).not.toBe('retained')
  expect(analyzeNurbsBrep(result.bodies[0].brep!).signedVolumeMm3).toBeCloseTo(800, 7)
  expect(analyzeNurbsBrep(result.bodies[1].brep!).signedVolumeMm3).toBeCloseTo(200, 7)
  for (const body of result.bodies)
    expect(inspectPolygonMesh(body.mesh).signedVolumeMm3).toBeCloseTo(analyzeNurbsBrep(body.brep!).signedVolumeMm3, 7)
  await ui.click('↶')
  expect(ui.doc().bodies).toEqual(before.bodies)
  expect(JSON.parse(stringifyMeshJson(seed))).toEqual(before)
})
it('previews, applies and undoes a retained ruled loft from ordered sketch selection', async () => {
  const c = Math.SQRT1_2,
    points: [number, number][] = [
      [-1, -1],
      [1, -1],
      [1, 1],
      [-1, 1],
    ]
  const seed: DirectDocument = {
    version: 1,
    sketches: [
      { id: 'lower', name: 'Lower', closed: true, points },
      {
        id: 'upper',
        name: 'Upper',
        closed: true,
        points: points.map(([x, y]) => [c * (x - y), c * (x + y)]),
        plane: { origin: [0, 0, 3], u: [1, 0, 0], v: [0, 1, 0] },
      },
    ],
    bodies: [],
  }
  const ui = await mount({ seedDocument: seed }),
    before = ui.doc()
  await ui.click('Lower')
  await ui.click('Upper', true)
  await ui.click('B-rep loft')
  expect(ui.doc()).toEqual(before)
  expect(ui.button('Apply · Enter').props.disabled).toBe(false)
  await ui.click('Apply · Enter')
  const result = ui.doc()
  expect(result.bodies).toHaveLength(1)
  expect(result.bodies[0].brep!.faces).toHaveLength(6)
  expect(analyzeNurbsBrep(result.bodies[0].brep!).signedVolumeMm3).toBeCloseTo(4 * (2 + c), 6)
  expect(result.sketches).toEqual(before.sketches)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  // Section order and winding are re-corresponded by the kernel, so the reversed selection lofts the same solid.
  await ui.click('Upper')
  await ui.click('Lower', true)
  await ui.click('B-rep loft')
  expect(ui.doc()).toEqual(before)
  expect(ui.button('Apply · Enter').props.disabled).toBe(false)
  await ui.click('Apply · Enter')
  const reversed = ui.doc()
  expect(reversed.bodies).toHaveLength(1)
  expect(reversed.bodies[0].brep!.faces).toHaveLength(6)
  expect(analyzeNurbsBrep(reversed.bodies[0].brep!).signedVolumeMm3).toBeCloseTo(4 * (2 + c), 6)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('shares cell units between panes and snaps drawn corners to the configured grid', async () => {
  const ui = await mount(),
    settings = useModelingGrid()
  settings.geometry.value = false
  settings.guides.value = false
  const units = ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Cell units')!
  units.props.onChange({ target: { value: 'in' } })
  await nextTick()
  const size = ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Cell size')!
  size.props.onChange({ target: { valueAsNumber: 1, value: '1' } })
  await nextTick()
  expect(settings.step.value).toBe(25.4)
  expect(
    ui
      .all()
      .filter(n => n.tag === 'select' && n.props['aria-label'] === 'Cell units')
      .every(n => n.props.value === 'in'),
  ).toBe(true)
  await ui.click('Rectangle · R')
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  await ui.pointer(svg, 2, -2)
  svg.props.onPointermove(ui.event(svg, 28, -29))
  await nextTick()
  expect(ui.all(svg).some(n => n.tag === 'text' && ui.text(n) === 'Grid')).toBe(true)
  svg.props.onPointerup(ui.event(svg, 28, -29))
  await flushClearance()
  expect(ui.doc().sketches.at(-1)!.points).toEqual([
    [0, 0],
    [25.4, 0],
    [25.4, 25.4],
    [0, 25.4],
  ])
  await ui.click('↶')
  expect(ui.doc().sketches).toHaveLength(4)
})
it('snaps a moved sketch by its grabbed corner, and Alt bypasses the same target', async () => {
  const ui = await mount(),
    settings = useModelingGrid()
  settings.grid.value = false
  settings.guides.value = false
  await ui.click('Profile')
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  const path = () => ui.all(svg).find(n => n.tag === 'path' && n.props.d === 'M 0,0 L 10,0 L 10,-10 L 0,-10 Z')!
  await ui.pointer(path(), 0.1, -0.1)
  svg.props.onPointermove(ui.event(svg, 20.2, -5.2))
  svg.props.onPointerup(ui.event(svg, 20.2, -5.2))
  await flushClearance()
  expect(ui.doc().sketches[0].points[0]).toEqual([20, 5])
  await ui.click('↶')
  await ui.pointer(path(), 0.1, -0.1)
  svg.props.onPointermove({ ...ui.event(svg, 20.2, -5.2), altKey: true })
  svg.props.onPointerup({ ...ui.event(svg, 20.2, -5.2), altKey: true })
  await flushClearance()
  expect(ui.doc().sketches[0].points[0][0]).toBeCloseTo(20.1)
  expect(ui.doc().sketches[0].points[0][1]).toBeCloseTo(5.1)
})

it('snaps a 3D translation to the grid without unlocking the gizmo axis', async () => {
  const ui = await mount()
  await ui.click('Cube')
  const svg = ui.svg(),
    gizmo = ui.all(svg).find(n => n.tag === 'g' && n.props.onPointerdown && n.children.some(c => c.tag === 'line'))!
  const before = ui.doc().bodies[0].mesh.positions
  await ui.pointer(gizmo, 0, 0)
  svg.props.onPointermove(ui.event(svg, 20, 0))
  svg.props.onPointerup(ui.event(svg, 20, 0))
  await flushClearance()
  const after = ui.doc().bodies[0].mesh.positions
  const delta = after[0] - before[0]
  expect(delta).toBe(5)
  for (let i = 0; i < after.length; i++) expect(after[i] - before[i]).toBeCloseTo(i % 3 === 0 ? delta : 0)
  await ui.click('↶')
  expect(ui.doc().bodies[0].mesh.positions).toEqual(before)
})

it('starts with a flat shape from the main toolbar and extrudes it into a separate solid', async () => {
  const ui = await mount({ initialDocument: { version: 1, sketches: [], bodies: [] } })
  expect(ui.button('Extrude · E').props.disabled).toBe(true)
  await ui.click('Rectangle · R')
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  await ui.pointer(svg, 0, 0)
  svg.props.onPointermove(ui.event(svg, 20, -20))
  svg.props.onPointerup(ui.event(svg, 20, -20))
  await flushClearance()
  expect(ui.doc().sketches).toHaveLength(1)
  expect(ui.doc().bodies).toHaveLength(0)
  expect(ui.button('Extrude · E').props.disabled).toBe(false)
  await ui.click('Extrude · E')
  const heightLabel = ui.all().find(n => n.tag === 'label' && ui.text(n) === 'Height, mm')!
  ui.all(heightLabel)
    .find(n => n.tag === 'input')!
    .props['onUpdate:modelValue'](15)
  await nextTick()
  await new Promise(resolve => setTimeout(resolve, 100))
  await nextTick()
  expect(ui.button('Apply · Enter').props.disabled).toBe(false)
  await ui.click('Apply · Enter')
  expect(ui.doc().bodies).toHaveLength(1)
  expect(ui.doc().sketches).toHaveLength(1)
  expect(inspectPolygonMesh(ui.doc().bodies[0].mesh).signedVolumeMm3).toBeCloseTo(6000)
  await ui.click('↶')
  expect(ui.doc().bodies).toHaveLength(0)
  expect(ui.doc().sketches).toHaveLength(1)
})

it('switches touch controls live and cancels a sketch edit when a pinch takes over', async () => {
  const ui = await mount()
  await ui.click('Mouse')
  expect(ui.button('Touch').props['aria-pressed']).toBe(true)
  expect(ui.button('Navigate')).toBeTruthy()
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  ;(svg as Node & { getBoundingClientRect?: () => DOMRect | object }).getBoundingClientRect = () => ({
    left: 0,
    top: 0,
    width: 1000,
    height: 1000,
  })
  const touch = (id: number, x: number, y: number) => ({ ...ui.event(svg, x, y), pointerId: id, pointerType: 'touch' })
  const before = ui.doc(),
    initial = svg.props.viewBox
  svg.props.onPointerdownCapture(touch(1, 400, 500))
  svg.props.onPointerdown(touch(1, 400, 500))
  svg.props.onPointerdownCapture(touch(2, 600, 500))
  svg.props.onPointermoveCapture(touch(2, 800, 500))
  await nextTick()
  expect(svg.props.viewBox).not.toBe(initial)
  expect(Number(svg.props.viewBox.split(' ')[2])).toBeLessThan(Number(initial.split(' ')[2]))
  expect(ui.doc()).toEqual(before)
  svg.props.onPointerupCapture(touch(2, 800, 500))
  const pinched = svg.props.viewBox
  svg.props.onPointermoveCapture(touch(1, 300, 500))
  await nextTick()
  expect(svg.props.viewBox).toBe(pinched)
  await ui.click('Touch')
  expect(ui.button('Mouse').props['aria-pressed']).toBe(false)
  expect(ui.doc()).toEqual(before)
})

it('draws on a picked 3D face, then adds and cuts material from its supporting body', async () => {
  await geometryKernel.warmGeometryKernel()
  const brep = createBrepBox([0, 0, 0], [10, 10, 10]),
    built = tessellateNurbsBrep(brep, 2)
  const body = { id: 'base', name: 'Base', brep, mesh: { positions: built.positions, indices: built.indices } }
  const ui = await mount({ initialDocument: { version: 1, sketches: [], bodies: [body] } }),
    svg = ui.svg(),
    camera = defaultDirectCamera()
  const face = solidTopology(body.mesh).faces.find(f => f.normal[2] > 0.99)!,
    triangle = face.triangles[0]
  const expected = Array.from(body.mesh.indices.slice(triangle * 3, triangle * 3 + 3), i =>
    projectDirectPoint(Array.from(body.mesh.positions.slice(i * 3, i * 3 + 3)), camera)
      .slice(0, 2)
      .join(','),
  ).join(' ')
  await ui.click('On face')
  await ui.pointer(ui.all(svg).find(n => n.tag === 'polygon' && n.props.points === expected)!)
  await flushClearance()
  await flushClearance()
  expect(ui.text(ui.all()[0])).not.toContain('Sketch snaps unavailable')
  expect(ui.all().some(n => n.props['aria-label'] === 'sketch-snap-preparation')).toBe(false)
  const a = projectDirectPoint([2, 2, 10], camera),
    b = projectDirectPoint([4, 4, 10], camera)
  svg.props.onPointerdown({ ...ui.event(svg, a[0], a[1]), altKey: true })
  svg.props.onPointermove({ ...ui.event(svg, b[0], b[1]), altKey: true })
  svg.props.onPointerup({ ...ui.event(svg, b[0], b[1]), altKey: true })
  await flushClearance()
  const sketch = ui.doc().sketches[0]
  expect(sketch.supportBodyId).toBe('base')
  expect(sketch.plane!.origin[2]).toBeCloseTo(10)
  expect(ui.doc().bodies).toHaveLength(1)
  const setHeight = async (value: number) => {
    const input = ui
      .all(ui.all().find(n => n.tag === 'label' && ui.text(n) === 'Height, mm')!)
      .find(n => n.tag === 'input')!
    input.props['onUpdate:modelValue'](value)
    await nextTick()
    await new Promise(resolve => setTimeout(resolve, 100))
    await nextTick()
  }
  await ui.click('Extrude · E')
  expect(ui.button('Add').props['aria-checked']).toBe(true)
  await setHeight(3)
  expect(analyzeNurbsBrep(ui.doc().bodies[0].brep!).signedVolumeMm3).toBeCloseTo(1000)
  await ui.click('Apply · Enter')
  expect(ui.doc().bodies).toHaveLength(1)
  expect(analyzeNurbsBrep(ui.doc().bodies[0].brep!).signedVolumeMm3).toBeCloseTo(1012)
  await ui.click('↶')
  await ui.click(sketch.name)
  await ui.click('Extrude · E')
  await setHeight(2)
  await ui.click('Cut')
  await new Promise(resolve => setTimeout(resolve, 100))
  await nextTick()
  expect(
    Number(
      ui.all(ui.all().find(n => n.tag === 'label' && ui.text(n) === 'Height, mm')!).find(n => n.tag === 'input')!.value,
    ),
  ).toBe(-2)
  await ui.click('Apply · Enter')
  expect(analyzeNurbsBrep(ui.doc().bodies[0].brep!).signedVolumeMm3).toBeCloseTo(992)
  await ui.click('↶')
  expect(analyzeNurbsBrep(ui.doc().bodies[0].brep!).signedVolumeMm3).toBeCloseTo(1000)
})
it('keeps the last valid extrusion preview and marks the height field when an edit fails', async () => {
  const ui = await mount({
    initialDocument: {
      version: 1,
      bodies: [],
      sketches: [
        {
          id: 'square',
          name: 'Square',
          closed: true,
          points: [
            [0, 0],
            [10, 0],
            [10, 10],
            [0, 10],
          ],
        },
      ],
    },
    initialSelection: 'square',
  })
  const heightInput = () =>
    ui.all(ui.all().find(n => n.tag === 'label' && ui.text(n) === 'Height, mm')!).find(n => n.tag === 'input')!
  const setHeight = async (value: number) => {
    heightInput().props['onUpdate:modelValue'](value)
    await nextTick()
    await new Promise(resolve => setTimeout(resolve, 100))
    await nextTick()
  }
  await ui.click('Extrude · E')
  await setHeight(4)
  expect(ui.all().some(n => n.props.role === 'alert' && n.props.id === 'solid-preview-error')).toBe(false)
  expect(heightInput().props['aria-invalid']).toBe(false)
  const previewPolygons = () => ui.all(ui.svg()).filter(n => n.tag === 'polygon').length
  const before = previewPolygons()
  expect(before).toBeGreaterThan(0)
  await setHeight(0)
  const alert = ui.all().find(n => n.props.id === 'solid-preview-error')!
  expect(ui.text(alert)).toContain('The extrusion height must be nonzero.')
  expect(ui.text(alert)).toContain('Enter a nonzero height.')
  expect(heightInput().props['aria-invalid']).toBe(true)
  expect(String(heightInput().props['aria-describedby'])).toContain('solid-preview-error')
  expect(ui.all().some(n => n.props['data-preview-retained'] !== undefined)).toBe(true)
  expect(previewPolygons()).toBe(before)
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(ui.doc().bodies.some(b => b.name === 'Square · 3D')).toBe(false)
  await setHeight(5)
  expect(ui.all().some(n => n.props.id === 'solid-preview-error')).toBe(false)
  expect(heightInput().props['aria-invalid']).toBe(false)
  await ui.click('Apply · Enter')
  expect(ui.doc().bodies.some(b => b.name === 'Square · 3D')).toBe(true)
})
it('highlights a self-intersecting sketch as invalid in the scene list', async () => {
  const ui = await mount({
    initialDocument: {
      version: 1,
      bodies: [],
      sketches: [
        {
          id: 'bow',
          name: 'Bow',
          closed: true,
          points: [
            [0, 0],
            [10, 10],
            [10, 0],
            [0, 10],
          ],
        },
      ],
    },
    initialSelection: 'bow',
  })
  await ui.click('Extrude · E')
  await new Promise(resolve => setTimeout(resolve, 100))
  await nextTick()
  const alert = ui.all().find(n => n.props.id === 'solid-preview-error')!
  expect(ui.text(alert)).toContain('The sketch contour intersects itself.')
  const row = ui
    .all()
    .find(n => n.tag === 'li' && n.props['data-sel-state'] !== undefined && ui.text(n).includes('Bow'))!
  expect(row.props['data-sel-state']).toBe('invalid')
})
it('selects an inner contour as a hole in the extrusion profile', async () => {
  const sketch = (id: string, name: string, a: number, b: number) => ({
    id,
    name,
    closed: true,
    points: [
      [a, a],
      [b, a],
      [b, b],
      [a, b],
    ],
  })
  const ui = await mount({
    initialDocument: {
      version: 1,
      bodies: [],
      sketches: [sketch('outer', 'Outer', 0, 10), sketch('hole', 'Hole', 3, 5)],
    },
    initialSelection: 'outer',
  })
  await ui.click('Extrude · E')
  const check = ui
    .all()
    .find(n => n.tag === 'label' && ui.text(n) === 'Hole')!
    .children.find(n => n.tag === 'input')!
  check.props['onUpdate:modelValue'](['outer', 'hole'])
  await nextTick()
  await new Promise(resolve => setTimeout(resolve, 100))
  await nextTick()
  await ui.click('Apply · Enter')
  expect(ui.doc().bodies).toHaveLength(1)
  expect(analyzeNurbsBrep(ui.doc().bodies[0].brep!).signedVolumeMm3).toBeCloseTo(960)
  expect(ui.doc().bodies[0].brep!.faces.filter(f => f.holes.length)).toHaveLength(2)
})

it('restores a saved body after asynchronous kernel warm-up without recording an empty undo state', async () => {
  let release!: () => void
  const ready = vi.spyOn(geometryKernel, 'isGeometryKernelReady').mockReturnValue(false)
  const warm = vi.spyOn(geometryKernel, 'warmGeometryKernel').mockImplementation(
    () =>
      new Promise<void>(resolve => {
        release = resolve
      }),
  )
  try {
    const ui = await mount()
    expect(ui.all().some(n => n.props.class === 'restore-loading')).toBe(true)
    release()
    await new Promise(resolve => setTimeout(resolve, 0))
    await nextTick()
    expect(ui.button('Cube')).toBeTruthy()
    expect(ui.doc().bodies).toHaveLength(1)
    expect(ui.button('↶').props.disabled).toBe(true)
    expect(ui.all().some(n => n.props.role === 'alert')).toBe(false)
  } finally {
    ready.mockRestore()
    warm.mockRestore()
  }
})

it('retries kernel loading after failure and restores the saved document without an undo entry', async () => {
  const ready = vi.spyOn(geometryKernel, 'isGeometryKernelReady').mockReturnValue(false)
  const warm = vi
    .spyOn(geometryKernel, 'warmGeometryKernel')
    .mockRejectedValueOnce(new Error('WASM unavailable'))
    .mockResolvedValue(undefined)
  try {
    const ui = await mount()
    await new Promise(resolve => setTimeout(resolve, 0))
    await nextTick()
    expect(ui.all().some(n => n.props['aria-label'] === 'kernel-load-error')).toBe(true)
    const primitives = ui
      .commands()
      .filter(command =>
        ['box', 'wedge', 'cylinder', 'frustum', 'tube', 'cone', 'sphere', 'torus'].some(
          kind => command.id === `add-${kind}`,
        ),
      )
    expect(primitives.length).toBeGreaterThan(0)
    expect(primitives.every(command => command.enabled === false && !!command.disabledReason)).toBe(true)
    expect(ui.all().some(n => n.text.includes('Could not restore the saved document'))).toBe(false)
    await ui.click('Retry kernel loading')
    await new Promise(resolve => setTimeout(resolve, 0))
    await nextTick()
    expect(warm).toHaveBeenCalledTimes(2)
    expect(ui.doc().bodies).toHaveLength(1)
    expect(ui.button('↶').props.disabled).toBe(true)
    expect(ui.all().some(n => n.props['aria-label'] === 'kernel-load-error')).toBe(false)
  } finally {
    ready.mockRestore()
    warm.mockRestore()
  }
})

it.each(['success', 'failure'])(
  'ignores a late kernel %s after recovery cancellation and preserves the saved draft',
  async outcome => {
    let resolve!: () => void, reject!: (reason: Error) => void
    const ready = vi.spyOn(geometryKernel, 'isGeometryKernelReady').mockReturnValue(false)
    const warm = vi.spyOn(geometryKernel, 'warmGeometryKernel').mockImplementation(
      () =>
        new Promise<void>((done, fail) => {
          resolve = done
          reject = fail
        }),
    )
    try {
      const ui = await mount()
      const saved = ui.serialized()
      await ui.click('Cancel · Esc')
      if (outcome === 'success') resolve()
      else reject(new Error('late WASM failure'))
      await new Promise(resolve => setTimeout(resolve, 0))
      await nextTick()
      expect(ui.serialized()).toBe(saved)
      expect(ui.all().some(n => n.props['aria-label'] === 'kernel-load-error')).toBe(false)
      expect(ui.all().some(n => ui.text(n).includes('Recovery cancelled.'))).toBe(true)
      expect(ui.all().some(n => n.props['aria-label'] === 'draft-recovery')).toBe(false)
    } finally {
      ready.mockRestore()
      warm.mockRestore()
    }
  },
)

it('keeps kernel Retry available after a repeated loading failure without changing the draft', async () => {
  const ready = vi.spyOn(geometryKernel, 'isGeometryKernelReady').mockReturnValue(false)
  const warm = vi
    .spyOn(geometryKernel, 'warmGeometryKernel')
    .mockRejectedValueOnce(new Error('first WASM failure'))
    .mockRejectedValueOnce(new Error('second WASM failure'))
  try {
    const ui = await mount()
    const saved = ui.serialized()
    await ui.click('Retry kernel loading')
    expect(ui.serialized()).toBe(saved)
    expect(ui.button('Retry kernel loading').props.disabled).toBe(false)
    expect(ui.all().some(n => ui.text(n).includes('second WASM failure'))).toBe(true)
    expect(ui.all().some(n => ui.text(n).includes('Could not restore the saved document'))).toBe(false)
  } finally {
    ready.mockRestore()
    warm.mockRestore()
  }
})

it('isolates selected bodies without changing the saved document and restores scene visibility', async () => {
  const ui = await mount()
  const before = ui.doc()
  await ui.click('Cube')
  await ui.click('Isolate bodies')
  expect(ui.button('Exit isolation').props['aria-pressed']).toBe(true)
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.tag === 'path' && String(n.props.d ?? '').includes('NaN'))).toBe(false)
  await ui.click('Exit isolation')
  expect(ui.button('Isolate bodies').props['aria-pressed']).toBe(false)
  expect(ui.doc()).toEqual(before)
})

it('edits extrusion from the manipulator field and cancels the preview without persisting it', async () => {
  const ui = await mount()
  await ui.click('Profile')
  const before = ui.doc()
  await ui.click('Extrude')
  const inline = ui.all().find(n => n.props['aria-label'] === 'Dimension at manipulator, mm')!
  expect(inline).toBeDefined()
  inline.props['onUpdate:modelValue'](17)
  await nextTick()
  const height = ui.all().find(n => n.tag === 'label' && ui.text(n).startsWith('Height, mm'))!
  expect(Number(ui.all(height).find(n => n.tag === 'input')?.value)).toBe(17)
  const cancel = ui.all().find(n => n.tag === 'button' && ui.text(n).includes('cancel') && ui.text(n).includes('Esc'))!
  cancel.props.onClick()
  await nextTick()
  expect(ui.all().some(n => n.props['aria-label'] === 'Dimension at manipulator, mm')).toBe(false)
  expect(ui.doc()).toEqual(before)
})

async function commandKey(ui: Awaited<ReturnType<typeof mount>>, key: string, target?: Node, extra = {}) {
  const workspace = ui.all().find(n => n.tag === 'section' && n.props.onKeydown)!
  const prevented = vi.fn()
  workspace.props.onKeydown({
    key,
    target: target ?? { matches: () => false, closest: () => null },
    preventDefault: prevented,
    stopPropagation() {},
    ...extra,
  })
  await flushClearance()
  return prevented
}

it('opens the extrusion by its key without the letter reaching the height field', async () => {
  const ui = await mount()
  await ui.click('Profile')
  expect(await commandKey(ui, 'e')).toHaveBeenCalled()
  expect(quantityField(ui, 'Height, mm')).toBeDefined()
})

it('cancels subtraction with Escape even when focus is inside its operand panel', async () => {
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('B-rep A − B')
  const panel = ui.all().find(n => n.props.class === 'operation-card subtract-card')!
  expect(panel).toBeDefined()
  await commandKey(ui, 'Escape', { closest: () => panel } as unknown as Node)
  expect(ui.all().some(n => n.props.class === 'operation-card subtract-card')).toBe(false)
  expect(ui.doc()).toEqual(before)
})

it('exposes the subtraction card as a labelled non-modal dialog with a pressed operand', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('B-rep A − B')
  const panel = ui.all().find(n => n.props.class === 'operation-card subtract-card')!
  expect(panel.props.role).toBe('dialog')
  expect(panel.props['aria-modal']).toBe('false')
  const title = ui.all().find(n => n.props.id === panel.props['aria-labelledby'])
  expect(title?.tag).toBe('strong')
  const fields = ui.all().filter(n => n.props.class === 'subtract-field')
  expect(fields.filter(n => n.props['aria-pressed'] === true)).toHaveLength(1)
})

it('leaves native Enter on a Cancel button alone and ignores composing Enter', async () => {
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Split')
  const cancel = ui.button('Cancel · Esc')
  expect(await commandKey(ui, 'Enter', { closest: () => cancel } as unknown as Node)).not.toHaveBeenCalled()
  expect(await commandKey(ui, 'Enter', undefined, { isComposing: true })).not.toHaveBeenCalled()
  expect(ui.doc()).toEqual(before)
  await ui.click('Cancel · Esc')
  expect(ui.doc()).toEqual(before)
})

it('does not apply incomplete subtraction and closes its command before Undo', async () => {
  const ui = await mount()
  await ui.click('Box')
  await ui.click('B-rep A − B')
  const before = ui.doc()
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  await ui.click('↶')
  expect(ui.all().some(n => n.props.class === 'operation-card subtract-card')).toBe(false)
  expect(ui.doc().bodies).toHaveLength(before.bodies.length - 1)
})

it('applies a command from numeric input and reverses exactly one history entry', async () => {
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Split')
  const input = ui.all().find(n => n.props['aria-label'] === 'Dimension at manipulator, mm')!
  input.props['onUpdate:modelValue'](5)
  await flushClearance()
  await commandKey(ui, 'Enter', { closest: () => null } as unknown as Node)
  const applied = ui.doc()
  expect(applied.bodies).toHaveLength(2)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(applied)
})
it('repeats a face operation only after a new face is selected and preserves its distance', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Faces')
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polygon' && n.props.onPointerdown)!)
  await ui.click('Push / Pull')
  quantityField(ui, 'Distance, mm').props['onUpdate:modelValue']('0.2 cm')
  await nextTick()
  await ui.click('Apply · Enter')
  const after = ui.doc()
  expect(ui.button('Repeat · Shift R').props.disabled).toBe(true)
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polygon' && n.props.onPointerdown)!)
  expect(ui.button('Repeat · Shift R').props.disabled).toBe(false)
  await ui.click('Repeat · Shift R')
  expect(Number(quantityField(ui, 'Distance, mm').value)).toBe(2)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(after)
})

function quantityField(ui: Awaited<ReturnType<typeof mount>>, label: string) {
  const parent = ui.all().find(n => n.tag === 'label' && ui.text(n).startsWith(label))!
  return ui.all(parent).find(n => n.tag === 'input')!
}
it('previews a variable fillet with endpoint labels and refuses equal endpoint radii', async () => {
  const ui = await mount()
  await ui.click('Box')
  const before = ui.doc(),
    body = before.bodies.at(-1)!,
    brep = body.brep!
  const index = brep.edges.findIndex(edge => {
    const [a, b] = edge.vertices.map(v => brep.vertices[v].point)
    return a[0] === b[0] && a[1] === b[1]
  })
  await ui.click('Edges')
  await ui.pointer(ui.all(ui.svg()).find(n => n.props['data-topology-edge'] === brep.topologyIds!.edges[index])!)
  await ui.click('Fillet 3D')
  const mode = ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Fillet type')!
  mode.props['onUpdate:modelValue']('variable')
  await nextTick()
  expect(ui.text(ui.svg())).toContain('A')
  expect(ui.text(ui.svg())).toContain('B')
  quantityField(ui, 'Radius B, mm').props['onUpdate:modelValue']('2')
  await nextTick()
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(ui.doc()).toEqual(before)
  quantityField(ui, 'Radius B, mm').props['onUpdate:modelValue']('3')
  await flushClearance()
  expect(ui.button('Apply · Enter').props.disabled).toBe(false)
  await ui.click('Apply · Enter')
  expect(analyzeNurbsBrep(ui.doc().bodies.at(-1)!.brep!).signedVolumeMm3).toBeCloseTo(
    8000 - ((1 - Math.PI / 4) * 20 * 19) / 3,
    4,
  )
})
it('shares unit-aware values between panel and manipulator and blocks invalid input', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Split')
  const before = ui.doc(),
    field = quantityField(ui, 'Distance, mm')
  field.props['onUpdate:modelValue']('0.5 cm')
  await nextTick()
  const inline = ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Dimension at manipulator, mm')!
  expect(Number(inline.value)).toBe(5)
  field.props['onUpdate:modelValue']('5 deg')
  await nextTick()
  expect(field.props['aria-invalid']).toBe(true)
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  inline.props['onUpdate:modelValue']('3 mm')
  await flushClearance()
  expect(Number(field.value)).toBe(3)
  expect(field.props['aria-invalid']).toBe(false)
  expect(ui.button('Apply · Enter').props.disabled).toBe(false)
  await ui.click('Apply · Enter')
  expect(ui.doc().bodies).toHaveLength(2)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})
it('repeats extrusion on a new compatible profile as a cancellable preview', async () => {
  const ui = await mount()
  await ui.click('Profile')
  await ui.click('Extrude')
  quantityField(ui, 'Height, mm').props['onUpdate:modelValue']('1.7 cm')
  await nextTick()
  await new Promise(resolve => setTimeout(resolve, 100))
  await nextTick()
  await ui.click('Apply · Enter')
  expect(ui.button('Repeat · Shift R').props.disabled).toBe(true)
  await ui.click('Circle')
  const before = ui.doc()
  expect(ui.button('Repeat · Shift R').props.disabled).toBe(false)
  await commandKey(ui, 'R', undefined, { shiftKey: true })
  expect(Number(quantityField(ui, 'Height, mm').value)).toBe(17)
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  await new Promise(resolve => setTimeout(resolve, 100))
  await nextTick()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['aria-label'] === 'Dimension at manipulator, mm')).toBe(false)
  await ui.click('Repeat · Shift R')
  await new Promise(resolve => setTimeout(resolve, 100))
  await nextTick()
  await commandKey(ui, 'Enter')
  expect(ui.doc().bodies).toHaveLength(before.bodies.length + 1)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})
it('shows a drag axis and cancels a constrained move without changing the document', async () => {
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc(),
    svg = ui.svg()
  const gizmo = ui.all(svg).find(n => n.tag === 'g' && n.props.onPointerdown && n.children.some(c => c.tag === 'line'))!
  await ui.pointer(gizmo, 0, 0)
  svg.props.onPointermove({ ...ui.event(svg, 20, 0), altKey: true })
  await nextTick()
  expect(ui.text(ui.all()[0])).toContain('Constraint: X')
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).not.toContain('Constraint: X')
})
it('updates both quantity fields from the split handle and cancels without committing', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Split')
  const before = ui.doc(),
    svg = ui.svg()
  const handle = ui.all(svg).find(n => n.tag === 'circle' && n.props.fill === '#ffc977' && n.props.onPointerdown)!
  await ui.pointer(handle, 0, 0)
  svg.props.onPointermove({ ...ui.event(svg, 0, 1), altKey: true })
  await nextTick()
  const panel = quantityField(ui, 'Distance, mm'),
    inline = ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Dimension at manipulator, mm')!
  expect(Number(panel.value)).not.toBe(2)
  expect(Number(panel.value)).toBe(Number(inline.value))
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
})
it('hides and locks objects without changing saved geometry, and prevents tree selection', async () => {
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Hide: Cube')
  expect(ui.button('Cube').props.disabled).toBe(true)
  expect(ui.all(ui.svg()).filter(n => n.props['data-body'] === 'b')).toHaveLength(0)
  await ui.click('Cube')
  expect(ui.button('Cube').props['aria-pressed']).toBe(false)
  await ui.click('Show: Cube')
  await ui.click('Lock: Cube')
  expect(ui.button('Cube').props.disabled).toBe(true)
  const polygons = ui.all(ui.svg()).filter(n => n.props['data-body'] === 'b')
  expect(polygons.length).toBeGreaterThan(0)
  expect(polygons.every(n => n.props['pointer-events'] === 'none')).toBe(true)
  await ui.pointer(polygons[0])
  expect(ui.button('Cube').props['aria-pressed']).toBe(false)
  await ui.click('Unlock: Cube')
  await ui.click('Cube')
  expect(ui.button('Cube').props['aria-pressed']).toBe(true)
  expect(ui.doc()).toEqual(before)
})
it('creates bodies in the active group and keeps new bodies visible during isolation with Undo', async () => {
  const ui = await mount()
  await ui.click('New empty group')
  const name = ui.doc().groups![0].name
  await ui.click('Cube')
  await ui.click('Isolate bodies')
  const before = ui.doc()
  await ui.click('Box')
  const body = ui.doc().bodies.at(-1)!
  expect(body.group).toBe(name)
  expect(ui.all(ui.svg()).some(n => n.props['data-body'] === body.id)).toBe(true)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc().bodies.at(-1)?.group).toBe(name)
})
it('keeps hidden sketches out of the canvas and restores them from the tree', async () => {
  const ui = await mount()
  await ui.click('Profile')
  const before = ui.doc()
  await ui.click('Hide: Profile')
  expect(ui.button('Profile').props.disabled).toBe(true)
  await ui.click('Show: Profile')
  await ui.click('Profile')
  expect(ui.button('Profile').props['aria-pressed']).toBe(true)
  expect(ui.doc()).toEqual(before)
})
it('moves sketches into the active group and isolates all group members with reversible assignment', async () => {
  const ui = await mount()
  await ui.click('New empty group')
  const name = ui.doc().groups![0].name
  await ui.click('Profile')
  const before = ui.doc()
  await ui.click('Move selection to group')
  expect(ui.doc().sketches.find(s => s.id === 's')?.group).toBe(name)
  await ui.click('Isolate group: ' + name)
  expect(ui.all(ui.svg()).filter(n => n.props['data-body'] === 'b')).toHaveLength(0)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})
it('assigns new NURBS objects to the active group and prevents deleting locked members', async () => {
  const ui = await mount()
  await ui.click('New empty group')
  const name = ui.doc().groups![0].name
  await ui.click('NURBS curve')
  const curve = ui.doc().curves!.at(-1)!
  expect(curve.group).toBe(name)
  await ui.click('Lock: ' + curve.name)
  const before = ui.doc()
  await ui.click('Delete group ' + name)
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('Unlock the group objects first')
  await ui.click('Unlock: ' + curve.name)
  await ui.click('Delete group ' + name)
  expect((ui.doc().curves ?? []).some(c => c.id === curve.id)).toBe(false)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('edits a face sketch dimension with units before extrusion and restores both edits with Undo', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Faces')
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polygon')!)
  await ui.click('Sketch on face')
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  svg.props.onPointerdown({ ...ui.event(svg, 1, -1), altKey: true })
  svg.props.onPointermove({ ...ui.event(svg, 3, -3), altKey: true })
  svg.props.onPointerup({ ...ui.event(svg, 3, -3), altKey: true })
  await flushClearance()
  await ui.click('Sketch dimensions')
  await vi.waitFor(() => expect(ui.all().some(n => n.tag === 'button' && ui.text(n) === 'Add dimension')).toBe(true))
  await ui.click('Add dimension')
  const before = ui.doc()
  const input = () => ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Dimension 0')!
  input().props['onUpdate:modelValue']('bad')
  await nextTick()
  expect(ui.button('Apply dimension 0').props.disabled).toBe(true)
  expect(ui.doc()).toEqual(before)
  input().props['onUpdate:modelValue']('0.3 cm')
  await nextTick()
  expect(ui.doc()).toEqual(before)
  await ui.click('Apply dimension 0')
  const resized = ui.doc()
  expect(resized.sketches.at(-1)!.points[1][0] - resized.sketches.at(-1)!.points[0][0]).toBeCloseTo(3)
  await ui.click('Extrude · E')
  await ui.click('New')
  await new Promise(resolve => setTimeout(resolve, 80))
  await nextTick()
  await ui.click('Apply · Enter')
  expect(ui.doc().bodies).toHaveLength(2)
  await ui.click('↶')
  expect(ui.doc()).toEqual(resized)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(resized)
})
it('undoes polyline points locally and commits the remaining line only on Enter', async () => {
  const ui = await mount()
  const before = ui.doc()
  await ui.click('Polyline · L')
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  for (const [x, y] of [
    [40, -40],
    [60, -40],
    [60, -60],
  ]) {
    svg.props.onPointerdown({ ...ui.event(svg, x, y), altKey: true })
    await nextTick()
  }
  await commandKey(ui, 'z', undefined, { ctrlKey: true })
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Enter')
  await flushClearance()
  expect(ui.doc().sketches.at(-1)!.points).toEqual([
    [40, 40],
    [60, 40],
  ])
  expect(ui.doc().sketches.at(-1)!.closed).toBe(false)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})
it('draws a slot with a validated width and undoes it as one operation', async () => {
  const ui = await mount()
  const before = ui.doc()
  await ui.click('Slot')
  const width = ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Slot width, mm')!
  width.props['onUpdate:modelValue']('0.4 cm')
  await nextTick()
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  svg.props.onPointerdown({ ...ui.event(svg, 40, -40), altKey: true })
  svg.props.onPointermove({ ...ui.event(svg, 50, -40), altKey: true })
  svg.props.onPointerup({ ...ui.event(svg, 50, -40), altKey: true })
  await flushClearance()
  const slot = ui.doc().sketches.at(-1)!
  expect(slot.closed).toBe(true)
  expect(slot.retainedProfile!.loops[0]).toHaveLength(6)
  expect(Math.max(...slot.points.map(p => p[1])) - Math.min(...slot.points.map(p => p[1]))).toBeCloseTo(4)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})
it('keeps the document intact and explains conflicting length dimensions', async () => {
  const ui = await mount()
  await ui.click('Profile')
  await ui.click('Sketch dimensions')
  await ui.click('Add dimension')
  await ui.click('Add dimension')
  const before = ui.doc()
  const input = ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Dimension 0')!
  input.props['onUpdate:modelValue']('20 mm')
  await nextTick()
  await ui.click('Apply dimension 0')
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props.role === 'alert' && ui.text(n).includes('Dimensions conflict'))).toBe(true)
})

it('adds a circle tangent constraint in the dimension panel, re-solves it when the referenced sketch changes and undoes both', async () => {
  const ui = await mount()
  await ui.click('Circle')
  await ui.click('Sketch dimensions')
  await vi.waitFor(() =>
    expect(ui.all().some(n => n.tag === 'button' && ui.text(n) === 'Add circle constraint')).toBe(true),
  )
  const select = (name: string) => ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === name)!
  select('Curve constraint kind').props['onUpdate:modelValue']('tangent_line')
  await nextTick()
  select('Curve constraint segment').props['onUpdate:modelValue'](1)
  await nextTick()
  const start = ui.doc()
  await ui.click('Add circle constraint')
  await flushClearance()
  const circleOf = (d: typeof start) => d.sketches.find(s => s.id === 'circle')!,
    profileOf = (d: typeof start) => d.sketches.find(s => s.id === 's')!
  const added = ui.doc()
  expect(circleOf(added).curveConstraints).toEqual([{ kind: 'tangent_line', ref: 's', a: 1, b: 2 }])
  expect(
    sketchCurveConstraintResidual(circleOf(added).analytic!, circleOf(added).curveConstraints![0]!, profileOf(added)),
  ).toBeLessThan(1e-5)
  expect(ui.all().some(n => ui.text(n).startsWith('tangent to segment · Profile'))).toBe(true)
  await commandKey(ui, 'Escape')
  await ui.click('Profile')
  await ui.click('Sketch dimensions')
  await vi.waitFor(() => expect(ui.all().some(n => n.tag === 'button' && ui.text(n) === 'Add dimension')).toBe(true))
  await ui.click('Add dimension')
  await flushClearance()
  const dimensioned = ui.doc()
  const input = ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Dimension 0')!
  input.props['onUpdate:modelValue']('15 mm')
  await nextTick()
  await ui.click('Apply dimension 0')
  await flushClearance()
  const edited = ui.doc()
  expect(profileOf(edited).points[1]![0]).toBeCloseTo(15)
  expect(circleOf(edited).analytic!.center).not.toEqual(circleOf(added).analytic!.center)
  expect(
    sketchCurveConstraintResidual(
      circleOf(edited).analytic!,
      circleOf(edited).curveConstraints![0]!,
      profileOf(edited),
    ),
  ).toBeLessThan(1e-5)
  await ui.click('↶')
  expect(ui.doc()).toEqual(dimensioned)
  await ui.click('↶')
  expect(ui.doc()).toEqual(added)
  await ui.click('↶')
  expect(ui.doc()).toEqual(start)
  await ui.click('↷')
  expect(ui.doc()).toEqual(added)
  await commandKey(ui, 'Escape')
  await ui.click('Circle')
  await ui.click('Sketch dimensions')
  await vi.waitFor(() => expect(ui.all().some(n => n.props['aria-label'] === 'Delete circle constraint 0')).toBe(true))
  await ui.click('Delete circle constraint 0')
  await flushClearance()
  expect(circleOf(ui.doc()).curveConstraints).toBeUndefined()
  await ui.click('↶')
  expect(ui.doc()).toEqual(added)
})

it('C7 constraint glyphs select a circle constraint on the 2D canvas and Delete removes only that constraint', async () => {
  const ui = await mount()
  await ui.click('Circle')
  await ui.click('Sketch dimensions')
  await vi.waitFor(() =>
    expect(ui.all().some(n => n.tag === 'button' && ui.text(n) === 'Add circle constraint')).toBe(true),
  )
  const select = (name: string) => ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === name)!
  select('Curve constraint kind').props['onUpdate:modelValue']('tangent_line')
  await nextTick()
  select('Curve constraint segment').props['onUpdate:modelValue'](1)
  await nextTick()
  await ui.click('Add circle constraint')
  await flushClearance()
  const added = ui.doc()
  const glyph = () => ui.all().find(n => n.props['data-constraint-glyph'] === 'tangent')
  await vi.waitFor(() => expect(glyph()).toBeDefined())
  expect(glyph()!.props['aria-pressed']).toBe(false)
  glyph()!.props.onPointerdown({ stopPropagation() {}, preventDefault() {} })
  await nextTick()
  expect(glyph()!.props['aria-pressed']).toBe(true)
  await commandKey(ui, 'Delete')
  await flushClearance()
  const after = ui.doc(),
    circle = after.sketches.find(s => s.id === 'circle')!
  expect(circle).toBeDefined()
  expect(circle.curveConstraints).toBeUndefined()
  expect(after.sketches).toHaveLength(added.sketches.length)
  expect(glyph()).toBeUndefined()
  await ui.click('↶')
  expect(ui.doc()).toEqual(added)
})

it('C7 coincident adds a polyline vertex on a circle centre in the dimension panel, refuses an unsatisfiable one and its glyph deletes only it', async () => {
  const ui = await mount()
  await ui.click('Profile')
  await ui.click('Sketch dimensions')
  await vi.waitFor(() => expect(ui.all().some(n => n.tag === 'button' && ui.text(n) === 'Add coincident')).toBe(true))
  const select = (name: string) => ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === name)!
  expect(select('Coincident reference').options.map(o => o.value)).toEqual(['circle', 'line', 'boundary'])
  select('Coincident point').props['onUpdate:modelValue'](1)
  await nextTick()
  const start = ui.doc()
  await ui.click('Add coincident')
  await flushClearance()
  const profileOf = (d: typeof start) => d.sketches.find(s => s.id === 's')!
  const added = ui.doc(),
    profile = profileOf(added)
  expect(profile.curveConstraints).toEqual([{ kind: 'coincident', ref: 'circle', point: 1, target: 'center' }])
  expect(Math.hypot(profile.points[1]![0] - 20, profile.points[1]![1] - 5)).toBeLessThan(1e-9)
  expect(profile.points[0]).toEqual([0, 0])
  expect(added.sketches.find(s => s.id === 'circle')).toEqual(start.sketches.find(s => s.id === 'circle'))
  expect(ui.all().some(n => n.props['aria-label'] === 'Delete coincident 0')).toBe(true)
  // A neighbouring vertex on the same centre would collapse segment 1–2: refused, document unchanged.
  select('Coincident point').props['onUpdate:modelValue'](2)
  await nextTick()
  await ui.click('Add coincident')
  await flushClearance()
  expect(ui.all().some(n => n.props.role === 'alert' && ui.text(n).includes('conflict'))).toBe(true)
  expect(ui.doc()).toEqual(added)
  // A polyline vertex target.
  select('Coincident reference').props.onChange({ target: { value: 'line' } })
  await nextTick()
  select('Coincident point').props['onUpdate:modelValue'](0)
  await nextTick()
  select('Coincident target').props['onUpdate:modelValue'](0)
  await nextTick()
  await ui.click('Add coincident')
  await flushClearance()
  const two = profileOf(ui.doc())
  expect(two.curveConstraints).toHaveLength(2)
  expect(Math.hypot(two.points[0]![0], two.points[0]![1] + 5)).toBeLessThan(1e-9)
  const glyphs = () => ui.all().filter(n => n.props['data-constraint-glyph'] === 'coincident')
  await vi.waitFor(() => expect(glyphs()).toHaveLength(2))
  glyphs()[0]!.props.onPointerdown({ stopPropagation() {}, preventDefault() {} })
  await nextTick()
  expect(glyphs()[0]!.props['aria-pressed']).toBe(true)
  expect(glyphs()[1]!.props['aria-pressed']).toBe(false)
  const withTwo = ui.doc()
  await commandKey(ui, 'Delete')
  await flushClearance()
  expect(profileOf(ui.doc()).curveConstraints).toEqual([{ kind: 'coincident', ref: 'line', point: 0, target: 0 }])
  expect(ui.doc().sketches).toHaveLength(withTwo.sketches.length)
  await ui.click('↶')
  expect(ui.doc()).toEqual(withTwo)
})

it('C7 projects an open arc onto a tilted sketch plane as an arc of an ellipse', async () => {
  const [u, v] = [
    [1, 0, 0],
    [0, 0.6, 0.8],
  ] as [[number, number, number], [number, number, number]]
  const ui = await mount({
    initialDocument: {
      version: 1,
      bodies: [],
      sketches: [
        {
          id: 'tilted',
          name: 'Tilted',
          closed: false,
          points: [
            [0, 0],
            [5, 0],
          ],
          plane: { origin: [0, 0, 0], u, v },
        },
        {
          id: 'arc',
          name: 'Bend source',
          closed: false,
          points: [],
          analytic: { kind: 'arc', center: [0, 0], radius: 5, start: 0, sweep: 90 },
        },
      ],
    },
  })
  await ui.click('Tilted')
  await ui.click('Bend source', true)
  await ui.click(ui.commands().find(c => c.id === 'project-sketch')!.label)
  await vi.waitFor(() => expect(ui.doc().sketches).toHaveLength(3))
  const { analytic, closed, points } = ui.doc().sketches[2]!
  // The arc runs from the axis that both planes share to the shortened one: (0, 5, 0) goes to 3 · v.
  expect([closed, analytic!.kind]).toEqual([false, 'ellipse-arc'])
  expect(points[0]).toEqual([5, 0].map(x => expect.closeTo(x, 12)))
  expect(points.at(-1)).toEqual([0, 3].map(x => expect.closeTo(x, 12)))
  await ui.click('↶')
  expect(ui.doc().curves ?? []).toEqual([])
  expect(ui.doc().sketches).toHaveLength(2)
})

it('C7 coincident is pruned when the referenced circle is deleted', async () => {
  const ui = await mount()
  await ui.click('Profile')
  await ui.click('Sketch dimensions')
  await vi.waitFor(() => expect(ui.all().some(n => n.tag === 'button' && ui.text(n) === 'Add coincident')).toBe(true))
  ui.all()
    .find(n => n.tag === 'select' && n.props['aria-label'] === 'Coincident point')!
    .props['onUpdate:modelValue'](1)
  await nextTick()
  await ui.click('Add coincident')
  await flushClearance()
  await commandKey(ui, 'Escape')
  await ui.click('Circle')
  await commandKey(ui, 'Delete')
  await flushClearance()
  const d = ui.doc()
  expect(d.sketches.some(s => s.id === 'circle')).toBe(false)
  expect(d.sketches.find(s => s.id === 's')!.curveConstraints).toBeUndefined()
})

it('retains geometry and identities through 20 edits, command cancellation, full Undo/Redo and draft reload', async () => {
  const ui = await mount(),
    snapshots = [ui.serialized()]
  for (let cycle = 0; cycle < 5; cycle++)
    for (const command of ['Box', 'New empty group', 'Move selection to group', 'Duplicate']) {
      await ui.click(command)
      snapshots.push(ui.serialized())
    }
  expect(new Set(snapshots).size).toBe(21)
  const final = ui.doc()
  expect(new Set(final.bodies.map(b => b.id)).size).toBe(final.bodies.length)
  await ui.click('Split')
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(final)
  for (let i = 19; i >= 0; i--) {
    await ui.click('↶')
    expect(ui.doc()).toEqual(JSON.parse(snapshots[i]))
  }
  for (let i = 1; i <= 20; i++) {
    await ui.click('↷')
    expect(ui.doc()).toEqual(JSON.parse(snapshots[i]))
  }
  const restored = await mount({}, ui.serialized())
  expect(restored.doc()).toEqual(final)
  expect(restored.all().some(n => n.props.role === 'alert')).toBe(false)
}, 20000)
it('rejects a delayed JSON file instead of replacing newer edits', async () => {
  const ui = await mount(),
    before = ui.serialized()
  let release!: (text: string) => void
  const input = ui.all().find(n => n.tag === 'input' && n.props.accept === '.json,application/json')!
  const importing = input.props.onChange({
    target: {
      files: [{ size: before.length, text: () => new Promise<string>(resolve => (release = resolve)) }],
      value: 'test.json',
    },
  })
  await ui.click('Box')
  const edited = ui.doc()
  release(before)
  await importing
  await nextTick()
  expect(ui.doc()).toEqual(edited)
  expect(ui.all().some(n => n.props.role === 'alert' && ui.text(n).includes('scene changed'))).toBe(false)
})

it('restores hidden, locked and isolated workspace context without changing saved geometry', async () => {
  const ui = await mount()
  await ui.click('New empty group')
  const name = ui.doc().groups![0].name
  await ui.click('Cube')
  await ui.click('Move selection to group')
  await ui.click('Isolate group: ' + name)
  await ui.click('Lock: Cube')
  await ui.click('Hide: Profile')
  const before = ui.doc()
  const restored = await mount({}, ui.serialized(), { ...ui.preferences })
  expect(restored.button('Cube').props.disabled).toBe(true)
  expect(restored.button('Profile').props.disabled).toBe(true)
  expect(restored.button('Exit isolation').props['aria-pressed']).toBe(true)
  expect(restored.button('Active group: ' + name).props['aria-pressed']).toBe(true)
  expect(restored.doc()).toEqual(before)
})
it('renders a read-only section and localized open boundaries for a defective mesh', async () => {
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Body diagnostics')
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'section')).toBe(true)
  expect(ui.text(ui.all()[0])).toContain('Open edges: 0')
  expect(ui.doc()).toEqual(before)
  const sectionBefore = ui.all().find(n => n.props['data-diagnostic'] === 'section')!.props.points
  const normal = (axis: string) => ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Normal ' + axis)!
  normal('X').props['onUpdate:modelValue'](1)
  normal('Z').props['onUpdate:modelValue'](0)
  await flushClearance()
  expect(ui.all().find(n => n.props['data-diagnostic'] === 'section')!.props.points).not.toEqual(sectionBefore)
  normal('X').props['onUpdate:modelValue'](0)
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Section normal must be finite and nonzero')
  expect(ui.text(ui.all()[0])).toContain('Open edges: 0')
  expect(ui.doc()).toEqual(before)
  const broken = structuredClone(before)
  delete broken.bodies[0].brep
  broken.bodies[0].mesh.indices = Array.from(broken.bodies[0].mesh.indices).slice(3) as never
  const other = await mount({ initialDocument: broken })
  await other.click('Cube')
  await other.click('Body diagnostics')
  expect(other.all().some(n => n.props['data-diagnostic'] === 'boundary')).toBe(true)
  expect(other.text(other.all()[0])).toContain('Close the highlighted boundaries')
})
it('measures explicit vertices without creating history or mutating the model', async () => {
  const ui = await mount()
  await ui.click('Box')
  const before = ui.doc()
  await ui.click('Properties')
  await ui.click('Measurements')
  expect(ui.all().some(n => n.props['data-measurement'] === 'distance')).toBe(true)
  expect(
    ui
      .all()
      .filter(n => n.tag === 'output')
      .map(ui.text)
      .join(' '),
  ).toContain('20.000000 mm')
  const input = ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Vertex B')!
  input.props['onUpdate:modelValue'](9999)
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Choose an existing vertex')
  expect(ui.doc()).toEqual(before)
})

it('discards cancelled queued previews and commits only the latest rapid parameter edit', async () => {
  const ui = await mount()
  await ui.click('Profile')
  const before = ui.doc()
  vi.useFakeTimers()
  try {
    await ui.click('Extrude · E')
    await commandKey(ui, 'Escape')
    await vi.advanceTimersByTimeAsync(100)
    await nextTick()
    expect(ui.doc()).toEqual(before)
    expect(ui.all().some(n => n.props.class === 'operation-card')).toBe(false)
    await ui.click('Extrude · E')
    const input = () =>
      ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Dimension at manipulator, mm')!
    input().props['onUpdate:modelValue']('12 mm')
    await nextTick()
    input().props['onUpdate:modelValue']('23 mm')
    await nextTick()
    await vi.advanceTimersByTimeAsync(100)
    await nextTick()
    await ui.click('Apply · Enter')
    expect(inspectPolygonMesh(ui.doc().bodies.at(-1)!.mesh).signedVolumeMm3).toBeCloseTo(2300)
  } finally {
    vi.useRealTimers()
  }
})

it('shows localized non-manifold edges and repair guidance without changing geometry', async () => {
  const source = await mount(),
    document = source.doc()
  delete document.bodies[0].brep
  document.bodies[0].mesh = {
    positions: [0, 0, 0, 10, 0, 0, 0, 10, 0, 0, -10, 0, 0, 0, 10],
    indices: [0, 1, 2, 0, 1, 3, 1, 0, 4],
  } as never
  const ui = await mount({}, stringifyMeshJson(document))
  await ui.click('Cube')
  await ui.click('Body diagnostics')
  expect(ui.all().filter(n => n.props['data-diagnostic'] === 'non-manifold')).toHaveLength(1)
  expect(ui.all().filter(n => n.props['data-diagnostic'] === 'boundary')).toHaveLength(6)
  expect(ui.text(ui.all()[0])).toContain('Remove extra faces or separate shells')
  expect(ui.doc()).toEqual(document)
})
it('marks a fully collapsed triangle even when its outline has zero length', async () => {
  const source = await mount(),
    document = source.doc()
  delete document.bodies[0].brep
  document.bodies[0].mesh = { positions: [0, 0, 0, 0, 0, 0, 0, 0, 0], indices: [0, 1, 2] } as never
  const ui = await mount({}, stringifyMeshJson(document))
  await ui.click('Cube')
  await ui.click('Body diagnostics')
  expect(ui.all().filter(n => n.props['data-diagnostic'] === 'degenerate-marker')).toHaveLength(1)
  expect(ui.text(ui.all()[0])).toContain('Remove or rebuild them')
})

it.each(['Sweep', 'NURBS loft'])(
  'previews %s, cancels and restores its native surface through undo/redo',
  async command => {
    const a = createSolidNurbsCurve('a'),
      b = createSolidNurbsCurve('b')
    a.name = 'Profile curve'
    b.name = 'Path curve'
    b.curve.controlPoints = b.curve.controlPoints.map(([x, y, z]) => [z, x, y + 10])
    const seed = { version: 1, sketches: [], bodies: [], curves: [a, b] }
    const ui = await mount({}, JSON.stringify(seed))
    await ui.click('Profile curve')
    await ui.click('Path curve', true)
    const before = ui.doc()
    await ui.click(command)
    expect(ui.all().some(n => n.tag === 'polygon' && Number(n.props['fill-opacity']) === 0.45)).toBe(true)
    expect(ui.all().some(n => String(n.props.class).includes('nurbs-card'))).toBe(false)
    expect(ui.doc()).toEqual(before)
    await commandKey(ui, 'Escape')
    expect(ui.doc()).toEqual(before)
    await ui.click(command)
    await commandKey(ui, 'Enter')
    const after = ui.doc()
    expect(after.surfaces).toHaveLength(1)
    expect(after.curves).toEqual(before.curves)
    await ui.click('↶')
    expect(ui.doc()).toEqual(before)
    await ui.click('↷')
    expect(ui.doc()).toEqual(after)
    const restored = await mount({}, ui.serialized())
    expect(restored.doc()).toEqual(after)
  },
)

it('shows sampled boundary gaps and keeps the document unchanged', async () => {
  await geometryKernel.warmGeometryKernel()
  const make = (id: string, x: number) => ({
    id,
    name: id,
    surface: {
      degreeU: 1,
      degreeV: 1,
      knotsU: [0, 0, 1, 1],
      knotsV: [0, 0, 1, 1],
      controlPoints: [
        [
          [x, 0, 0],
          [x, 10, 0],
        ],
        [
          [x + 10, 0, 0],
          [x + 10, 10, 0],
        ],
      ],
      weights: [
        [1, 1],
        [1, 1],
      ],
    },
    segmentsU: 4,
    segmentsV: 4,
  })
  const seed = { version: 1, sketches: [], bodies: [], surfaces: [make('Surface A', 0), make('Surface B', 10.25)] }
  const ui = await mount({}, JSON.stringify(seed))
  await ui.click('Surface A')
  await ui.click('Surface B', true)
  const before = ui.doc()
  await ui.click('Inspect surface boundary')
  expect(ui.text(ui.all()[0])).toContain('Maximum gap: 0.250000')
  expect(ui.text(ui.all()[0])).toContain('Tolerance not confirmed')
  expect(ui.all().filter(n => n.props['data-boundary-inspection'])).toHaveLength(2)
  expect(ui.doc()).toEqual(before)
})

it('requires the reduction error bound before committing and preserves the curve identity', async () => {
  await geometryKernel.warmGeometryKernel()
  const curve = createSolidNurbsCurve('line')
  curve.name = 'Reducible curve'
  curve.curve.controlPoints = [
    [0, 0, 0],
    [1, 0, 0],
    [2, 0, 0],
    [3, 0, 0],
  ]
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves: [curve] }))
  await ui.click('Reducible curve')
  const before = ui.doc()
  await ui.click('Reduce curve degree')
  expect(ui.text(ui.all()[0])).toContain('Deviation upper bound: 0 mm')
  expect(ui.all().some(n => n.props['data-preview'] === 'curve-reduction')).toBe(true)
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Enter')
  expect(ui.doc().curves![0].id).toBe('line')
  expect(ui.doc().curves![0].curve.degree).toBe(1)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})
it('refuses a curve reduction outside tolerance without adding an undo entry', async () => {
  await geometryKernel.warmGeometryKernel()
  const curve = createSolidNurbsCurve('curved')
  curve.name = 'Curved input'
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves: [curve] }))
  await ui.click('Curved input')
  const before = ui.doc()
  await ui.click('Reduce curve degree')
  expect(ui.text(ui.all()[0])).toContain('Deviation exceeds the tolerance')
  expect(ui.all().some(n => n.props['data-preview'] === 'curve-reduction')).toBe(false)
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  expect(ui.button('↶').props.disabled).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
})
it('previews surface degree reduction on both axes and supports cancel and undo', async () => {
  await geometryKernel.warmGeometryKernel()
  const surface = {
    degreeU: 2,
    degreeV: 2,
    knotsU: [0, 0, 0, 1, 1, 1],
    knotsV: [0, 0, 0, 1, 1, 1],
    controlPoints: Array.from({ length: 3 }, (_, i) => Array.from({ length: 3 }, (_, j) => [i, j, 0])),
    weights: Array.from({ length: 3 }, () => [1, 1, 1]),
  }
  const seed = {
    version: 1,
    sketches: [],
    bodies: [],
    surfaces: [{ id: 'plane', name: 'Plane', surface, segmentsU: 4, segmentsV: 4 }],
  }
  const ui = await mount({}, JSON.stringify(seed))
  await ui.click('Plane')
  const before = ui.doc()
  await ui.click('Reduce surface degree')
  const upper = ui.text(ui.all()[0]).match(/Deviation upper bound: ([\d.eE+-]+) mm/)
  expect(upper).not.toBeNull()
  expect(Number(upper![1])).toBeGreaterThanOrEqual(0)
  expect(Number(upper![1])).toBeLessThan(1e-12)
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Reduce surface degree')
  const direction = ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Direction')!
  direction.props['onUpdate:modelValue']('v')
  await flushClearance()
  await commandKey(ui, 'Enter')
  expect(ui.doc().surfaces![0].surface.degreeV).toBe(1)
  expect(ui.doc().surfaces![0].surface.degreeU).toBe(2)
  expect(ui.doc().surfaces![0].id).toBe('plane')
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})
it.each([false, true])(
  'previews and commits a four-boundary patch (rational=%s) with undo and immutable inputs',
  async rational => {
    await geometryKernel.warmGeometryKernel()
    const points = rational
      ? [
          [
            [1, 0, 0],
            [1, 1, 0],
            [0, 1, 0],
          ],
          [
            [1, 0, 2],
            [1, 1, 2],
            [0, 1, 2],
          ],
          [
            [1, 0, 0],
            [1, 0, 2],
          ],
          [
            [0, 1, 0],
            [0, 1, 2],
          ],
        ]
      : [
          [
            [0, 0, 0],
            [2, 0, 0],
          ],
          [
            [0, 2, 0],
            [2, 2, 0],
          ],
          [
            [0, 0, 0],
            [0, 2, 0],
          ],
          [
            [2, 0, 0],
            [2, 2, 0],
          ],
        ]
    const curves = points.map((controlPoints, i) => ({
      id: 'edge' + i,
      name: ['Bottom', 'Top', 'Left', 'Right'][i],
      curve: {
        degree: controlPoints.length - 1,
        knots: [...Array(controlPoints.length).fill(0), ...Array(controlPoints.length).fill(1)],
        controlPoints,
        weights: controlPoints.length === 3 ? [1, Math.SQRT1_2, 1] : [1, 1],
      },
    }))
    const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves }))
    for (let i = 0; i < 4; i++) await ui.click(curves[i].name, i > 0)
    const before = ui.doc()
    await ui.click('Coons patch')
    expect(ui.doc()).toEqual(before)
    expect(ui.text(ui.all()[0])).toContain('Bottom · vMin')
    expect(ui.all().some(n => n.tag === 'polygon' && Number(n.props['fill-opacity']) === 0.45)).toBe(true)
    await commandKey(ui, 'Escape')
    expect(ui.doc()).toEqual(before)
    await ui.click('Coons patch')
    await commandKey(ui, 'Enter')
    expect(ui.doc().surfaces).toHaveLength(1)
    expect(ui.doc().curves).toEqual(before.curves)
    await ui.click('↶')
    expect(ui.doc()).toEqual(before)
    // Two complete rational Coons previews include construction and tessellation.
  },
  60_000,
)
it('repeats the chosen surface input roles after swapping profile and path', async () => {
  await geometryKernel.warmGeometryKernel()
  const a = createSolidNurbsCurve('a'),
    b = createSolidNurbsCurve('b')
  a.name = 'Profile input'
  b.name = 'Path input'
  b.curve.controlPoints = b.curve.controlPoints.map(([x, y, z]) => [z, x, y + 10])
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves: [a, b] }))
  await ui.click('Profile input')
  await ui.click('Path input', true)
  await ui.click('Sweep')
  await ui.click('Reverse input order')
  await commandKey(ui, 'Enter')
  const surface = ui.doc().surfaces![0].surface
  await ui.click('Repeat · Shift R')
  await commandKey(ui, 'Enter')
  expect(ui.doc().surfaces).toHaveLength(2)
  expect(ui.doc().surfaces![1].surface).toEqual(surface)
})

it('rebuilds a straight curve with preview, cancel, apply and undo', async () => {
  await geometryKernel.warmGeometryKernel()
  const curve = createSolidNurbsCurve('rebuild')
  curve.name = 'Rebuild input'
  curve.curve.controlPoints = [
    [0, 0, 0],
    [1, 0, 0],
    [2, 0, 0],
    [3, 0, 0],
  ]
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves: [curve] }))
  await ui.click('Rebuild input')
  const before = ui.doc()
  await ui.click('Rebuild curve')
  expect(ui.text(ui.all()[0])).toContain('Control points')
  expect(ui.all().some(n => n.props['data-preview'] === 'curve-reduction')).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Rebuild curve')
  await commandKey(ui, 'Enter')
  expect(ui.doc().curves![0].id).toBe('rebuild')
  expect(ui.doc().curves![0].curve.controlPoints).toHaveLength(6)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('refuses a rebuild outside tolerance and reuses accepted degree and control count', async () => {
  await geometryKernel.warmGeometryKernel()
  const curve = createSolidNurbsCurve('rebuild-parameters')
  curve.name = 'Rebuild parameters'
  curve.curve = {
    degree: 2,
    knots: [2, 2, 2, 5, 5, 5],
    controlPoints: [
      [0, 0, 0],
      [1, 2, 0],
      [2, 0, 0],
    ],
    weights: [1, 1, 1],
  }
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves: [curve] }))
  await ui.click(curve.name)
  const before = ui.doc()
  await ui.click('Rebuild curve')
  const set = async (label: string, value: number) => {
    const input = ui
      .all()
      .find(
        n =>
          n.tag === 'input' &&
          n.parent &&
          ui.text(n.parent.tag === 'span' ? n.parent.parent! : n.parent).startsWith(label) &&
          n.props['onUpdate:modelValue'],
      )!
    expect(input).toBeTruthy()
    input.props['onUpdate:modelValue'](value)
    await flushClearance()
  }
  await set('Control points', 2)
  expect(ui.text(ui.all()[0])).toContain('Deviation exceeds the tolerance')
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  expect(ui.button('↶').props.disabled).toBe(true)
  await set('Target degree', 3)
  await set('Control points', 6)
  expect(ui.all().some(n => n.props['data-preview'] === 'curve-reduction')).toBe(true)
  await commandKey(ui, 'Enter')
  expect(ui.doc().curves![0].curve.degree).toBe(3)
  expect(ui.doc().curves![0].curve.controlPoints).toHaveLength(6)
  const accepted = ui.doc()
  await ui.click('Repeat · Shift R')
  expect(ui.text(ui.all()[0])).toContain('Control points')
  await commandKey(ui, 'Enter')
  expect(ui.doc().curves![0].curve.controlPoints).toHaveLength(6)
  await commandKey(ui, 'Escape')
  const restored = await mount({}, JSON.stringify(accepted))
  expect(restored.doc()).toEqual(accepted)
})

it('previews a surface rebuild and preserves the original through cancel and undo', async () => {
  await geometryKernel.warmGeometryKernel()
  const surface = {
    degreeU: 2,
    degreeV: 2,
    knotsU: [0, 0, 0, 1, 1, 1],
    knotsV: [0, 0, 0, 1, 1, 1],
    controlPoints: Array.from({ length: 3 }, (_, i) => Array.from({ length: 3 }, (_, j) => [i, j, 0])),
    weights: Array.from({ length: 3 }, () => [1, 1, 1]),
  }
  const ui = await mount(
    {},
    JSON.stringify({
      version: 1,
      sketches: [],
      bodies: [],
      surfaces: [{ id: 'surface-rebuild', name: 'Surface rebuild input', surface, segmentsU: 4, segmentsV: 4 }],
    }),
  )
  await ui.click('Surface rebuild input')
  const before = ui.doc()
  await ui.click('Rebuild surface')
  expect(ui.all().some(n => n.tag === 'polygon' && Number(n.props['fill-opacity']) === 0.45)).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Rebuild surface')
  const direction = ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Direction')!
  direction.props['onUpdate:modelValue']('v')
  await flushClearance()
  await commandKey(ui, 'Enter')
  const out = ui.doc().surfaces![0]
  expect(out.id).toBe('surface-rebuild')
  expect(out.surface.controlPoints).toHaveLength(3)
  expect(out.surface.controlPoints[0]).toHaveLength(6)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('keeps a surface rebuild outside tolerance out of the document and undo history', async () => {
  await geometryKernel.warmGeometryKernel()
  const surface = {
    degreeU: 2,
    degreeV: 2,
    knotsU: [0, 0, 0, 1, 1, 1],
    knotsV: [0, 0, 0, 1, 1, 1],
    controlPoints: Array.from({ length: 3 }, (_, i) =>
      Array.from({ length: 3 }, (_, j) => [i, j, i === 1 && j === 1 ? 1 : 0]),
    ),
    weights: Array.from({ length: 3 }, () => [1, 1, 1]),
  }
  const ui = await mount(
    {},
    JSON.stringify({
      version: 1,
      sketches: [],
      bodies: [],
      surfaces: [{ id: 'bump-rebuild', name: 'Bump rebuild', surface, segmentsU: 4, segmentsV: 4 }],
    }),
  )
  await ui.click('Bump rebuild')
  const before = ui.doc()
  await ui.click('Rebuild surface')
  const controls = ui
    .all()
    .find(
      n =>
        n.tag === 'input' &&
        n.parent &&
        ui.text(n.parent).startsWith('Control points') &&
        n.props['onUpdate:modelValue'],
    )!
  controls.props['onUpdate:modelValue'](2)
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Deviation exceeds the tolerance')
  expect(ui.all().some(n => n.tag === 'polygon' && Number(n.props['fill-opacity']) === 0.45)).toBe(false)
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  expect(ui.button('↶').props.disabled).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
})

it('fits small NURBS geometry at its actual scale and focuses only the selected curve', async () => {
  await geometryKernel.warmGeometryKernel()
  const curves = [0, 100].map((offset, i) => ({
    id: 'fit' + i,
    name: 'Fit curve ' + i,
    curve: {
      degree: 1,
      knots: [0, 0, 1, 1],
      controlPoints: [
        [offset, 0, 0],
        [offset + 2, 0, 0],
      ],
      weights: [1, 1],
    },
  }))
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves }))
  await ui.click('Fit')
  const entire = Number(ui.svg().props.viewBox.split(' ')[2])
  expect(entire).toBeGreaterThan(100)
  await ui.click('Fit curve 0')
  const before = ui.doc()
  await ui.click('Focus selection')
  const focused = Number(ui.svg().props.viewBox.split(' ')[2])
  expect(focused).toBeLessThan(4)
  expect(focused).toBeGreaterThan(0.1)
  expect(ui.doc()).toEqual(before)
})

it('shows display-mesh clearance witnesses without modifying the document', async () => {
  await geometryKernel.warmGeometryKernel()
  const body = (id: string, min: number[], max: number[]) => {
    const brep = createBrepBox(min, max)
    return { id, name: id, brep, mesh: tessellateNurbsBrep(brep, 1) }
  }
  const ui = await mount(
    {},
    stringifyMeshJson({
      version: 1,
      sketches: [],
      bodies: [body('Clearance A', [0, 0, 0], [10, 10, 10]), body('Clearance B', [13, 0, 0], [23, 10, 10])],
    }),
  )
  await ui.click('Clearance A')
  const before = ui.doc()
  await ui.click('Measure vertices / edge')
  await ui.click('Body mesh clearance')
  expect(ui.text(ui.all()[0])).toContain('Choose a different body B.')
  const target = ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Body B')!
  target.props['onUpdate:modelValue']('Clearance B')
  await nextTick()
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Clearance: 3.000000 mm')
  expect(ui.text(ui.all()[0])).toContain('B-rep accuracy is limited by tessellation')
  expect(ui.all().some(n => n.props['data-measurement'] === 'clearance')).toBe(true)
  expect(ui.all().some(n => n.props['data-measurement'] === 'distance')).toBe(false)
  expect(ui.doc()).toEqual(before)
  await ui.click('Scene')
  await ui.click('Clearance B', true)
  await ui.click('Two-body mesh clearance')
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Clearance: 3.000000 mm')
  expect(ui.doc()).toEqual(before)
})

it('shows a tiny contained overlap without a false clearance or a rounded zero volume', async () => {
  await geometryKernel.warmGeometryKernel()
  const body = (id: string, min: number[], max: number[]) => {
    const brep = createBrepBox(min, max)
    return { id, name: id, brep, mesh: tessellateNurbsBrep(brep, 1) }
  }
  const ui = await mount(
    {},
    stringifyMeshJson({
      version: 1,
      sketches: [],
      bodies: [
        body('Tiny outer', [0, 0, 0], [0.01, 0.01, 0.01]),
        body('Tiny inner', [0.001, 0.001, 0.001], [0.0011, 0.0011, 0.0011]),
      ],
    }),
  )
  await ui.click('Tiny outer')
  await ui.click('Tiny inner', true)
  const before = ui.doc()
  await ui.click('Two-body mesh clearance')
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Clearance: 0.000000 mm')
  expect(ui.text(ui.all()[0])).toContain('Overlap: 1.000e-12 mm³')
  expect(ui.all().some(n => n.props['data-measurement'] === 'clearance')).toBe(false)
  expect(ui.doc()).toEqual(before)
})

it('ignores late clearance replies after the target changes', async () => {
  await geometryKernel.warmGeometryKernel()
  let finish!: (value: unknown) => void
  clearanceWorkerRun.mockImplementationOnce(
    () =>
      new Promise(resolve => {
        finish = resolve
      }),
  )
  const body = (id: string, min: number[], max: number[]) => {
    const brep = createBrepBox(min, max)
    return { id, name: id, brep, mesh: tessellateNurbsBrep(brep, 1) }
  }
  const ui = await mount(
    {},
    stringifyMeshJson({
      version: 1,
      sketches: [],
      bodies: [body('Async A', [0, 0, 0], [1, 1, 1]), body('Async B', [4, 0, 0], [5, 1, 1])],
    }),
  )
  await ui.click('Async A')
  await ui.click('Async B', true)
  const before = ui.doc()
  await ui.click('Two-body mesh clearance')
  expect(ui.text(ui.all()[0])).toContain('Computing clearance…')
  expect(clearanceWorkerRun.mock.calls[0][0].bodies[0]).not.toHaveProperty('brep')
  const target = ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Body B')!
  target.props['onUpdate:modelValue']('Async A')
  await nextTick()
  finish([
    {
      a: 'Async A',
      b: 'Async B',
      gapMm: 999,
      overlapMm3: 0,
      closestPoints: [
        [0, 0, 0],
        [999, 0, 0],
      ],
      displayMeshOnly: true,
    },
  ])
  await Promise.resolve()
  await nextTick()
  await Promise.resolve()
  await nextTick()
  expect(ui.text(ui.all()[0])).toContain('Choose a different body B.')
  expect(ui.text(ui.all()[0])).not.toContain('999.000000')
  expect(ui.all().some(n => n.props['data-measurement'] === 'clearance')).toBe(false)
  expect(ui.doc()).toEqual(before)
})

it('creates, places, updates and detaches a linked instance with undo', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Create linked instance')
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Create linked instance')
  await commandKey(ui, 'Enter')
  const instance = ui.doc().bodies.find(b => b.instance)!
  expect(instance.instance!.sourceId).toBe('b')
  await ui.click('Place instance')
  quantityField(ui, 'X').props['onUpdate:modelValue']('20')
  await flushClearance()
  await commandKey(ui, 'Enter')
  expect(ui.doc().bodies.find(b => b.id === instance.id)!.instance!.matrix[0][3]).toBe(20)
  await ui.click('Select instance source')
  await ui.click('Transform selection')
  quantityField(ui, 'X').props['onUpdate:modelValue']('5')
  await flushClearance()
  expect(
    new Set(
      ui
        .all()
        .filter(n => n.props['data-preview-body'])
        .map(n => n.props['data-preview-body']),
    ),
  ).toEqual(new Set(['b', instance.id]))
  await commandKey(ui, 'Enter')
  const linked = ui.doc().bodies.find(b => b.id === instance.id)!
  expect(Math.max(...Array.from(linked.mesh.positions).filter((_, i) => i % 3 === 0))).toBe(35)
  await ui.click(instance.name)
  await ui.click('Make independent')
  expect(ui.doc().bodies.find(b => b.id === instance.id)!.instance).toBeUndefined()
  await ui.click('↶')
  expect(ui.doc().bodies.find(b => b.id === instance.id)!.instance!.sourceId).toBe('b')
})

it('creates a linked instance array by step from the palette with undo and redo', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Linked instance array')
  expect(ui.doc()).toEqual(before)
  quantityField(ui, 'Count').props['onUpdate:modelValue']('3')
  quantityField(ui, 'Step').props['onUpdate:modelValue']('15')
  await flushClearance()
  await commandKey(ui, 'Enter')
  const copies = ui.doc().bodies.filter(b => b.instance)
  expect(copies.map(b => [b.instance!.sourceId, b.instance!.matrix[0][3]])).toEqual([
    ['b', 15],
    ['b', 30],
  ])
  await ui.click('↶')
  expect(ui.doc().bodies.filter(b => b.instance)).toHaveLength(0)
  await ui.click('↷')
  expect(ui.doc().bodies.filter(b => b.instance)).toHaveLength(2)
})

it('C8 acceptance: flange with a hole array and fastener instances along a NURBS bolt circle', async () => {
  await geometryKernel.warmGeometryKernel()
  const body = (id: string, name: string, brep: ReturnType<typeof createBrepCylinder>) => {
    const built = tessellateNurbsBrep(brep, 2)
    return { id, name, brep, mesh: { positions: built.positions, indices: built.indices } }
  }
  const at20 = [
    [1, 0, 0, 20],
    [0, 1, 0, 0],
    [0, 0, 1, 0],
    [0, 0, 0, 1],
  ]
  const circle = {
    id: 'bolt-circle',
    name: 'Bolt circle',
    curve: {
      degree: 2,
      knots: [0, 0, 0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1, 1, 1],
      controlPoints: [
        [1, 0, 0],
        [1, 1, 0],
        [0, 1, 0],
        [-1, 1, 0],
        [-1, 0, 0],
        [-1, -1, 0],
        [0, -1, 0],
        [1, -1, 0],
        [1, 0, 0],
      ].map(p => p.map(v => v * 20)),
      weights: Array.from({ length: 9 }, (_, i) => (i % 2 ? Math.SQRT1_2 : 1)),
    },
  }
  const seed: DirectDocument = {
    version: 1,
    sketches: [],
    curves: [circle],
    bodies: [
      body('flange', 'Flange', createBrepTube(30, 10, 6)),
      body('hole', 'Hole cutter', transformNurbsBrep(createBrepCylinder(2, 6), at20)),
      body('bolt', 'Bolt', transformNurbsBrep(createBrepCylinder(1.8, 10), at20)),
    ],
  }
  const ui = await mount({ seedDocument: seed })
  await flushClearance()
  const flange = ui.doc().bodies.find(b => b.id === 'flange')
  const expected = [1, 2, 3, 4, 5].map(k => [20 * Math.cos((k * Math.PI) / 3) - 20, 20 * Math.sin((k * Math.PI) / 3)])
  const placed = (sourceId: string) =>
    ui
      .doc()
      .bodies.filter(b => b.instance?.sourceId === sourceId)
      .map(b => [b.instance!.matrix[0][3], b.instance!.matrix[1][3]])
  const array = async (name: string) => {
    await ui.click(name)
    await ui.click('Bolt circle', true)
    await ui.click('Linked instance array')
    quantityField(ui, 'Count').props['onUpdate:modelValue']('6')
    await flushClearance()
    await commandKey(ui, 'Enter')
  }
  await array('Hole cutter')
  const holes = placed('hole')
  expect(holes).toHaveLength(5)
  holes.forEach((h, i) => {
    expect(h[0]).toBeCloseTo(expected[i][0], 1)
    expect(h[1]).toBeCloseTo(expected[i][1], 1)
  })
  await array('Bolt')
  const bolts = placed('bolt')
  expect(bolts).toEqual(holes)
  expect(ui.doc().bodies.find(b => b.id === 'flange')).toEqual(flange)
  await ui.click('↶')
  expect(placed('bolt')).toHaveLength(0)
  expect(placed('hole')).toEqual(holes)
  await ui.click('↷')
  expect(placed('bolt')).toEqual(bolts)
  const beforeCut = ui.doc(),
    cutters = beforeCut.bodies.filter(b => b.id === 'hole' || b.instance?.sourceId === 'hole')
  const { applySolidBoolean } = await import('../src/kernel/solidBoolean')
  expect(() =>
    applySolidBoolean(beforeCut, { operation: 'difference', a: ['flange'], b: ['hole'], segments: 2, ru: false }),
  ).toThrow(expect.objectContaining({ code: 'DIRECT_BOOLEAN_INSTANCE_SOURCE' }))
  const fromInstance = applySolidBoolean(beforeCut, {
    operation: 'difference',
    a: [cutters[1].id],
    b: ['bolt', ...beforeCut.bodies.filter(b => b.instance?.sourceId === 'bolt').map(b => b.id)],
    segments: 2,
    ru: false,
  })
  expect(fromInstance.document.bodies.find(b => b.id === cutters[1].id)!.instance).toBeUndefined()
  const volume = (m: { positions: ArrayLike<number>; indices: ArrayLike<number> }) => {
    let v = 0
    const p = m.positions,
      ix = m.indices
    for (let i = 0; i < ix.length; i += 3) {
      const [a, b, c] = [ix[i] * 3, ix[i + 1] * 3, ix[i + 2] * 3]
      v +=
        p[a] * (p[b + 1] * p[c + 2] - p[b + 2] * p[c + 1]) -
        p[a + 1] * (p[b] * p[c + 2] - p[b + 2] * p[c]) +
        p[a + 2] * (p[b] * p[c + 1] - p[b + 1] * p[c])
    }
    return Math.abs(v) / 6
  }
  await ui.click('Flange')
  for (const c of cutters) await ui.click(c.name, true)
  await ui.click('Subtract: A − B')
  await flushClearance()
  await commandKey(ui, 'Enter')
  const cut = ui.doc(),
    drilled = cut.bodies.find(b => b.id === 'flange')!
  expect(cut.bodies.some(b => b.id === 'hole' || b.instance?.sourceId === 'hole')).toBe(false)
  expect(placed('bolt')).toEqual(bolts)
  expect(drilled.brep!.faces.length - flange!.brep!.faces.length).toBe(6 * 4)
  const exact = (b: DirectBody) => volume(tessellateNurbsBrep(b.brep!, 16))
  const removed = exact(flange!) - exact(drilled),
    hole = exact(beforeCut.bodies.find(b => b.id === 'hole')!)
  expect(removed / (6 * hole)).toBeCloseTo(1, 2)
  await ui.click('↶')
  expect(ui.doc()).toEqual(beforeCut)
})

it('refuses direct instance geometry edits and source edits affecting a locked instance', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Create linked instance')
  await commandKey(ui, 'Enter')
  const instance = ui.doc().bodies.find(b => b.instance)!,
    before = ui.doc()
  await ui.click('Split')
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('Edit the source or detach the instance')
  await commandKey(ui, 'Escape')
  await ui.click('Lock: ' + instance.name)
  await ui.click('Cube')
  await ui.click('Transform selection')
  quantityField(ui, 'X').props['onUpdate:modelValue']('5')
  await flushClearance()
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('Object is locked')
})

it('previews and applies instance rotation and scale without detaching the source', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Create linked instance')
  await commandKey(ui, 'Enter')
  const before = ui.doc(),
    instance = before.bodies.find(b => b.instance)!
  await ui.click('Transform instance')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(ui.text(ui.all()[0])).toContain('Set an offset, rotation or scale.')
  quantityField(ui, 'Rotation, °').props['onUpdate:modelValue']('90')
  quantityField(ui, 'Scale').props['onUpdate:modelValue']('2')
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Transform instance')
  quantityField(ui, 'Rotation, °').props['onUpdate:modelValue']('90')
  quantityField(ui, 'Scale').props['onUpdate:modelValue']('2')
  await flushClearance()
  await commandKey(ui, 'Enter')
  const body = ui.doc().bodies.find(b => b.id === instance.id)!
  expect(body.instance!.sourceId).toBe('b')
  expect(body.instance!.matrix[0][1]).toBeCloseTo(-2, 10)
  expect(body.instance!.matrix[1][0]).toBeCloseTo(2, 10)
  expect(ui.doc().bodies.find(b => b.id === 'b')).toEqual(before.bodies.find(b => b.id === 'b'))
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc().bodies.find(b => b.id === instance.id)!.instance).toEqual(body.instance)
})

it('persists compact linked instances and restores their displayed geometry on reload', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Create linked instance')
  await commandKey(ui, 'Enter')
  const document = ui.doc(),
    text = ui.serialized(),
    wire = JSON.parse(text),
    linked = wire.bodies.find((body: DirectBody) => body.instance)
  expect(linked.mesh).toBeUndefined()
  expect(linked.brep).toBeUndefined()
  const restored = await mount({}, text)
  expect(restored.doc()).toEqual(document)
  await restored.click(linked.name)
  await restored.click('Make independent')
  const independent = JSON.parse(restored.serialized()).bodies.find((body: DirectBody) => body.id === linked.id)
  expect(independent.instance).toBeUndefined()
  expect(independent.mesh.positions.length).toBeGreaterThan(0)
})

it.each(['move', 'rotate', 'scale'])('keeps source linkage when the instance gizmo performs %s', async kind => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Create linked instance')
  await commandKey(ui, 'Enter')
  await ui.click('Gizmo: ' + kind)
  const before = ui.doc(),
    instance = before.bodies.find(b => b.instance)!,
    svg = ui.svg()
  const handle = () =>
    ui
      .all(svg)
      .find(n =>
        kind === 'rotate'
          ? n.tag === 'polyline' && n.props.onPointerdown && n.props.stroke === '#ff7777'
          : n.tag === 'g' && n.props.onPointerdown && n.children.some(c => c.tag === 'line'),
      )!
  await ui.pointer(handle(), 0, 0)
  svg.props.onPointermove({ ...ui.event(svg, 20, 30), altKey: true })
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.pointer(handle(), 0, 0)
  svg.props.onPointermove({ ...ui.event(svg, 20, 30), altKey: true })
  svg.props.onPointerup({ ...ui.event(svg, 20, 30), altKey: true })
  await flushClearance()
  const edited = ui.doc().bodies.find(b => b.id === instance.id)!
  expect(edited.instance!.sourceId).toBe('b')
  expect(edited.instance!.matrix).not.toEqual(instance.instance!.matrix)
  expect(ui.doc().bodies.find(b => b.id === 'b')).toEqual(before.bodies.find(b => b.id === 'b'))
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('moves a source and linked instance together once through the shared transform command', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Create linked instance')
  await commandKey(ui, 'Enter')
  const before = ui.doc(),
    instance = before.bodies.find(body => body.instance)!
  await ui.click('Cube', true)
  await ui.click('Transform selection')
  quantityField(ui, 'X').props['onUpdate:modelValue']('5')
  await flushClearance()
  await commandKey(ui, 'Enter')
  const after = ui.doc(),
    maxX = (body: DirectBody) => Math.max(...Array.from(body.mesh.positions as number[]).filter((_, i) => i % 3 === 0))
  expect(maxX(after.bodies.find(body => body.id === 'b'))).toBe(15)
  expect(maxX(after.bodies.find(body => body.id === instance.id))).toBe(25)
  expect(after.bodies.find(body => body.id === instance.id)!.instance!.sourceId).toBe('b')
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(after)
})

it('duplicates a source-instance pair with the copied instance linked to the copied source', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Create linked instance')
  await commandKey(ui, 'Enter')
  const before = ui.doc()
  await ui.click('Cube', true)
  await ui.click('Duplicate')
  const after = ui.doc(),
    copiedSource = after.bodies.find(body => body.name === 'Cube · copy')!,
    copiedInstance = after.bodies.find(body => body.name === 'Cube · instance · copy')!
  expect(after.bodies).toHaveLength(before.bodies.length + 2)
  expect(copiedInstance.instance!.sourceId).toBe(copiedSource.id)
  const xs = Array.from(copiedInstance.mesh.positions).filter((_, i) => i % 3 === 0)
  expect(Math.min(...xs)).toBe(20)
  expect(Math.max(...xs)).toBe(30)
  for (const original of before.bodies) expect(after.bodies.find(body => body.id === original.id)).toEqual(original)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('saves and reloads a document larger than the localStorage draft quota', async () => {
  await geometryKernel.warmGeometryKernel()
  vi.stubGlobal('indexedDB', new IDBFactory())
  const { solidDraftSnapshotId, readSolidDraftSnapshot } = await import('../src/kernel/solidDraftStore')
  const seed: DirectDocument = {
    version: 1,
    sketches: [],
    bodies: [
      {
        ...extrudeDirectSketch(
          {
            id: 'p',
            name: 'Big draft body',
            closed: true,
            points: [
              [0, 0],
              [2, 0],
              [2, 3],
              [0, 3],
            ],
          },
          4,
          'large-body',
        ),
      },
    ],
    groups: Array.from({ length: 60 }, (_, i) => ({ name: `Group ${i}`, source: ' '.repeat(70000) })),
  }
  const ui = await mount({ seedDocument: seed })
  await vi.waitFor(() => expect(solidDraftSnapshotId(ui.serialized())).not.toBeNull())
  const marker = ui.serialized(),
    text = await readSolidDraftSnapshot(marker)
  expect(JSON.parse(text).bodies[0].id).toBe('large-body')
  const restored = await mount({}, marker)
  await vi.waitFor(() => expect(restored.text(restored.all()[0])).not.toContain('Restoring geometry…'))
  await restored.click(seed.bodies[0].name)
  await restored.click('Transform selection')
  quantityField(restored, 'X').props['onUpdate:modelValue']('5')
  await flushClearance()
  await commandKey(restored, 'Enter')
  await vi.waitFor(() => expect(restored.serialized()).not.toBe(marker))
  const edited = JSON.parse(await readSolidDraftSnapshot(restored.serialized()))
  expect(Math.min(...edited.bodies[0].mesh.positions.filter((_: number, i: number) => i % 3 === 0))).toBe(5)
  await expect(readSolidDraftSnapshot(marker)).rejects.toThrow('missing')
}, 30000)

it('does not publish a delayed large draft after undo saves a newer small state', async () => {
  await geometryKernel.warmGeometryKernel()
  vi.stubGlobal('indexedDB', new IDBFactory())
  const store = await import('../src/kernel/solidDraftStore')
  const seed: DirectDocument = {
    version: 1,
    sketches: [],
    bodies: [],
    groups: Array.from({ length: 60 }, (_, i) => ({ name: `Group ${i}`, source: ' '.repeat(70000) })),
  }
  const marker = await store.writeSolidDraftSnapshot(stringifyMeshJson(seed))
  let finish!: (value: string) => void
  const spy = vi.spyOn(store, 'writeSolidDraftSnapshot').mockImplementationOnce(
    () =>
      new Promise(resolve => {
        finish = resolve
      }),
  )
  try {
    const ui = await mount({ seedDocument: seed })
    const prior = ui.serialized()
    expect(spy).toHaveBeenCalledOnce()
    await ui.click('↶')
    const restored = ui.serialized()
    expect(restored).toBe(prior)
    finish(marker)
    await vi.waitFor(async () => {
      await expect(store.readSolidDraftSnapshot(marker)).rejects.toThrow('missing')
    })
    expect(ui.serialized()).toBe(restored)
  } finally {
    spy.mockRestore()
  }
})

it('retains the last durable draft when the next IndexedDB write fails', async () => {
  await geometryKernel.warmGeometryKernel()
  vi.stubGlobal('indexedDB', new IDBFactory())
  const store = await import('../src/kernel/solidDraftStore')
  const seed: DirectDocument = {
    version: 1,
    sketches: [],
    bodies: [],
    groups: Array.from({ length: 60 }, (_, i) => ({ name: `Group ${i}`, source: ' '.repeat(70000) })),
  }
  const ui = await mount({ seedDocument: seed })
  await vi.waitFor(() => expect(store.solidDraftSnapshotId(ui.serialized())).not.toBeNull())
  const marker = ui.serialized(),
    saved = await store.readSolidDraftSnapshot(marker)
  const spy = vi.spyOn(store, 'writeSolidDraftSnapshot').mockRejectedValueOnce(Error('quota exceeded'))
  try {
    await ui.click('Box')
    await vi.waitFor(() => expect(ui.text(ui.all()[0])).toContain('quota exceeded'))
    expect(ui.serialized()).toBe(marker)
    expect(await store.readSolidDraftSnapshot(marker)).toBe(saved)
  } finally {
    spy.mockRestore()
  }
})

it('refuses a delayed draft restore after a new seed and undo even when history is empty again', async () => {
  await geometryKernel.warmGeometryKernel()
  vi.stubGlobal('indexedDB', new IDBFactory())
  const store = await import('../src/kernel/solidDraftStore')
  const body = extrudeDirectSketch(
    {
      id: 'p',
      name: 'Old restored body',
      closed: true,
      points: [
        [0, 0],
        [2, 0],
        [2, 3],
        [0, 3],
      ],
    },
    4,
    'old-body',
  )
  const oldText = stringifyMeshJson({ version: 1, sketches: [], bodies: [body] }),
    marker = await store.writeSolidDraftSnapshot(oldText)
  let finish!: (text: string) => void
  const spy = vi.spyOn(store, 'readSolidDraftSnapshot').mockImplementationOnce(
    () =>
      new Promise(resolve => {
        finish = resolve
      }),
  )
  try {
    const ui = await mount({}, marker)
    await vi.waitFor(() => expect(spy).toHaveBeenCalledOnce())
    await ui.setProps({
      seedDocument: { version: 1, sketches: [], bodies: [{ ...body, id: 'new-body', name: 'New seed' }] },
    })
    await ui.click('↶')
    const current = ui.serialized()
    expect(JSON.parse(current).bodies).toHaveLength(0)
    finish(oldText)
    await vi.waitFor(() => expect(ui.text(ui.all()[0])).not.toContain('Restoring geometry…'))
    expect(ui.serialized()).toBe(current)
    expect(ui.text(ui.all()[0])).not.toContain('Old restored body')
    expect(ui.text(ui.all()[0])).not.toContain('Draft changed while restoring')
  } finally {
    spy.mockRestore()
  }
})

it('exports Blender from the file menu and persists the same identity on repeat export', async () => {
  const brep = createBrepBox([0, 0, 0], [2, 3, 4])
  const ui = await mount({
    initialDocument: {
      version: 1,
      sketches: [],
      bodies: [{ id: 'box', name: 'Box', brep, mesh: tessellateNurbsBrep(brep, 1) }],
    },
  })
  const blobs: Blob[] = [],
    click = vi.fn(),
    anchor = { href: '', download: '', click }
  vi.stubGlobal('window', { document: { createElement: () => anchor } })
  vi.spyOn(URL, 'createObjectURL').mockImplementation(blob => {
    blobs.push(blob as Blob)
    return 'blob:qualification'
  })
  vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {})
  try {
    await ui.click('Export for Blender')
    await vi.waitFor(() => expect(click).toHaveBeenCalledTimes(1))
    const first = JSON.parse(await blobs[0].text())
    expect(first.bodies[0].id).toBe('box')
    expect(ui.doc().blenderProjectId).toBe(first.projectId)
    expect(anchor.download).toBe('solid-model.osv-blender.json')
    await ui.click('Export for Blender')
    await vi.waitFor(() => expect(click).toHaveBeenCalledTimes(2))
    expect(JSON.parse(await blobs[1].text()).projectId).toBe(first.projectId)
  } finally {
    vi.restoreAllMocks()
  }
})

it('exports manifold metrics for every selected body as JSON and CSV without editing the document', async () => {
  const box = createBrepBox([0, 0, 0], [2, 3, 4]),
    cylinder = createBrepCylinder(2, 5)
  const { measureSolidManifoldMetrics } = await import('../src/kernel/solidMeasurements')
  measurementWorkerRun.mockImplementation((job: MainSolidJob) =>
    job.kind === 'manifoldMetrics' ? Promise.resolve(measureSolidManifoldMetrics(job.mesh)) : undefined,
  )
  const ui = await mount({
    seedDocument: {
      version: 1,
      sketches: [],
      bodies: [
        { id: 'box', name: 'Metrics box', brep: box, mesh: tessellateNurbsBrep(box, 1) },
        { id: 'cylinder', name: 'Metrics cylinder', brep: cylinder, mesh: tessellateNurbsBrep(cylinder, 2) },
      ],
    },
  })
  await vi.waitFor(() =>
    expect(ui.all().some(n => n.tag === 'button' && n.props['aria-label'] === 'Metrics box')).toBe(true),
  )
  await ui.click('Metrics box')
  await ui.click('Metrics cylinder', true)
  await ui.click('Properties')
  await ui.click('Measurements')
  expect(ui.text(ui.all()[0])).toContain('Selected bodies: 2')
  const before = ui.serialized(),
    blobs: Blob[] = [],
    click = vi.fn(),
    anchor = { href: '', download: '', click }
  vi.stubGlobal('window', { document: { createElement: () => anchor } })
  vi.spyOn(URL, 'createObjectURL').mockImplementation(blob => {
    blobs.push(blob as Blob)
    return 'blob:metrics'
  })
  vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {})
  try {
    await ui.click('Export JSON')
    await vi.waitFor(() => expect(click).toHaveBeenCalledTimes(1))
    const report = JSON.parse(await blobs[0].text())
    expect(report.bodies.map((body: { id: string }) => body.id)).toEqual(['box', 'cylinder'])
    expect(report.bodies[0].signedVolumeMm3).toBeCloseTo(24, 8)
    expect(report.bodies[1].signedVolumeMm3).toBeGreaterThan(0)
    expect(report.bodies[0].components[0].genus).toBe(0)
    expect(anchor.download).toBe('manifold-metrics.json')
    expect(blobs[0].type).toBe('application/json')
    await ui.click('Export CSV')
    await vi.waitFor(() => expect(click).toHaveBeenCalledTimes(2))
    const csv = await blobs[1].text()
    expect(csv.split('\r\n')).toHaveLength(4)
    expect(csv).toContain('bodyId,bodyName,vertexCount,triangleCount')
    expect(csv).toContain('box,Metrics box,')
    expect(csv).toContain('cylinder,Metrics cylinder,')
    expect(anchor.download).toBe('manifold-metrics.csv')
    expect(blobs[1].type).toBe('text/csv;charset=utf-8')
    expect(ui.serialized()).toBe(before)
  } finally {
    vi.restoreAllMocks()
  }
})

it('highlights the first disallowed triangle pair without changing the document', async () => {
  const initial = {
    version: 1,
    sketches: [],
    bodies: [
      {
        id: 'overlap',
        name: 'Overlap',
        mesh: {
          positions: new Float64Array([0, 0, 0, 2, 0, 0, 0, 2, 0]),
          indices: new Uint32Array([0, 1, 2, 0, 1, 2]),
        },
      },
    ],
  }
  const ui = await mount({ initialDocument: initial })
  await ui.click('Overlap')
  const before = ui.serialized()
  await ui.click('Body diagnostics')
  await flushClearance()
  expect(ui.all().filter(n => n.props['data-diagnostic'] === 'intersection')).toHaveLength(2)
  const nodes = ui.all()
  expect(nodes.findIndex(n => n.props['data-diagnostic'] === 'intersection')).toBeGreaterThan(
    nodes.findLastIndex(n => n.props['data-diagnostic'] === 'boundary'),
  )
  expect(ui.all().some(n => ui.text(n).includes('Disallowed triangle contact: 1 / 2'))).toBe(true)
  expect(ui.serialized()).toBe(before)
})

it('discards a late contact report after diagnostics closes', async () => {
  let finish: (value: unknown) => void
  contactWorkerRun.mockImplementationOnce(
    () =>
      new Promise(resolve => {
        finish = resolve
      }),
  )
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Body diagnostics')
  expect(ui.all().some(n => ui.text(n).includes('Inspecting mesh contacts…'))).toBe(true)
  await ui.click('Body diagnostics')
  finish({
    contact: { triangles: [0, 1], point: [0, 0, 0], sharedVertices: 0, toleranceMm: 1e-9 },
    lines: [
      [
        [0, 0, 0],
        [1, 0, 0],
        [0, 1, 0],
        [0, 0, 0],
      ],
    ],
    relativeTolerance: 1e-9,
    scope: 'display-mesh-first-contact',
  })
  await flushClearance()
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'intersection')).toBe(false)
  await ui.click('Body diagnostics')
  await flushClearance()
  expect(ui.all().some(n => ui.text(n).includes('No disallowed mesh contacts found'))).toBe(true)
})

it('separates an imported legacy project from the current Blender identity and restores both through history', async () => {
  const ui = await mount({ initialDocument: { version: 1, blenderProjectId: 'project-a', sketches: [], bodies: [] } })
  const input = ui.all().find(n => n.tag === 'input' && n.props.accept === '.json,application/json')!
  async function load(document: object) {
    const text = JSON.stringify(document)
    await input.props.onChange({
      target: { files: [{ size: text.length, text: async () => text }], value: 'project.json' },
    })
    await nextTick()
  }
  await load({ version: 1, sketches: [], bodies: [], groups: [{ name: 'Imported', source: '' }] })
  const importedId = ui.doc().blenderProjectId
  expect(importedId).toBeTruthy()
  expect(importedId).not.toBe('project-a')
  await ui.click('↶')
  expect(ui.doc().blenderProjectId).toBe('project-a')
  await ui.click('↷')
  expect(ui.doc().blenderProjectId).toBe(importedId)
  await load({ version: 1, blenderProjectId: 'project-c', sketches: [], bodies: [] })
  expect(ui.doc().blenderProjectId).toBe('project-c')
})

it('gives a replacement seed its own exchange identity without replaying or mutating it', async () => {
  const ui = await mount({ initialDocument: { version: 1, blenderProjectId: 'old-project', sketches: [], bodies: [] } })
  const seed = { version: 1, sketches: [], bodies: [], groups: [{ name: 'New seed', source: '' }] }
  await ui.setProps({ seedDocument: seed })
  const identity = ui.doc().blenderProjectId
  expect(identity).toBeTruthy()
  expect(identity).not.toBe('old-project')
  expect(seed).not.toHaveProperty('blenderProjectId')
  await ui.setProps({ open: false })
  await ui.setProps({ open: true })
  expect(ui.doc().blenderProjectId).toBe(identity)
  await ui.click('↶')
  expect(ui.doc().blenderProjectId).toBe('old-project')
  await ui.click('↷')
  expect(ui.doc().blenderProjectId).toBe(identity)
  await ui.setProps({ seedDocument: { ...seed, blenderProjectId: 'explicit-project' } })
  expect(ui.doc().blenderProjectId).toBe('explicit-project')
})

it('refuses SVG profiles when the document changes during worker conversion', async () => {
  const ui = await mount()
  let finish: (value: unknown) => void
  svgWorkerRun.mockReturnValue(
    new Promise(resolve => {
      finish = resolve
    }),
  )
  const input = ui.all().find(n => n.tag === 'input' && n.props.accept === '.svg,image/svg+xml')!
  const target = { files: [{ name: 'late.svg', size: 100, text: async () => '<svg/>' }], value: 'late.svg' }
  const pending = input.props.onChange({ target })
  for (let i = 0; i < 10 && !svgWorkerRun.mock.calls.length; i++) {
    await Promise.resolve()
    await nextTick()
  }
  await ui.click('Cube')
  await ui.click('Delete')
  const afterEdit = ui.doc()
  finish({
    contours: [
      [
        [0, 0],
        [1, 0],
        [0, 1],
      ],
    ],
    warnings: [],
  })
  await pending
  await nextTick()
  expect(ui.doc()).toEqual(afterEdit)
  expect(ui.all().some(n => ui.text(n).includes('The scene changed. Import SVG again.'))).toBe(true)
  expect(target.value).toBe('')
})

it('aborts SVG work on panel close and ignores a late worker result after reopening', async () => {
  const ui = await mount(),
    before = ui.doc()
  let finish: (value: unknown) => void
  svgWorkerRun.mockReturnValue(
    new Promise(resolve => {
      finish = resolve
    }),
  )
  const input = ui.all().find(n => n.tag === 'input' && n.props.accept === '.svg,image/svg+xml')!
  const target = { files: [{ name: 'late.svg', size: 100, text: async () => '<svg/>' }], value: 'late.svg' }
  const pending = input.props.onChange({ target })
  for (let i = 0; i < 10 && !svgWorkerRun.mock.calls.length; i++) {
    await Promise.resolve()
    await nextTick()
  }
  const signal = svgWorkerRun.mock.calls[0][1].signal as AbortSignal
  expect(signal.aborted).toBe(false)
  await ui.setProps({ open: false })
  expect(signal.aborted).toBe(true)
  await ui.setProps({ open: true })
  finish({
    contours: [
      [
        [0, 0],
        [1, 0],
        [0, 1],
      ],
    ],
    warnings: [],
  })
  await pending
  await nextTick()
  expect(ui.doc()).toEqual(before)
  expect(target.value).toBe('')
  expect(ui.all().some(n => n.props.role === 'alert')).toBe(false)
})

it('supersedes an SVG export and cancels its replacement when the panel closes', async () => {
  const ui = await mount()
  const finish: Array<(value: unknown) => void> = []
  svgWorkerRun.mockImplementation(() => new Promise(resolve => finish.push(resolve)))
  await ui.click('Cube')
  await ui.click('Selected body SVG · XY projection')
  for (let i = 0; i < 10 && finish.length < 1; i++) {
    await Promise.resolve()
    await nextTick()
  }
  const first = svgWorkerRun.mock.calls[0][1].signal as AbortSignal
  await ui.click('Selected body SVG · XY projection')
  for (let i = 0; i < 10 && finish.length < 2; i++) {
    await Promise.resolve()
    await nextTick()
  }
  expect(first.aborted).toBe(true)
  const second = svgWorkerRun.mock.calls[1][1].signal as AbortSignal
  expect(second.aborted).toBe(false)
  await ui.setProps({ open: false })
  expect(second.aborted).toBe(true)
  for (const resolve of finish) resolve({ svg: '<svg/>', warnings: [] })
  await Promise.resolve()
  await nextTick()
  expect(ui.all().some(n => n.props.role === 'alert')).toBe(false)
})

it.each(['en', 'ru'])('explains incompatible patch weights and keeps the document unchanged (%s)', async locale => {
  await geometryKernel.warmGeometryKernel()
  const controls = [
    [
      [0, 0, 0],
      [2, 0, 0],
    ],
    [
      [0, 2, 0],
      [2, 2, 0],
    ],
    [
      [0, 0, 0],
      [0, 2, 0],
    ],
    [
      [2, 0, 0],
      [2, 2, 0],
    ],
  ]
  const curves = controls.map((controlPoints, i) => ({
    id: `edge-${i}`,
    name: `Edge ${i}`,
    curve: { degree: 1, knots: [0, 0, 1, 1], controlPoints, weights: i === 0 ? [1, 0.5] : [1, 1] },
  }))
  const ui = await mount({ locale }, JSON.stringify({ version: 1, sketches: [], bodies: [], curves }))
  for (let i = 0; i < 4; i++) await ui.click(`Edge ${i}`, i > 0)
  const before = ui.doc()
  await ui.click('Coons patch')
  expect(ui.text(ui.all()[0])).toContain(locale === 'ru' ? 'Несовместимые угловые веса' : 'Incompatible corner weights')
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
})

it('marks both disconnected patch endpoints and clears the markers on cancellation', async () => {
  await geometryKernel.warmGeometryKernel()
  const controls = [
    [
      [0, 0, 0],
      [2, 0, 0],
    ],
    [
      [0, 2, 0],
      [2, 2, 0],
    ],
    [
      [0.5, 0, 0],
      [0, 2, 0],
    ],
    [
      [2, 0, 0],
      [2, 2, 0],
    ],
  ]
  const curves = controls.map((controlPoints, i) => ({
    id: `gap-${i}`,
    name: `Gap ${i}`,
    curve: { degree: 1, knots: [0, 0, 1, 1], controlPoints, weights: [1, 1] },
  }))
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves }))
  for (let i = 0; i < 4; i++) await ui.click(`Gap ${i}`, i > 0)
  const before = ui.doc()
  await ui.click('Coons patch')
  const markers = ui.all().find(n => n.props['data-diagnostic'] === 'patch-gap')!
  expect(markers).toBeDefined()
  expect(ui.all(markers).filter(n => n.tag === 'circle')).toHaveLength(2)
  expect(ui.text(ui.all()[0])).toContain('bottom and left boundaries do not meet')
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'patch-gap')).toBe(false)
})

it('frames small NURBS geometry immediately after importing a Solid document', async () => {
  const ui = await mount()
  const seed = {
    version: 1,
    sketches: [],
    bodies: [],
    curves: [
      {
        id: 'small',
        name: 'Small',
        curve: {
          degree: 1,
          knots: [0, 0, 1, 1],
          controlPoints: [
            [100, 200, 0],
            [101, 201, 2],
          ],
          weights: [1, 1],
        },
      },
    ],
  }
  const input = ui.all().find(n => n.tag === 'input' && n.props.accept === '.json,application/json')!
  const text = JSON.stringify(seed),
    before = ui.svg().props.viewBox
  await input.props.onChange({
    target: { files: [{ size: text.length, text: async () => text }], value: 'small.json' },
  })
  await nextTick()
  const box = ui.svg().props.viewBox.split(' ').map(Number)
  expect(ui.svg().props.viewBox).not.toBe(before)
  expect(box[2]).toBeLessThan(10)
  expect(box.every(Number.isFinite)).toBe(true)
  expect(ui.doc().curves![0].curve.controlPoints).toEqual(seed.curves[0].curve.controlPoints)
})

it('blocks a coarse framed sweep and preserves mode and sections when repeating', async () => {
  await geometryKernel.warmGeometryKernel()
  const curves = [
    {
      id: 'p',
      name: 'Sweep profile',
      curve: {
        degree: 1,
        controlPoints: [
          [1, 0, 0],
          [1.2, 0, 0],
        ],
        weights: [1, 1],
        knots: [0, 0, 1, 1],
      },
    },
    {
      id: 'q',
      name: 'Sweep path',
      curve: {
        degree: 2,
        controlPoints: [
          [1, 0, 0],
          [1, 1, 0],
          [0, 1, 0],
        ],
        weights: [1, Math.SQRT1_2, 1],
        knots: [0, 0, 0, 1, 1, 1],
      },
    },
  ]
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves }))
  await ui.click('Sweep profile')
  await ui.click('Sweep path', true)
  const before = ui.doc()
  await ui.click('Sweep')
  const set = async (label: string, value: unknown) => {
    const n = ui.all().find(n => n.props['aria-label'] === label)!
    expect(n).toBeTruthy()
    n.props['onUpdate:modelValue'](value)
    await flushClearance()
  }
  await set('Sweep orientation', 'framed')
  await set('Sweep sections', 3)
  expect(ui.text(ui.all()[0])).toContain('Sampled deviation exceeds the budget')
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  await set('Sweep sections', 32)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Sweep')
  await commandKey(ui, 'Enter')
  expect(ui.doc().surfaces![0].name).toBe('Framed sweep')
  expect(ui.doc().curves).toEqual(before.curves)
  const result = ui.doc().surfaces![0].surface
  await ui.click('Repeat · Shift R')
  await commandKey(ui, 'Enter')
  expect(ui.doc().surfaces![1].surface).toEqual(result)
  await ui.click('↶')
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('C9: Sweep offers a Boolean result step with several target bodies', async () => {
  await geometryKernel.warmGeometryKernel()
  const { circleNurbsCurve } = await import('../src/kernel/nurbsConstructors')
  const { applySolidSweepBody } = await import('../src/kernel/solidSweepBody')
  const line = (a: number[], b: number[]) => ({
    degree: 1,
    controlPoints: [a, b],
    weights: [1, 1],
    knots: [0, 0, 1, 1],
  })
  let seed = {
    version: 1,
    sketches: [],
    bodies: [],
    curves: [
      { id: 'big', name: 'Seed profile', curve: circleNurbsCurve([0, 0, 0], [0, 0, 1], 3) },
      { id: 'path', name: 'Seed path', curve: line([0, 0, 0], [0, 0, 10]) },
      { id: 'small', name: 'Cutter profile', curve: circleNurbsCurve([0, 0, -1], [0, 0, 1], 1) },
      { id: 'cut', name: 'Cutter path', curve: line([0, 0, -1], [0, 0, 11]) },
    ],
  } as unknown as DirectDocument
  seed = applySolidSweepBody(seed, {
    profileId: 'big',
    pathId: 'path',
    operation: 'new',
    targetId: '',
    id: 'a',
    name: 'Part A',
  })
  seed = applySolidSweepBody(seed, {
    profileId: 'big',
    pathId: 'path',
    operation: 'new',
    targetId: '',
    id: 'b',
    name: 'Part B',
  })
  const { surfaces: _empty, ...draft } = seed
  const ui = await mount({}, stringifyMeshJson(draft as DirectDocument))
  await ui.click('Cutter profile')
  await ui.click('Cutter path', true)
  const before = ui.doc()
  await ui.click('Sweep')
  expect(ui.button('Surface').props['aria-checked']).toBe(true)
  expect(ui.all().some(n => n.props['data-sweep-extra-targets'] !== undefined)).toBe(false)
  await ui.click('Cut')
  await flushClearance()
  expect(ui.button('Cut').props['aria-checked']).toBe(true)
  const fieldset = ui.all().find(n => n.props['data-sweep-extra-targets'] !== undefined)!
  expect(ui.text(fieldset)).toContain('Also apply to bodies')
  const boxes = ui.all(fieldset).filter(n => n.tag === 'input')
  expect(boxes.map(n => n.props.value)).toEqual(['b'])
  boxes[0].props['onUpdate:modelValue'](['b'])
  await flushClearance()
  await settle()
  await commandKey(ui, 'Enter')
  const after = ui.doc()
  expect(after.bodies.map(b => b.id)).toEqual(['a', 'b'])
  expect(after.surfaces ?? []).toHaveLength(0)
  for (const body of after.bodies) expect(body.brep!.faces.length).toBeGreaterThan(before.bodies[0].brep!.faces.length)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('rebuilds a periodic curve while preserving its seam, identity, history and saved parameters', async () => {
  await geometryKernel.warmGeometryKernel()
  const curve = {
    id: 'periodic-ui',
    name: 'Periodic rebuild input',
    curve: {
      degree: 2,
      knots: Array.from({ length: 9 }, (_, i) => i),
      controlPoints: [
        [1, 0, 0],
        [0, 1, 0],
        [-1, 0, 0],
        [0, -1, 0],
        [1, 0, 0],
        [0, 1, 0],
      ],
      weights: [1, 0.8, 1.2, 1, 1, 0.8],
      periodic: true,
    },
  }
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves: [curve] }))
  await ui.click(curve.name)
  const before = ui.doc()
  await ui.click('Rebuild curve')
  expect(ui.text(ui.all()[0])).toContain('The periodic seam is preserved')
  const set = async (label: string, value: number) => {
    const n = ui
      .all()
      .find(
        n =>
          n.tag === 'input' &&
          n.parent &&
          ui.text(n.parent.tag === 'span' ? n.parent.parent! : n.parent).startsWith(label) &&
          n.props['onUpdate:modelValue'],
      )!
    expect(n).toBeTruthy()
    n.props['onUpdate:modelValue'](value)
    await flushClearance()
  }
  await set('Target degree', 3)
  await set('Control points', 15)
  await set('Deviation tolerance, mm', 0)
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  await set('Deviation tolerance, mm', 0.2)
  expect(ui.all().some(n => n.props['data-preview'] === 'curve-reduction')).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Rebuild curve')
  await commandKey(ui, 'Enter')
  const result = ui.doc().curves![0]
  expect(result.id).toBe(curve.id)
  expect(result.curve.periodic).toBe(true)
  expect(result.curve.controlPoints).toHaveLength(15)
  expect(result.curve.controlPoints.slice(-3)).toEqual(result.curve.controlPoints.slice(0, 3))
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('gates G2 surface matching and preserves preview, cancel, repeat and undo', async () => {
  await geometryKernel.warmGeometryKernel()
  const surface = {
    degreeU: 3,
    degreeV: 3,
    knotsU: [0, 0, 0, 0, 1, 1, 1, 1],
    knotsV: [0, 0, 0, 0, 1, 1, 1, 1],
    controlPoints: Array.from({ length: 4 }, (_, i) =>
      Array.from({ length: 4 }, (_, j) => [i, j, 0.15 * i * i + 0.1 * i * j + 0.2 * j * j]),
    ),
    weights: Array.from({ length: 4 }, (_, i) =>
      Array.from({ length: 4 }, (_, j) => 1 + 0.03 * i + 0.02 * j + 0.01 * i * j),
    ),
  }
  const a = { id: 'match-a', name: 'Match reference', surface, segmentsU: 4, segmentsV: 4 },
    b = structuredClone(a)
  b.id = 'match-b'
  b.name = 'Match edited'
  b.surface.controlPoints.forEach(row => row.forEach(p => (p[0] += 5)))
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], surfaces: [a, b] }))
  await ui.click(a.name)
  await ui.click(b.name, true)
  const before = ui.doc()
  await ui.click('Match surfaces G1/G2')
  const set = async (label: string, value: unknown) => {
    const n = ui
      .all()
      .find(
        n =>
          ['input', 'select'].includes(n.tag) &&
          n.parent &&
          ui.text(n.parent).startsWith(label) &&
          n.props['onUpdate:modelValue'],
      )!
    expect(n).toBeTruthy()
    n.props['onUpdate:modelValue'](value)
    await flushClearance()
  }
  await set('Order', 2)
  await set('Derivative tolerance, mm', 0)
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  await set('Derivative tolerance, mm', 1e-6)
  expect(ui.text(ui.all()[0])).toContain('Tolerance confirmed')
  const shift = ui.text(ui.all().find(n => n.props['data-testid'] === 'surface-match-shift')!)
  expect(shift).toMatch(/1: [\d.e+-]+ mm/)
  expect(shift).toContain('The opposite edge is unchanged.')
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'surface-match-boundaries')).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Match surfaces G1/G2')
  await commandKey(ui, 'Enter')
  const committed = ui.doc()
  expect(committed.surfaces![0]).toEqual(a)
  expect(committed.surfaces![1].id).toBe(b.id)
  expect(committed.surfaces![1].surface).not.toEqual(b.surface)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Repeat · Shift R')
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(committed)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('prepares both surface bases with cancellation, undo and reversal reset', async () => {
  await geometryKernel.warmGeometryKernel()
  const a = {
    id: 'prep-a',
    name: 'Prepare A',
    segmentsU: 4,
    segmentsV: 4,
    surface: {
      degreeU: 2,
      degreeV: 2,
      knotsU: [0, 0, 0, 1, 1, 1],
      knotsV: [0, 0, 0, 1, 1, 1],
      controlPoints: Array.from({ length: 3 }, (_, i) => Array.from({ length: 3 }, (_, j) => [i, j, 0.1 * i * j])),
      weights: Array.from({ length: 3 }, () => [1, 1, 1]),
    },
  }
  const b = structuredClone(a)
  b.id = 'prep-b'
  b.name = 'Prepare B'
  b.surface.degreeV = 3
  b.surface.knotsV = [0, 0, 0, 0, 1, 1, 1, 1]
  b.surface.controlPoints = b.surface.controlPoints.map(row => [row[0], row[1], row[1], row[2]])
  b.surface.weights = b.surface.weights.map(() => [1, 1, 1, 1])
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], surfaces: [a, b] }))
  await ui.click(a.name)
  await ui.click(b.name, true)
  const before = ui.doc()
  await ui.click('Prepare surface boundaries')
  const checkbox = ui
    .all()
    .find(
      n =>
        n.tag === 'input' &&
        n.props.type === 'checkbox' &&
        n.parent &&
        ui.text(n.parent).includes('Reverse B direction'),
    )!
  checkbox.props['onUpdate:modelValue'](true)
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Tolerance confirmed')
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Prepare surface boundaries')
  await commandKey(ui, 'Enter')
  expect(ui.doc().surfaces![0].surface.degreeV).toBe(3)
  expect(ui.doc().surfaces![0].surface.knotsV).toEqual(ui.doc().surfaces![1].surface.knotsV)
  await ui.click('Match surfaces G1/G2')
  const reverse = ui
    .all()
    .find(
      n =>
        n.tag === 'input' &&
        n.props.type === 'checkbox' &&
        n.parent &&
        ui.text(n.parent).includes('Reverse B direction'),
    )!
  expect(reverse.props.checked).not.toBe(true)
  await commandKey(ui, 'Escape')
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('previews curve G1 with endpoint roles, refusal, cancellation, repeat and undo', async () => {
  await geometryKernel.warmGeometryKernel()
  const a = createSolidNurbsCurve('curve-a'),
    b = createSolidNurbsCurve('curve-b')
  a.name = 'Reference curve'
  b.name = 'Edited curve'
  b.curve.controlPoints.forEach(p => (p[0] += 50))
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves: [a, b] }))
  await ui.click(a.name)
  await ui.click(b.name, true)
  const before = ui.doc()
  await ui.click('Match curves G1')
  const set = async (name: string, value: unknown) => {
    const n = ui.all().find(n => n.props['aria-label'] === name && n.props['onUpdate:modelValue'])!
    expect(n).toBeTruthy()
    n.props['onUpdate:modelValue'](value)
    await flushClearance()
  }
  await set('Endpoint A', 'start')
  await set('Endpoint B', 'end')
  await set('Angular tolerance, °', '0 deg')
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  await set('Angular tolerance, °', '0.000001 deg')
  expect(ui.text(ui.all()[0])).toContain('Tolerance confirmed')
  expect(ui.all().some(n => n.props['data-preview'] === 'curve-match')).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Match curves G1')
  await commandKey(ui, 'Enter')
  const committed = ui.doc()
  expect(committed.curves![0]).toEqual(a)
  expect(committed.curves![1].curve.controlPoints[3]).toEqual(a.curve.controlPoints[0])
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Repeat · Shift R')
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(committed)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('prepares an open profile with gap diagnostics, cancel, apply and undo', async () => {
  await geometryKernel.warmGeometryKernel()
  const a = {
    id: 'profile-a',
    name: 'Open profile',
    closed: false,
    points: [
      [0, 0],
      [10, 0],
      [10, 10],
      [0, 10],
      [0, 0.1],
    ],
  }
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [a], bodies: [] }))
  await ui.click(a.name)
  const before = ui.doc()
  await ui.click('Prepare profile')
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'profile-preparation')).toBe(true)
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  const input = ui.all().find(n => n.props['aria-label'] === 'Gap tolerance, mm' && n.props['onUpdate:modelValue'])!
  input.props['onUpdate:modelValue']('0.11 mm')
  await flushClearance()
  expect(ui.all().some(n => n.props['data-preview'] === 'prepared-profile')).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Prepare profile')
  await commandKey(ui, 'Enter')
  expect(ui.doc().sketches[0].closed).toBe(true)
  expect(ui.doc().sketches[0].points).toEqual(a.points)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Repeat · Shift R')
  await commandKey(ui, 'Enter')
  expect(ui.doc().sketches[0].closed).toBe(true)
})

it('marks the actual intersecting profile segments and refuses application', async () => {
  await geometryKernel.warmGeometryKernel()
  const sketch = {
    id: 'crossing',
    name: 'Crossing',
    closed: false,
    points: [
      [0, 0],
      [2, 2],
      [0, 2],
      [2, 0],
      [0, 0],
    ],
  }
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [sketch], bodies: [] }))
  await ui.click(sketch.name)
  const before = ui.doc()
  await ui.click('Prepare profile')
  expect(
    ui
      .all()
      .filter(n => n.props['data-diagnostic'] === 'profile-segment')
      .map(n => n.props['data-segment-index']),
  ).toEqual([0, 2])
  expect(ui.text(ui.all()[0])).toContain('The marked segments intersect')
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
})

it('unions exact profiles with retained arcs, cancel, undo and a recoverable document', async () => {
  await geometryKernel.warmGeometryKernel()
  const rectangle = {
    id: 'rect',
    name: 'Rectangle profile',
    closed: true,
    points: [
      [-4, -3],
      [3, -3],
      [3, 3],
      [-4, 3],
    ],
  }
  const circle = {
    id: 'circle',
    name: 'Round profile',
    closed: true,
    points: [],
    analytic: { kind: 'circle', center: [3, 0], radius: 2, start: 0, sweep: 360 },
  }
  const ui = await mount(
    {},
    JSON.stringify(parseDirectDocument(JSON.stringify({ version: 1, sketches: [rectangle, circle], bodies: [] }))),
  )
  await ui.click(rectangle.name)
  await ui.click(circle.name, true)
  const before = ui.doc()
  await ui.click('Union exact profiles')
  expect(ui.all().some(n => n.props['data-preview'] === 'retained-profile')).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Union exact profiles')
  await commandKey(ui, 'Enter')
  const joined = ui.doc()
  expect(joined.sketches).toHaveLength(1)
  expect(joined.sketches[0].id).toBe(rectangle.id)
  expect(joined.sketches[0].retainedProfile!.loops.flat().some(c => c.degree === 2)).toBe(true)
  expect(parseDirectDocument(JSON.stringify(joined)).sketches).toEqual(joined.sketches)
  await ui.click('↶')
  expect(parseDirectDocument(JSON.stringify(ui.doc()))).toEqual(parseDirectDocument(JSON.stringify(before)))
  await ui.click('Repeat · Shift R')
  await commandKey(ui, 'Enter')
  expect(parseDirectDocument(JSON.stringify(ui.doc()))).toEqual(parseDirectDocument(JSON.stringify(joined)))
})

it('prepares a retained arc profile with preview, cancel, undo and repeat', async () => {
  await geometryKernel.warmGeometryKernel()
  const arc = {
    id: 'arc',
    name: 'Assembly semicircle',
    closed: false,
    points: [],
    analytic: { kind: 'arc', center: [0, 0], radius: 2, start: 0, sweep: 180 },
  }
  const line = {
    id: 'line',
    name: 'Assembly diameter',
    closed: false,
    points: [
      [-2, 0],
      [2, 0],
    ],
  }
  const ui = await mount(
    {},
    JSON.stringify(parseDirectDocument(JSON.stringify({ version: 1, sketches: [arc, line], bodies: [] }))),
  )
  await ui.click(arc.name)
  await ui.click(line.name, true)
  const before = ui.doc()
  await ui.click('Prepare profile')
  expect(ui.all().some(n => n.props['data-preview'] === 'prepared-profile')).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Prepare profile')
  await commandKey(ui, 'Enter')
  const committed = ui.doc()
  expect(committed.sketches).toHaveLength(1)
  expect(committed.sketches[0].retainedProfile!.areaMm2).toBeCloseTo(2 * Math.PI, 10)
  expect(committed.sketches[0].analytic).toBeUndefined()
  await ui.click('↶')
  expect(parseDirectDocument(JSON.stringify(ui.doc()))).toEqual(parseDirectDocument(JSON.stringify(before)))
  await ui.click('Repeat · Shift R')
  await commandKey(ui, 'Enter')
  expect(parseDirectDocument(JSON.stringify(ui.doc()))).toEqual(parseDirectDocument(JSON.stringify(committed)))
})

it('subtracts profile regions with target roles, empty-result refusal, cancel, undo and repeat', async () => {
  await geometryKernel.warmGeometryKernel()
  const plate = {
    id: 'plate',
    name: 'Plate profile',
    closed: true,
    points: [
      [-4, -3],
      [4, -3],
      [4, 3],
      [-4, 3],
    ],
  }
  const circle = {
    id: 'cut',
    name: 'Round cutter',
    closed: true,
    points: [],
    analytic: { kind: 'circle', center: [0, 0], radius: 2, start: 0, sweep: 360 },
  }
  const ui = await mount(
    {},
    JSON.stringify(parseDirectDocument(JSON.stringify({ version: 1, sketches: [plate, circle], bodies: [] }))),
  )
  const normalized = () => parseDirectDocument(JSON.stringify(ui.doc()))
  await ui.click(plate.name)
  await ui.click(circle.name, true)
  const before = normalized()
  await ui.click('Subtract profile regions')
  expect(ui.all().some(n => n.props['data-preview'] === 'retained-profile')).toBe(true)
  const target = ui.all().find(n => n.props['aria-label'] === 'Target profile')!
  target.props.onChange({ target: { value: 'cut' } })
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Empty result')
  await commandKey(ui, 'Enter')
  expect(normalized()).toEqual(before)
  target.props.onChange({ target: { value: 'plate' } })
  await flushClearance()
  await commandKey(ui, 'Escape')
  expect(normalized()).toEqual(before)
  await ui.click('Subtract profile regions')
  await commandKey(ui, 'Enter')
  const committed = normalized()
  expect(committed.sketches).toHaveLength(1)
  expect(committed.sketches[0].id).toBe('plate')
  expect(committed.sketches[0].retainedProfile!.loops).toHaveLength(2)
  expect(committed.sketches[0].retainedProfile!.areaMm2).toBeCloseTo(48 - 4 * Math.PI, 8)
  await ui.click('↶')
  expect(normalized()).toEqual(before)
  await ui.click('Repeat · Shift R')
  await commandKey(ui, 'Enter')
  expect(normalized()).toEqual(committed)
})
it('keeps only the chosen Boolean regions before Extrude with refusal and undo', async () => {
  await geometryKernel.warmGeometryKernel()
  const plate = {
    id: 'plate',
    name: 'Region plate',
    closed: true,
    points: [
      [0, 0],
      [10, 0],
      [10, 4],
      [0, 4],
    ],
  }
  const bar = {
    id: 'bar',
    name: 'Region bar',
    closed: true,
    points: [
      [4, -1],
      [6, -1],
      [6, 5],
      [4, 5],
    ],
  }
  const ui = await mount(
    {},
    JSON.stringify(parseDirectDocument(JSON.stringify({ version: 1, sketches: [plate, bar], bodies: [] }))),
  )
  const normalized = () => parseDirectDocument(JSON.stringify(ui.doc()))
  await ui.click(plate.name)
  await ui.click(bar.name, true)
  const before = normalized()
  await ui.click('Subtract profile regions')
  await flushClearance()
  const box = (n: number) => ui.all().find(node => node.props['aria-label'] === 'Region ' + n)!
  expect(box(1)).toBeTruthy()
  expect(box(2)).toBeTruthy()
  expect(box(3)).toBeUndefined()
  box(2).props.onChange({ target: { checked: false } })
  await flushClearance()
  expect(box(1).props.disabled).toBe(true)
  await commandKey(ui, 'Enter')
  const committed = normalized()
  expect(committed.sketches).toHaveLength(1)
  expect(committed.sketches[0].retainedProfile!.loops).toHaveLength(1)
  expect(committed.sketches[0].retainedProfile!.areaMm2).toBeCloseTo(16, 8)
  expect(Math.max(...committed.sketches[0].points.map(p => p[0]))).toBeCloseTo(4, 8)
  await ui.click('↶')
  expect(normalized()).toEqual(before)
})
it('keeps the common profile region with retained circular boundaries', async () => {
  await geometryKernel.warmGeometryKernel()
  const plate = {
    id: 'plate',
    name: 'Intersection plate',
    closed: true,
    points: [
      [-4, -3],
      [4, -3],
      [4, 3],
      [-4, 3],
    ],
  }
  const circle = {
    id: 'cut',
    name: 'Intersection disk',
    closed: true,
    points: [],
    analytic: { kind: 'circle', center: [0, 0], radius: 2, start: 0, sweep: 360 },
  }
  const ui = await mount(
    {},
    JSON.stringify(parseDirectDocument(JSON.stringify({ version: 1, sketches: [plate, circle], bodies: [] }))),
  )
  await ui.click(plate.name)
  await ui.click(circle.name, true)
  await ui.click('Intersect exact profiles')
  await commandKey(ui, 'Enter')
  expect(ui.doc().sketches).toHaveLength(1)
  expect(ui.doc().sketches[0].retainedProfile!.areaMm2).toBeCloseTo(4 * Math.PI, 8)
})

it('keeps the explicitly chosen subtraction target and restores its operand order on repeat', async () => {
  await geometryKernel.warmGeometryKernel()
  const plate = {
    id: 'plate',
    name: 'Partial plate',
    closed: true,
    points: [
      [-4, -3],
      [3, -3],
      [3, 3],
      [-4, 3],
    ],
  }
  const circle = {
    id: 'cut',
    name: 'Partial disk',
    closed: true,
    points: [],
    analytic: { kind: 'circle', center: [3, 0], radius: 2, start: 0, sweep: 360 },
  }
  const ui = await mount(
    {},
    JSON.stringify(parseDirectDocument(JSON.stringify({ version: 1, sketches: [plate, circle], bodies: [] }))),
  )
  const normalized = () => parseDirectDocument(JSON.stringify(ui.doc()))
  await ui.click(plate.name)
  await ui.click(circle.name, true)
  const before = normalized()
  await ui.click('Subtract profile regions')
  ui.all()
    .find(n => n.props['aria-label'] === 'Target profile')!
    .props.onChange({ target: { value: 'cut' } })
  await flushClearance()
  await commandKey(ui, 'Enter')
  const committed = normalized()
  expect(committed.sketches).toHaveLength(1)
  expect(committed.sketches[0].id).toBe('cut')
  expect(committed.sketches[0].retainedProfile!.areaMm2).toBeCloseTo(2 * Math.PI, 8)
  await ui.click('↶')
  expect(normalized()).toEqual(before)
  await ui.click('Repeat · Shift R')
  await commandKey(ui, 'Enter')
  expect(normalized()).toEqual(committed)
})

it('previews every retained offset loop and supports units, refusal, cancel and undo', async () => {
  await geometryKernel.warmGeometryKernel()
  const { combineSketchProfiles } = await import('../src/app/retainedSketchProfile')
  const profile = combineSketchProfiles(
    [
      {
        id: 'plate',
        name: 'Offset plate',
        closed: true,
        points: [
          [0, 0],
          [8, 0],
          [8, 6],
          [0, 6],
        ],
      },
      {
        id: 'hole',
        name: 'Offset hole',
        closed: true,
        points: [],
        analytic: { kind: 'circle', center: [4, 3], radius: 1, start: 0, sweep: 360 },
      },
    ],
    'difference',
  )
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [profile], bodies: [] }))
  const normalized = () => parseDirectDocument(JSON.stringify(ui.doc()))
  await ui.click(profile.name)
  const before = normalized()
  await ui.click('Offset')
  const input = ui.all().find(n => n.props['onUpdate:modelValue'] && n.props.step === '.5')!
  input.props['onUpdate:modelValue']('0.05 cm')
  await flushClearance()
  const preview = ui.all().find(n => n.props['data-preview'] === 'offset-profile')!
  expect(preview.props.d.match(/M /g)).toHaveLength(2)
  input.props['onUpdate:modelValue']('-10 mm')
  await flushClearance()
  await commandKey(ui, 'Enter')
  expect(normalized()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('Offset removes the profile')
  input.props['onUpdate:modelValue']('0.5 mm')
  await flushClearance()
  await commandKey(ui, 'Escape')
  expect(normalized()).toEqual(before)
  await ui.click('Offset')
  await commandKey(ui, 'Enter')
  expect(ui.doc().sketches[0].retainedProfile!.areaMm2).toBeCloseTo(62, 7)
  await ui.click('↶')
  expect(normalized()).toEqual(before)
})

it('ignores late extrusion success and failure after edits, cancellation and panel close', async () => {
  const { applyDirectExtrusionProfile } = await import('../src/app/directExtrusion')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument'
      ? undefined
      : new Promise((resolve, reject) => requests.push({ job, resolve, reject })),
  )
  const ui = await mount()
  await ui.click('Profile')
  const before = ui.doc()
  vi.useFakeTimers()
  try {
    await ui.click('Extrude · E')
    await vi.advanceTimersByTimeAsync(100)
    const input = ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Dimension at manipulator, mm')!
    input.props['onUpdate:modelValue']('23 mm')
    await nextTick()
    await vi.advanceTimersByTimeAsync(100)
    expect(requests).toHaveLength(2)
    requests[1].resolve(applyDirectExtrusionProfile(requests[1].job.document, requests[1].job.options))
    await flushClearance()
    requests[0].reject(Error('obsolete geometry failure'))
    await flushClearance()
    expect(ui.text(ui.all()[0])).not.toContain('obsolete geometry failure')
    await ui.click('Apply · Enter')
    expect(inspectPolygonMesh(ui.doc().bodies.at(-1)!.mesh).signedVolumeMm3).toBeCloseTo(2300)
    expect(requests).toHaveLength(2) // Apply consumes the finished worker result.
    await ui.click('Profile')
    await ui.click('Extrude · E')
    await vi.advanceTimersByTimeAsync(100)
    await commandKey(ui, 'Escape')
    requests[2].resolve(applyDirectExtrusionProfile(requests[2].job.document, requests[2].job.options))
    await flushClearance()
    expect(ui.all().some(n => n.props.class === 'operation-card')).toBe(false)
    const applied = ui.doc()
    await ui.click('Extrude · E')
    await vi.advanceTimersByTimeAsync(100)
    await ui.setProps({ open: false })
    requests[3].reject(Error('closed panel failure'))
    await flushClearance()
    await ui.setProps({ open: true })
    await nextTick()
    expect(ui.text(ui.all()[0])).not.toContain('closed panel failure')
    expect(ui.doc()).toEqual(applied)
    expect(ui.doc().bodies.length).toBe(before.bodies.length + 1)
  } finally {
    vi.useRealTimers()
  }
})

it('rejects an old revolve preview after undo and reuses the latest completed result on Apply', async () => {
  const { applySolidRevolve } = await import('../src/kernel/solidRevolve')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? undefined : new Promise(resolve => requests.push({ job, resolve })),
  )
  const ui = await mount()
  await ui.click('Profile')
  const before = ui.doc()
  vi.useFakeTimers()
  try {
    await ui.click('Revolve')
    await vi.advanceTimersByTimeAsync(100)
    await ui.click('↶')
    requests[0].resolve(applySolidRevolve(requests[0].job.document, requests[0].job.options))
    await flushClearance()
    expect(ui.doc()).toEqual(before)
    expect(ui.all().some(n => n.props.class === 'operation-card')).toBe(false)
    await ui.click('Revolve')
    await vi.advanceTimersByTimeAsync(100)
    requests[1].resolve(applySolidRevolve(requests[1].job.document, requests[1].job.options))
    await flushClearance()
    await ui.click('Apply · Enter')
    expect(requests).toHaveLength(2)
    expect(ui.doc().bodies.at(-1)!.id).toBe(requests[1].job.options.id)
    expect(ui.doc().bodies.at(-1)!.brep).toBeDefined()
  } finally {
    vi.useRealTimers()
  }
})

it('keeps only the newest body edit and ignores a result after Escape', async () => {
  const { applySolidBodyEdit } = await import('../src/kernel/solidBodyEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument'
      ? undefined
      : new Promise((resolve, reject) => requests.push({ job, resolve, reject })),
  )
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Split')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  quantityField(ui, 'Distance, mm').props['onUpdate:modelValue']('5 mm')
  await flushClearance()
  expect(requests).toHaveLength(2)
  requests[1].resolve(applySolidBodyEdit(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  requests[0].reject(Error('obsolete split failure'))
  await flushClearance()
  expect(ui.text(ui.all()[0])).not.toContain('obsolete split failure')
  await ui.click('Apply · Enter')
  expect(requests).toHaveLength(2)
  const result = ui.doc()
  expect(result.bodies).toHaveLength(2)
  expect(result.bodies.map(b => inspectPolygonMesh(b.mesh).signedVolumeMm3)).toEqual([500, 500])
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Cube')
  await ui.click('Split')
  await commandKey(ui, 'Escape')
  requests[2].resolve(applySolidBodyEdit(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props.class === 'operation-card')).toBe(false)
})

it.each(['success', 'failure'] as const)(
  'isolates a reopened body command from late %s of the closed panel',
  async outcome => {
    const { applySolidBodyEdit } = await import('../src/kernel/solidBodyEdit')
    const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
    previewWorkerRun.mockImplementation(job =>
      job.kind === 'restoreDocument'
        ? undefined
        : new Promise((resolve, reject) => requests.push({ job, resolve, reject })),
    )
    const ui = await mount()
    await ui.click('Cube')
    const before = ui.doc()
    await ui.click('Split')
    quantityField(ui, 'Distance, mm').props['onUpdate:modelValue']('5 mm')
    await flushClearance()
    const obsolete = [...requests]
    await ui.setProps({ open: false })
    await ui.setProps({ open: true })
    await flushClearance()
    expect(requests).toHaveLength(obsolete.length)
    expect(ui.all().some(n => n.props.class === 'operation-card')).toBe(false)
    expect(ui.doc()).toEqual(before)
    await ui.click('Split')
    await flushClearance()
    const current = requests.at(-1)!
    expect(obsolete).not.toContain(current)
    expect(ui.button('Apply · Enter').props.disabled).toBe(true)
    for (const request of obsolete) {
      if (outcome === 'success') request.resolve(applySolidBodyEdit(request.job.document, request.job.options))
      else request.reject(Error('closed panel split failure'))
    }
    await flushClearance()
    expect(ui.doc()).toEqual(before)
    expect(ui.button('Apply · Enter').props.disabled).toBe(true)
    expect(ui.text(ui.all()[0])).not.toContain('closed panel split failure')
    await commandKey(ui, 'Enter')
    expect(ui.doc()).toEqual(before)
    current.resolve(applySolidBodyEdit(current.job.document, current.job.options))
    await flushClearance()
    // The Enter pressed during the computation applies its own result once.
    const after = ui.doc()
    expect(after.bodies).toHaveLength(2)
    await ui.click('↶')
    expect(ui.doc()).toEqual(before)
    await ui.click('↷')
    expect(ui.doc()).toEqual(after)
  },
)

it.each([false, true])('waits for the released Push/Pull handle result; cancel=%s', async cancel => {
  const { applySolidBodyEdit } = await import('../src/kernel/solidBodyEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? undefined : new Promise(resolve => requests.push({ job, resolve })),
  )
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Faces')
  const svg = ui.svg()
  await ui.pointer(ui.all(svg).find(n => n.tag === 'polygon')!)
  const before = ui.doc(),
    handle = ui.all(svg).find(n => n.tag === 'g' && n.props.style?.cursor === 'ns-resize' && n.props.onPointerdown)!
  expect(handle).toBeDefined()
  await ui.pointer(handle, 0, 0)
  svg.props.onPointermove({ ...ui.event(svg, 0, 1), altKey: true })
  await flushClearance()
  svg.props.onPointerup({ ...ui.event(svg, 0, 1), altKey: true })
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  if (cancel) await commandKey(ui, 'Escape')
  const request = requests.at(-1)!
  expect(request.job.options.distance).not.toBe(0)
  request.resolve(applySolidBodyEdit(request.job.document, request.job.options))
  await flushClearance()
  if (cancel) expect(ui.doc()).toEqual(before)
  else {
    expect(ui.doc()).not.toEqual(before)
    await ui.click('↶')
    expect(ui.doc()).toEqual(before)
  }
})

it('invalidates a pending profile offset on parameter changes and panel close', async () => {
  const { applySolidProfileEdit } = await import('../src/kernel/solidProfileEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument'
      ? undefined
      : new Promise((resolve, reject) => requests.push({ job, resolve, reject })),
  )
  const ui = await mount()
  await ui.click('Profile')
  const before = ui.doc()
  await ui.click('Offset')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  quantityField(ui, 'Distance, mm').props['onUpdate:modelValue']('1 mm')
  await flushClearance()
  expect(requests).toHaveLength(2)
  requests[1].resolve(applySolidProfileEdit(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  requests[0].reject(Error('old profile error'))
  await flushClearance()
  expect(ui.text(ui.all()[0])).not.toContain('old profile error')
  await ui.click('Apply · Enter')
  expect(requests).toHaveLength(2)
  expect(ui.doc().sketches[0].id).toBe('s')
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Profile')
  await ui.click('Offset')
  await ui.setProps({ open: false })
  requests[2].resolve(applySolidProfileEdit(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
})

it('does not show or commit the old Boolean preview after swapping target roles', async () => {
  const { applySolidProfileEdit } = await import('../src/kernel/solidProfileEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument'
      ? undefined
      : new Promise((resolve, reject) => requests.push({ job, resolve, reject })),
  )
  const document = {
    version: 1,
    sketches: [
      {
        id: 'plate',
        name: 'Plate',
        closed: true,
        points: [
          [0, 0],
          [8, 0],
          [8, 6],
          [0, 6],
        ],
      },
      {
        id: 'hole',
        name: 'Hole',
        closed: true,
        points: [
          [2, 2],
          [3, 2],
          [3, 3],
          [2, 3],
        ],
      },
    ],
    bodies: [],
  }
  const ui = await mount({}, JSON.stringify(document))
  await ui.click('Plate')
  await ui.click('Hole', true)
  const before = ui.doc()
  await ui.click('Subtract profile regions')
  ui.all()
    .find(n => n.props['aria-label'] === 'Target profile')!
    .props.onChange({ target: { value: 'hole' } })
  await flushClearance()
  expect(requests).toHaveLength(2)
  expect(requests[1].job.options.inputs).toEqual(['hole', 'plate'])
  requests[1].reject(Error('Profile contains no material.'))
  await flushClearance()
  requests[0].resolve(applySolidProfileEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(ui.text(ui.all()[0])).toContain('Empty result')
  expect(ui.all().some(n => n.props['data-preview'] === 'retained-profile')).toBe(false)
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
})

it('discards old profile preparation diagnostics after changing tolerance', async () => {
  const { prepareSolidProfile } = await import('../src/kernel/solidProfilePreparation')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? undefined : new Promise(resolve => requests.push({ job, resolve })),
  )
  const document = {
    version: 1,
    sketches: [
      {
        id: 'a',
        name: 'A',
        closed: false,
        points: [
          [0, 0],
          [10, 0],
          [10, 10],
        ],
      },
      {
        id: 'b',
        name: 'B',
        closed: false,
        points: [
          [10, 10],
          [0, 10],
          [0, 0.005],
        ],
      },
    ],
    bodies: [],
  }
  const ui = await mount({}, JSON.stringify(document))
  await ui.click('A')
  await ui.click('B', true)
  const before = ui.doc()
  await ui.click('Prepare profile')
  const field = quantityField(ui, 'Gap tolerance, mm')
  field.props['onUpdate:modelValue']('.001 mm')
  await flushClearance()
  field.props['onUpdate:modelValue']('.01 mm')
  await flushClearance()
  const current = requests.at(-1)!,
    old = requests.at(-2)!
  current.resolve(prepareSolidProfile(current.job.document, current.job.ids, current.job.tolerance))
  await flushClearance()
  old.resolve(prepareSolidProfile(old.job.document, old.job.ids, old.job.tolerance))
  await flushClearance()
  expect(ui.button('Apply · Enter').props.disabled).toBe(false)
  expect(ui.all().some(n => n.props['data-preview'] === 'prepared-profile')).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  requests[0].resolve(prepareSolidProfile(requests[0].job.document, requests[0].job.ids, requests[0].job.tolerance))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-preview'] === 'prepared-profile')).toBe(false)
})

it('ignores an old refit certificate after parameter changes and Escape', async () => {
  const { refitSolidNurbs } = await import('../src/kernel/solidCurveReduction')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? undefined : new Promise(resolve => requests.push({ job, resolve })),
  )
  const curve = createSolidNurbsCurve('refit')
  curve.name = 'Refit curve'
  curve.curve.controlPoints = [
    [0, 0, 0],
    [1, 0, 0],
    [2, 0, 0],
    [3, 0, 0],
  ]
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves: [curve] }))
  await ui.click(curve.name)
  const before = ui.doc()
  await ui.click('Rebuild curve')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  quantityField(ui, 'Control points').props['onUpdate:modelValue'](8)
  await flushClearance()
  requests[1].resolve(refitSolidNurbs(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  requests[0].resolve(refitSolidNurbs(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  await commandKey(ui, 'Enter')
  expect(ui.doc().curves![0].curve.controlPoints).toHaveLength(8)
  expect(requests).toHaveLength(2)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click(curve.name)
  await ui.click('Rebuild curve')
  await commandKey(ui, 'Escape')
  requests[2].resolve(refitSolidNurbs(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-preview'] === 'curve-reduction')).toBe(false)
})

it('discards a surface construction after input reversal and cancellation', async () => {
  await geometryKernel.warmGeometryKernel()
  const { buildSolidSurface } = await import('../src/kernel/solidSurfaceConstruction')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? undefined : new Promise(resolve => requests.push({ job, resolve })),
  )
  const a = createSolidNurbsCurve('a'),
    b = createSolidNurbsCurve('b')
  a.name = 'Section A'
  b.name = 'Section B'
  b.curve.controlPoints = b.curve.controlPoints.map(([x, y, z]) => [x, y, z + 10])
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves: [a, b] }))
  await ui.click(a.name)
  await ui.click(b.name, true)
  const before = ui.doc()
  await ui.click('NURBS loft')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  await ui.click('Reverse input order')
  expect(requests).toHaveLength(2)
  const latest = buildSolidSurface(requests[1].job.document, requests[1].job.options)
  requests[1].resolve(latest)
  await flushClearance()
  requests[0].resolve(buildSolidSurface(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  await commandKey(ui, 'Enter')
  expect(ui.doc().surfaces![0].surface).toEqual(latest.document!.surfaces![0].surface)
  expect(requests).toHaveLength(2)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('NURBS loft')
  await commandKey(ui, 'Escape')
  requests[2].resolve(buildSolidSurface(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
}, 60_000)

it.each(['summary', 'select'])('keeps native Enter on %s while a command is active', async tag => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Split')
  const before = ui.doc()
  const summary = {
    closest: (selector: string) =>
      selector
        .split(',')
        .map(s => s.trim())
        .includes(tag)
        ? {}
        : null,
  }
  expect(await commandKey(ui, 'Enter', summary as unknown as Node)).not.toHaveBeenCalled()
  expect(ui.doc()).toEqual(before)
})

it('ignores stale curve matching after changing endpoint roles and cancelling', async () => {
  const { matchSolidCurve } = await import('../src/kernel/solidCurveMatching')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? undefined : new Promise(resolve => requests.push({ job, resolve })),
  )
  const a = createSolidNurbsCurve('a'),
    b = createSolidNurbsCurve('b')
  a.name = 'Match A'
  b.name = 'Match B'
  b.curve.controlPoints.forEach(p => (p[0] += 50))
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves: [a, b] }))
  await ui.click(a.name)
  await ui.click(b.name, true)
  const before = ui.doc()
  await ui.click('Match curves G1')
  ui.all()
    .find(n => n.props['aria-label'] === 'Endpoint A')!
    .props['onUpdate:modelValue']('start')
  await flushClearance()
  const latest = matchSolidCurve(...requests[1].job.args)
  requests[1].resolve(latest)
  await flushClearance()
  requests[0].resolve(matchSolidCurve(...requests[0].job.args))
  await flushClearance()
  await commandKey(ui, 'Enter')
  expect(ui.doc().curves![1].curve).toEqual(latest.document.curves![1].curve)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Match curves G1')
  await commandKey(ui, 'Escape')
  requests[2].resolve(matchSolidCurve(...requests[2].job.args))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
})

it('keeps the latest transform preview and drops an instance response after Escape', async () => {
  const { applySolidSceneEdit } = await import('../src/kernel/solidSceneEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? undefined : new Promise(resolve => requests.push({ job, resolve })),
  )
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Transform selection')
  quantityField(ui, 'X').props['onUpdate:modelValue']('5')
  await flushClearance()
  requests[1].resolve(applySolidSceneEdit(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  requests[0].resolve(applySolidSceneEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  await commandKey(ui, 'Enter')
  expect(requests).toHaveLength(2)
  expect(Math.min(...ui.doc().bodies[0].mesh.positions.filter((_, i) => i % 3 === 0))).toBeCloseTo(5)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Create linked instance')
  await commandKey(ui, 'Escape')
  requests[2].resolve(applySolidSceneEdit(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
})

it('discards Boolean replies after Escape, operand changes, document edits and panel close', async () => {
  const { applySolidBoolean } = await import('../src/kernel/solidBoolean')
  await import('../src/kernel/solidMinkowski')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'boolean' ? new Promise((resolve, reject) => requests.push({ job, resolve, reject })) : undefined,
  )
  const brep = createBrepCylinder(3, 5),
    built = tessellateNurbsBrep(brep, 4)
  const body = (id: string) => ({
    id,
    name: id,
    brep: structuredClone(brep),
    mesh: { positions: built.positions, indices: built.indices },
  })
  const ui = await mount({ initialDocument: { version: 1, sketches: [], bodies: [body('Stock'), body('Cutter')] } })
  const before = ui.doc()
  await ui.click('Stock')
  await ui.click('Cutter', true)
  await ui.click('B-rep Union')
  expect(ui.text(ui.all()[0])).toContain('Computing Boolean')
  await commandKey(ui, 'Escape')
  requests[0].resolve(applySolidBoolean(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.click('B-rep A − B')
  await ui.click('Apply · Enter')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  ui.all()
    .find(n => n.props.class === 'subtract-field')!
    .props.onClick()
  await flushClearance()
  await ui.click('Cutter')
  requests[1].reject(Error('obsolete kernel refusal'))
  await flushClearance()
  expect(ui.text(ui.all()[0])).not.toContain('obsolete kernel refusal')
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  await ui.click('Stock')
  await ui.click('Cutter', true)
  await ui.click('B-rep Union')
  await ui.click('Box')
  const changed = ui.doc()
  requests[2].resolve(applySolidBoolean(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(changed)
  await ui.click('Stock')
  await ui.click('Cutter', true)
  await ui.click('B-rep Union')
  await ui.setProps({ open: false })
  await flushClearance()
  requests[3].resolve(applySolidBoolean(requests[3].job.document, requests[3].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(changed)
})

it('uses the latest corner candidate and ignores circular copies after Escape', async () => {
  const { applySolidSketchEdit } = await import('../src/kernel/solidSketchEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'sketchEdit' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount()
  await ui.click('Profile')
  const before = ui.doc()
  await ui.click('Fillet')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  quantityField(ui, 'Radius, mm').props['onUpdate:modelValue']('3')
  await flushClearance()
  requests[1].resolve(applySolidSketchEdit(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  const candidate = applySolidSketchEdit(requests[1].job.document, requests[1].job.options)
  requests[0].resolve(applySolidSketchEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  await ui.click('Apply · Enter')
  expect(requests).toHaveLength(2)
  expect(ui.doc().sketches).toEqual(candidate.sketches)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Circular copies')
  await commandKey(ui, 'Escape')
  requests[2].resolve(applySolidSketchEdit(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
})

it('C1 pastes with an offset after the worker moved the copies, as one undo step', async () => {
  const ui = await mount()
  const before = ui.doc()
  const source = before.bodies[0]
  await ui.click(source.name)
  await commandKey(ui, 'c', undefined, { ctrlKey: true })
  const moves: MainSolidJob[] = []
  previewWorkerRun.mockImplementation((job: MainSolidJob) => {
    if (job.kind === 'sceneEdit') moves.push(job)
    return undefined
  })
  // The base point, the middle of the body, lands on the origin.
  await commandKey(ui, 'v', undefined, { ctrlKey: true })
  await vi.waitFor(() => expect(ui.doc().bodies).toHaveLength(before.bodies.length + 1))
  // The worker sees the pasted body alone, not the scene.
  expect(moves).toHaveLength(1)
  expect(moves[0]).toMatchObject({ document: { bodies: [{ name: source.name }] }, options: { operation: 'transform' } })
  const pasted = ui.doc().bodies.at(-1)!
  const volume = (body: DirectBody) => inspectPolygonMesh(body.mesh).signedVolumeMm3
  expect(volume(pasted)).toBeCloseTo(volume(source), 6)
  expect(pasted.id).not.toBe(source.id)
  expect(pasted.mesh.positions).not.toEqual(source.mesh.positions)
  await ui.click('↶')
  expect(ui.doc().bodies).toEqual(before.bodies)
})

it('C18 rounds a corner of a profile with an elliptical side from the corner list', async () => {
  const { ellipseSketch, profileCorners, withRetainedProfile } = await import('../src/app/retainedSketchProfile')
  const { authorBrepProfile, booleanBrepProfiles } = await import('../src/kernel/geometry/brepProfile')
  await geometryKernel.warmGeometryKernel()
  const points: [number, number][] = [
    [0, 0],
    [30, 0],
    [30, 20],
    [0, 20],
  ]
  const profile = booleanBrepProfiles(
    authorBrepProfile({ kind: 'polygon', rings: [points] }),
    ellipseSketch({ center: [0, 0], radiusA: 9, radiusB: 6, rotation: 0 }).retainedProfile!,
    'difference',
  )
  const ui = await mount({
    initialDocument: {
      version: 1,
      bodies: [],
      sketches: [withRetainedProfile({ id: 'bitten', name: 'Bitten plate', closed: true, points }, profile)],
    },
  })
  await ui.click('Bitten plate')
  await ui.click('Fillet')
  await flushClearance()
  const handles = ui.all().filter(n => 'data-profile-corner' in n.props)
  expect(handles).toHaveLength(profileCorners(profile).length)
  const index = profileCorners(profile).findIndex(c => Math.abs(c.point[0] - 9) < 1e-6)
  handles[index]!.props.onPointerdown({ stopPropagation() {} })
  quantityField(ui, 'Radius, mm').props['onUpdate:modelValue']('1')
  await flushClearance()
  await ui.click('Apply · Enter')
  const rounded = ui.doc().sketches[0]!.retainedProfile!
  expect(rounded.areaMm2).toBeLessThan(profile.areaMm2)
  expect(profileCorners(rounded)).toHaveLength(handles.length - 1)
})

it('applies one circular-copy candidate and exposes invalid array parameters', async () => {
  const ui = await mount()
  await ui.click('Profile')
  const before = ui.doc()
  await ui.click('Circular copies')
  // Apply commits the computed candidate (validated by the commit worker) without recomputing it.
  const edits = () =>
      previewWorkerRun.mock.calls.filter(([job]) => (job as { kind?: string }).kind === 'sketchEdit').length,
    calls = edits()
  await ui.click('Apply · Enter')
  expect(edits()).toBe(calls)
  expect(ui.doc().sketches).toHaveLength(before.sketches.length + 7)
  expect(new Set(ui.doc().sketches.map(s => s.id)).size).toBe(ui.doc().sketches.length)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Circular copies')
  const count = ui.all().find(n => n.tag === 'input' && String(n.props.min) === '2' && String(n.props.max) === '64')!
  count.props['onUpdate:modelValue'](65)
  await flushClearance()
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(ui.text(ui.all()[0])).toContain('Use 2–64 instances')
})

it.each(['move', 'rotate', 'scale'])('does not publish a stationary %s gizmo click', async kind => {
  const { DirectHistory } = await import('../src/app/directModeling')
  const ui = await mount(),
    baseline = ui.doc()
  await ui.click('Box')
  await ui.click('Gizmo: ' + kind)
  const before = ui.doc(),
    svg = ui.svg(),
    commit = vi.spyOn(DirectHistory.prototype, 'commitAsync')
  try {
    const handle = ui
      .all(svg)
      .find(n =>
        kind === 'rotate'
          ? n.tag === 'polyline' && n.props.onPointerdown && n.props.stroke === '#ff7777'
          : n.tag === 'g' && n.props.onPointerdown && n.children.some(c => c.tag === 'line'),
      )!
    await ui.pointer(handle, 0, 0)
    svg.props.onPointermove({ ...ui.event(svg, 0, 0), altKey: true })
    await flushClearance()
    svg.props.onPointerup({ ...ui.event(svg, 0, 0), altKey: true })
    await flushClearance()
    expect(commit).not.toHaveBeenCalled()
    expect(ui.doc()).toEqual(before)
    await ui.click('↶')
    expect(ui.doc()).toEqual(baseline)
  } finally {
    commit.mockRestore()
  }
})

it('supersedes a pending gizmo history publication with the next gesture', async () => {
  const { DirectHistory } = await import('../src/app/directModeling')
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc(),
    svg = ui.svg()
  const original = DirectHistory.prototype.commitAsync
  let release!: () => void,
    calls = 0
  const gate = new Promise<void>(resolve => {
    release = resolve
  })
  const commit = vi.spyOn(DirectHistory.prototype, 'commitAsync').mockImplementation(function (load, validate) {
    const hold = ++calls === 1
    return original.call(
      this,
      async () => {
        const result = await load()
        if (hold) await gate
        return result
      },
      validate,
    )
  })
  async function drag(x: number) {
    const handle = ui
      .all(svg)
      .find(n => n.tag === 'g' && n.props.onPointerdown && n.children.some(c => c.tag === 'line'))!
    await ui.pointer(handle, 0, 0)
    svg.props.onPointermove({ ...ui.event(svg, x, 0), altKey: true })
    svg.props.onPointerup({ ...ui.event(svg, x, 0), altKey: true })
    await flushClearance()
  }
  try {
    await drag(20)
    expect(calls).toBe(1)
    await drag(40)
    release()
    await flushClearance()
    expect(calls).toBe(2)
    expect(ui.doc()).not.toEqual(before)
    await ui.click('↶')
    expect(ui.doc()).toEqual(before)
  } finally {
    release()
    commit.mockRestore()
  }
})

it('cancels gizmo history publication after the final worker response', async () => {
  const { DirectHistory } = await import('../src/app/directModeling')
  const ui = await mount(),
    baseline = ui.doc()
  await ui.click('Box')
  const before = ui.doc(),
    svg = ui.svg()
  const original = DirectHistory.prototype.commitAsync
  let release!: () => void,
    loaded = false
  const gate = new Promise<void>(resolve => {
    release = resolve
  })
  const commit = vi.spyOn(DirectHistory.prototype, 'commitAsync').mockImplementation(function (load, validate) {
    return original.call(
      this,
      async () => {
        const result = await load()
        loaded = true
        await gate
        return result
      },
      validate,
    )
  })
  try {
    const handle = ui
      .all(svg)
      .find(n => n.tag === 'g' && n.props.onPointerdown && n.children.some(c => c.tag === 'line'))!
    await ui.pointer(handle, 0, 0)
    svg.props.onPointermove({ ...ui.event(svg, 20, 0), altKey: true })
    svg.props.onPointerup({ ...ui.event(svg, 20, 0), altKey: true })
    await flushClearance()
    expect(loaded).toBe(true)
    await commandKey(ui, 'Escape')
    release()
    await flushClearance()
    expect(ui.doc()).toEqual(before)
    await ui.click('↶')
    expect(ui.doc()).toEqual(baseline)
  } finally {
    release()
    commit.mockRestore()
  }
})

it('waits for the released translation, discards a canceled result and commits the latest drag once', async () => {
  const { applySolidSceneEdit } = await import('../src/kernel/solidSceneEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'sceneEdit' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc(),
    svg = ui.svg()
  const handle = () =>
    ui.all(svg).find(n => n.tag === 'g' && n.props.onPointerdown && n.children.some(c => c.tag === 'line'))!
  async function release(x: number) {
    await ui.pointer(handle(), 0, 0)
    svg.props.onPointermove({ ...ui.event(svg, x, 0), altKey: true })
    svg.props.onPointerup({ ...ui.event(svg, x, 0), altKey: true })
    await flushClearance()
  }
  await release(20)
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('Computing transform')
  await commandKey(ui, 'Escape')
  await release(30)
  requests[0].resolve(applySolidSceneEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  const latest = applySolidSceneEdit(requests[1].job.document, requests[1].job.options)
  requests[1].resolve(latest)
  await flushClearance()
  expect(ui.doc().bodies).toEqual(JSON.parse(stringifyMeshJson(latest)).bodies)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it.each(['Escape', 'invalid-input', 'selection-change'])(
  'cancels numeric history publication after worker completion: %s',
  async action => {
    const { DirectHistory } = await import('../src/app/directModeling')
    const ui = await mount(),
      baseline = ui.doc()
    await ui.click('Box')
    await ui.click('Profile')
    const before = ui.doc()
    await ui.click('Properties')
    const input = () => ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'ΔX')!
    input().props['onUpdate:modelValue']('5 mm')
    await flushClearance()
    const original = DirectHistory.prototype.commitAsync
    let release!: () => void,
      loaded = false
    const gate = new Promise<void>(resolve => {
      release = resolve
    })
    const commit = vi.spyOn(DirectHistory.prototype, 'commitAsync').mockImplementation(function (load, validate) {
      return original.call(
        this,
        async () => {
          const result = await load()
          loaded = true
          await gate
          return result
        },
        validate,
      )
    })
    try {
      await ui.click('Apply')
      expect(loaded).toBe(true)
      if (action === 'Escape') await commandKey(ui, 'Escape')
      else if (action === 'invalid-input') {
        input().props['onUpdate:modelValue']('bad')
        await flushClearance()
      } else {
        await ui.click('Scene')
        await ui.click('Cube')
      }
      release()
      await flushClearance()
      expect(ui.doc()).toEqual(before)
      await ui.click('↶')
      expect(ui.doc()).toEqual(baseline)
    } finally {
      release()
      commit.mockRestore()
    }
  },
)

it('publishes the validated transform response without another history geometry clone', async () => {
  const { DirectHistory } = await import('../src/app/directModeling')
  const { applySolidSceneEdit } = await import('../src/kernel/solidSceneEdit')
  let request!: { job: MainSolidJob; resolve: (value: unknown) => void }
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'sceneEdit'
      ? new Promise(resolve => {
          request = { job, resolve }
        })
      : undefined,
  )
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Properties')
  ui.all()
    .find(n => n.tag === 'input' && n.props['aria-label'] === 'ΔX')!
    .props['onUpdate:modelValue']('5 mm')
  await flushClearance()
  await ui.click('Apply')
  const result = applySolidSceneEdit(request.job.document, request.job.options)
  const read = vi.spyOn(DirectHistory.prototype, 'document', 'get')
  try {
    request.resolve(result)
    await flushClearance()
    expect(read).not.toHaveBeenCalled()
    expect(ui.doc().bodies[0].mesh.positions).not.toEqual(before.bodies[0].mesh.positions)
  } finally {
    read.mockRestore()
  }
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('accepts units in numeric transforms and cancels pending work on malformed input', async () => {
  const { applySolidSceneEdit } = await import('../src/kernel/solidSceneEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'sceneEdit' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount()
  await ui.click('Profile')
  const before = ui.doc()
  await ui.click('Properties')
  const field = () => ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'ΔX')!
  field().props['onUpdate:modelValue']('2 cm')
  await flushClearance()
  await ui.click('Apply')
  expect(requests[0].job.options.x).toBe(20)
  field().props['onUpdate:modelValue']('bad')
  await flushClearance()
  expect(ui.button('Apply').props.disabled).toBe(true)
  expect(field().props['aria-invalid']).toBe(true)
  requests[0].resolve(applySolidSceneEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  field().props['onUpdate:modelValue']('1 in')
  await flushClearance()
  await ui.click('Apply')
  expect(requests[1].job.options.x).toBe(25.4)
  requests[1].resolve(applySolidSceneEdit(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  expect(ui.doc().sketches[0].points[0]).toEqual([25.4, 0])
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it.each([
  ['ΔX', '1 rad'],
  ['ΔY', 'NaN'],
  ['ΔZ', 'Infinity'],
  ['Z rotation', '2 cm'],
  ['Scale', '0'],
  ['Scale', '-1'],
])('refuses invalid numeric transform %s = %s without a worker request', async (label, value) => {
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Properties')
  const field = () => ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === label)!
  field().props['onUpdate:modelValue'](value)
  await flushClearance()
  expect(field().props['aria-invalid']).toBe(true)
  expect(field().props['aria-errormessage']).toBeTruthy()
  expect(ui.button('Apply').props.disabled).toBe(true)
  const count = previewWorkerRun.mock.calls.filter(([job]) => job.kind === 'sceneEdit').length
  ui.button('Apply').props.onClick()
  await flushClearance()
  expect(previewWorkerRun.mock.calls.filter(([job]) => job.kind === 'sceneEdit')).toHaveLength(count)
  expect(ui.doc()).toEqual(before)
  field().props['onUpdate:modelValue'](label === 'Scale' ? '1' : '0')
  await flushClearance()
  expect(ui.button('Apply').props.disabled).toBe(false)
})

it('invalidates a pending numeric transform when its input changes', async () => {
  const { applySolidSceneEdit } = await import('../src/kernel/solidSceneEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'sceneEdit' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount()
  await ui.click('Profile')
  const before = ui.doc()
  await ui.click('Properties')
  const input = ui.all().find(n => n.props['aria-label'] === 'ΔX')!
  input.props['onUpdate:modelValue'](5)
  await flushClearance()
  await ui.click('Apply')
  input.props['onUpdate:modelValue'](7)
  await flushClearance()
  requests[0].resolve(applySolidSceneEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.click('Apply')
  requests[1].resolve(applySolidSceneEdit(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  expect(ui.doc().sketches[0].points[0]).toEqual([7, 0])
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it.each(['rotate', 'scale'])('coalesces %s drag requests and commits only the last released result', async kind => {
  const { applySolidSceneEdit } = await import('../src/kernel/solidSceneEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'sceneEdit' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Gizmo: ' + kind)
  const before = ui.doc(),
    svg = ui.svg()
  const handle = () =>
    ui
      .all(svg)
      .find(n =>
        kind === 'rotate'
          ? n.tag === 'polyline' && n.props.onPointerdown && n.props.stroke === '#ff7777'
          : n.tag === 'g' && n.props.onPointerdown && n.children.some(c => c.tag === 'line'),
      )!
  await ui.pointer(handle(), 0, 0)
  for (const x of [10, 20, 30]) svg.props.onPointermove({ ...ui.event(svg, x, 20), altKey: true })
  svg.props.onPointerup({ ...ui.event(svg, 40, 25), altKey: true })
  svg.props.onLostpointercapture(ui.event(svg, 40, 25))
  await flushClearance()
  expect(requests).toHaveLength(1)
  expect(ui.doc()).toEqual(before)
  requests[0].resolve(applySolidSceneEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(requests).toHaveLength(2)
  expect(ui.doc()).toEqual(before)
  const expected = applySolidSceneEdit(requests[1].job.document, requests[1].job.options)
  requests[1].resolve(expected)
  await flushClearance()
  expect(ui.doc().bodies).toEqual(JSON.parse(stringifyMeshJson(expected)).bodies)
  expect(ui.doc().bodies).not.toEqual(before.bodies)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  const rendered = () =>
    ui
      .all(svg)
      .filter(n => n.tag === 'polygon' && n.props['data-body'] === 'b')
      .map(n => n.props.points)
  const originalRendered = rendered()
  expect(originalRendered.length).toBeGreaterThan(0)
  // A displayed preview and an in-flight replacement both disappear on Escape.
  await ui.pointer(handle(), 0, 0)
  svg.props.onPointermove({ ...ui.event(svg, 15, 20), altKey: true })
  await flushClearance()
  requests[2].resolve(applySolidSceneEdit(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(rendered()).not.toEqual(originalRendered)
  expect(ui.doc()).toEqual(before)
  svg.props.onPointermove({ ...ui.event(svg, 25, 20), altKey: true })
  await flushClearance()
  await commandKey(ui, 'Escape')
  requests[3].resolve(applySolidSceneEdit(requests[3].job.document, requests[3].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(rendered()).toEqual(originalRendered)
  expect(ui.text(ui.all()[0])).not.toContain('Computing transform')
})

it('queues CV drags, keeps the latest release, and discards a late CV after Escape', async () => {
  const { applySolidPointEdit } = await import('../src/kernel/solidPointEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'pointEdit' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount()
  await ui.click('+ NURBS surface')
  const before = ui.doc(),
    svg = ui.svg()
  const cv = () => ui.all(svg).find(n => n.tag === 'circle' && n.props.onPointerdown)!
  await ui.pointer(cv(), 0, 0)
  svg.props.onPointermove({ ...ui.event(svg, 10, 5), altKey: true })
  svg.props.onPointermove({ ...ui.event(svg, 15, 8), altKey: true })
  svg.props.onPointerup({ ...ui.event(svg, 20, 10), altKey: true })
  svg.props.onLostpointercapture(ui.event(svg, 20, 10))
  await flushClearance()
  expect(requests).toHaveLength(1)
  expect(ui.doc()).toEqual(before)
  requests[0].resolve(applySolidPointEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(requests).toHaveLength(2)
  expect(ui.doc()).toEqual(before)
  const expected = applySolidPointEdit(requests[1].job.document, requests[1].job.options)
  requests[1].resolve(expected)
  await flushClearance()
  expect(ui.doc().surfaces).toEqual(expected.surfaces)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.pointer(cv(), 0, 0)
  svg.props.onPointermove({ ...ui.event(svg, 10, 5), altKey: true })
  await commandKey(ui, 'Escape')
  requests[2].resolve(applySolidPointEdit(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.pointer(cv(), 0, 0)
  svg.props.onPointermove({ ...ui.event(svg, 12, 6), altKey: true })
  await flushClearance()
  const panel = ui.all().find(n => String(n.props.class).includes('nurbs-card'))!
  ui.all(panel)
    .find(n => n.tag === 'select')!
    .props['onUpdate:modelValue'](1)
  await flushClearance()
  requests[3].resolve(applySolidPointEdit(requests[3].job.document, requests[3].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
})

it('keeps zebra, combs and seams on the picture while a control point is dragged', async () => {
  const { applySolidPointEdit } = await import('../src/kernel/solidPointEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'pointEdit' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  vi.stubGlobal('requestAnimationFrame', (run: () => void) => (queueMicrotask(run), 1))
  try {
    const ui = await mount()
    await ui.click('+ NURBS surface')
    await vi.waitFor(() => expect(ui.all().some(n => 'data-shape-open' in n.props)).toBe(true))
    ui.all()
      .find(n => 'data-shape-open' in n.props)!
      .props.onClick()
    await flushClearance()
    const zebra = () => ui.all().find(n => n.props['data-shape-layer'] === 'zebra')?.props.d
    const before = zebra(),
      svg = ui.svg()
    expect(before).toMatch(/^M/)
    await ui.pointer(
      ui.all(svg).find(n => n.tag === 'circle' && n.props.onPointerdown)!,
      0,
      0,
    )
    svg.props.onPointermove({ ...ui.event(svg, 10, 5), altKey: true })
    svg.props.onPointermove({ ...ui.event(svg, 30, 25), altKey: true })
    await flushClearance()
    expect(zebra()).toBe(before)
    for (const index of [0, 1]) {
      requests[index].resolve(applySolidPointEdit(requests[index].job.document, requests[index].job.options))
      await flushClearance()
    }
    // The button is still down: nothing is committed, and the picture already follows the point.
    expect(ui.doc().surfaces![0].surface.controlPoints[0][0]).toEqual([-20, -20, 0])
    expect(zebra()).toMatch(/^M/)
    expect(zebra()).not.toBe(before)
  } finally {
    vi.unstubAllGlobals()
  }
})

it('keeps the CV panel available and invalidates a numeric edit when coordinates change', async () => {
  const { applySolidPointEdit } = await import('../src/kernel/solidPointEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'pointEdit' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount()
  await ui.click('+ NURBS surface')
  const before = ui.doc()
  const card = () => ui.all().find(n => String(n.props.class).includes('nurbs-card'))!
  const input = ui
    .all(ui.all(card()).find(n => n.tag === 'label' && ui.text(n).trim().startsWith('X'))!)
    .find(n => n.tag === 'input')!
  input.props['onUpdate:modelValue'](5)
  await flushClearance()
  await ui.click('Apply CV')
  expect(card()).toBeDefined()
  expect(ui.button('Apply CV').props.disabled).toBe(true)
  input.props['onUpdate:modelValue'](7)
  await flushClearance()
  await ui.click('Apply CV')
  requests[0].resolve(applySolidPointEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  requests[1].resolve(applySolidPointEdit(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  expect(ui.doc().surfaces![0].surface.controlPoints[0][0][0]).toBe(7)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('commits a mixed sketch/body drag once and ignores a canceled analytic handle reply', async () => {
  const { applySolidSceneEdit } = await import('../src/kernel/solidSceneEdit')
  const { applySolidPointEdit } = await import('../src/kernel/solidPointEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? undefined : new Promise(resolve => requests.push({ job, resolve })),
  )
  const ui = await mount()
  await ui.click('Profile')
  await ui.click('Cube', true)
  const before = ui.doc()
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  const path = ui.all(svg).find(n => n.tag === 'path' && n.props.d === 'M 0,0 L 10,0 L 10,-10 L 0,-10 Z')!
  await ui.pointer(path, 0, 0)
  svg.props.onPointermove({ ...ui.event(svg, 10, 5), altKey: true })
  svg.props.onPointerup({ ...ui.event(svg, 20, 10), altKey: true })
  svg.props.onLostpointercapture(ui.event(svg, 20, 10))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(requests).toHaveLength(1)
  requests[0].resolve(applySolidSceneEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(requests).toHaveLength(2)
  requests[1].resolve(applySolidSceneEdit(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  expect(ui.doc().sketches[0].points[0]).toEqual([20, -10])
  expect(ui.doc().bodies[0].mesh.positions[0]).toBeCloseTo(before.bodies[0].mesh.positions[0] + 20)
  expect(ui.doc().bodies[0].mesh.positions[1]).toBeCloseTo(before.bodies[0].mesh.positions[1] - 10)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Circle')
  const radius = ui.all(svg).find(n => n.tag === 'circle' && n.props.style?.cursor === 'ew-resize')!
  await ui.pointer(radius, 23, -5)
  svg.props.onPointermove({ ...ui.event(svg, 28, -5), altKey: true })
  await flushClearance()
  await commandKey(ui, 'Escape')
  requests[2].resolve(applySolidPointEdit(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
})

it('cancels native NURBS commands on parameter changes and Esc, then commits one undoable result', async () => {
  const { applySolidNurbsEdit } = await import('../src/kernel/solidNurbsEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'nurbsEdit' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount()
  await ui.click('+ NURBS curve')
  const before = ui.doc()
  await ui.click('Insert knot')
  expect(ui.button('Insert knot').props['aria-disabled']).toBe(true)
  expect(ui.button('Insert knot').props.disabled).not.toBe(true)
  await ui.click('Insert knot')
  expect(requests).toHaveLength(1)
  const parameter = ui
    .all()
    .find(n => n.tag === 'label' && ui.text(n).includes('Knot / iso parameter'))!
    .children.find(n => n.tag === 'input')!
  parameter.props['onUpdate:modelValue'](0.3)
  await flushClearance()
  requests[0].resolve(applySolidNurbsEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.click('Degree +1')
  await commandKey(ui, 'Escape')
  requests[1].resolve(applySolidNurbsEdit(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.click('Insert knot')
  requests[2].resolve(applySolidNurbsEdit(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.doc().curves![0].curve.knots).toContain(0.3)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('ignores native NURBS replies after selection, document replacement and closure', async () => {
  const { applySolidNurbsEdit } = await import('../src/kernel/solidNurbsEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'nurbsEdit' ? new Promise((resolve, reject) => requests.push({ job, resolve, reject })) : undefined,
  )
  const ui = await mount()
  await ui.click('+ NURBS curve')
  const before = ui.doc()
  await ui.click('Insert knot')
  await ui.click('Cube')
  requests[0].resolve(applySolidNurbsEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  ui.all()
    .find(n => n.tag === 'button' && ui.text(n) === 'NURBS curve')!
    .props.onClick({ shiftKey: false })
  await flushClearance()
  await ui.click('Insert knot')
  await ui.click('Box')
  const changed = ui.doc()
  requests[1].reject(Error('obsolete NURBS error'))
  await flushClearance()
  expect(ui.doc()).toEqual(changed)
  expect(ui.text(ui.all()[0])).not.toContain('obsolete NURBS error')
  ui.all()
    .find(n => n.tag === 'button' && ui.text(n) === 'NURBS curve')!
    .props.onClick({ shiftKey: false })
  await flushClearance()
  await ui.click('Degree +1')
  await ui.setProps({ open: false })
  requests[2].resolve(applySolidNurbsEdit(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(changed)
})

it.each(['success', 'failure'] as const)(
  'discards native bridge %s after changing the destination group',
  async outcome => {
    const { applySolidNurbsEdit } = await import('../src/kernel/solidNurbsEdit')
    const a = createSolidNurbsCurve('a'),
      b = createSolidNurbsCurve('b')
    a.name = 'First'
    b.name = 'Second'
    b.curve.controlPoints.forEach(p => (p[0] += 60))
    const ui = await mount({
      seedDocument: {
        version: 1,
        sketches: [],
        bodies: [],
        curves: [a, b],
        groups: [{ name: 'Destination', source: '' }],
      },
    })
    const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
    previewWorkerRun.mockImplementation(job =>
      job.kind === 'nurbsEdit' ? new Promise((resolve, reject) => requests.push({ job, resolve, reject })) : undefined,
    )
    await ui.click('First')
    await ui.click('Second', true)
    const before = ui.doc()
    await ui.click('Create G2 bridge')
    expect(requests).toHaveLength(1)
    await ui.click('Active group: Destination')
    if (outcome === 'success')
      requests[0].resolve(applySolidNurbsEdit(requests[0].job.document, requests[0].job.options))
    else requests[0].reject(Error('obsolete group bridge error'))
    await flushClearance()
    expect(ui.doc()).toEqual(before)
    expect(ui.text(ui.all()[0])).not.toContain('obsolete group bridge error')
    await ui.click('Create G2 bridge')
    expect(requests).toHaveLength(2)
    requests[1].resolve(applySolidNurbsEdit(requests[1].job.document, requests[1].job.options))
    await flushClearance()
    expect(ui.doc().curves).toHaveLength(3)
    expect(ui.doc().curves![2].group).toBe('Destination')
    await ui.click('↶')
    expect(ui.doc()).toEqual(before)
  },
)

it('invalidates bridge creation when tension changes and saves one undoable dependent curve', async () => {
  const { applySolidNurbsEdit } = await import('../src/kernel/solidNurbsEdit')
  const a = createSolidNurbsCurve('a'),
    b = createSolidNurbsCurve('b')
  a.name = 'First'
  b.name = 'Second'
  b.curve.controlPoints.forEach(p => (p[0] += 60))
  const ui = await mount({ seedDocument: { version: 1, sketches: [], bodies: [], curves: [a, b] } })
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'nurbsEdit' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  await ui.click('First')
  await ui.click('Second', true)
  const before = ui.doc()
  await ui.click('Create G2 bridge')
  const tension = ui
    .all()
    .find(n => n.tag === 'label' && ui.text(n) === 'Tension')!
    .children.find(n => n.tag === 'input')!
  for (const value of ['', 0, -1, NaN, Infinity, 10.1]) {
    tension.props['onUpdate:modelValue'](value)
    await flushClearance()
    await ui.click('Create G2 bridge')
    expect(requests).toHaveLength(1)
    expect(ui.text(ui.all()[0])).toContain('Enter tension from 0.01 to 10.')
    expect(ui.doc()).toEqual(before)
  }
  tension.props['onUpdate:modelValue'](0.5)
  await flushClearance()
  requests[0].resolve(applySolidNurbsEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.click('Create G2 bridge')
  requests[1].resolve(applySolidNurbsEdit(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  expect(ui.doc().curves).toHaveLength(3)
  expect(ui.doc().curves![2].bridge!.tension).toBe(0.5)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('discards stale B-rep measurements and canceled detail changes', async () => {
  const { applySolidBrepTool } = await import('../src/kernel/solidBrepTool')
  const ui = await mount({ seedDocument: cylinderSeed() })
  await ui.click('Imported cylinder')
  await ui.click('B-rep detail')
  const before = ui.doc()
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'brepTool' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  await ui.click('B-rep properties')
  await commandKey(ui, 'Escape')
  requests[0].resolve(applySolidBrepTool(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.text(ui.all()[0])).not.toContain('mm³ · A =')
  await ui.click('B-rep detail')
  await ui.click('Retessellate')
  const field = ui.all().find(n => n.tag === 'input' && n.parent && ui.text(n.parent).startsWith('B-rep detail'))!
  field.props['onUpdate:modelValue'](8)
  await flushClearance()
  requests[1].resolve(applySolidBrepTool(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.click('B-rep properties')
  requests[2].resolve(applySolidBrepTool(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('mm³ · A =')
  expect(ui.doc()).toEqual(before)
})

it('ignores a section from an older plane and a diagnostic reply after Escape', async () => {
  const { applySolidBrepTool } = await import('../src/kernel/solidBrepTool')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'brepTool' && job.options.kind === 'display'
      ? new Promise(resolve => requests.push({ job, resolve }))
      : undefined,
  )
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Body diagnostics')
  expect(ui.text(ui.all()[0])).toContain('Computing section')
  const normal = ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Normal X')!
  normal.props['onUpdate:modelValue'](1)
  await flushClearance()
  requests[0].resolve(applySolidBrepTool(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'section')).toBe(false)
  requests[1].resolve(applySolidBrepTool(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'section')).toBe(true)
  normal.props['onUpdate:modelValue'](2)
  await flushClearance()
  await commandKey(ui, 'Escape')
  requests[2].resolve(applySolidBrepTool(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'section')).toBe(false)
})

it('detects another tab and loads its version while retaining local edits in Undo', async () => {
  const ui = await mount()
  await ui.click('Box')
  const local = ui.doc()
  const external = structuredClone(local)
  external.bodies[0].name = 'Other tab body'
  localStorage.setItem('scad-solid-modeler-v1', stringifyMeshJson(external))
  ui.storageChanged()
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Document changed in another tab')
  await ui.click('Box')
  expect(ui.doc()).toEqual(external)
  await ui.click('Load saved version · keep local in Undo')
  expect(ui.doc()).toEqual(external)
  await ui.click('↶')
  expect(ui.doc().bodies).toHaveLength(local.bodies.length + 1)
  expect(ui.doc().bodies[0].name).toBe(local.bodies[0].name)
})

it.each(['en', 'ru'])('shows a direct localized save conflict without a generic failure prefix: %s', async locale => {
  const ui = await mount({ locale })
  await ui.click(locale === 'ru' ? 'Куб' : 'Box')
  const external = structuredClone(ui.doc())
  external.bodies[0].name = 'External saved geometry'
  const saved = stringifyMeshJson(external)
  localStorage.setItem('scad-solid-modeler-v1', saved)
  ui.storageChanged()
  await flushClearance()
  await ui.click(locale === 'ru' ? 'Клин' : 'Wedge')
  await flushClearance()
  const text = ui.text(ui.all()[0])
  expect(text).toContain(locale === 'ru' ? 'Документ изменён в другой вкладке.' : 'Document changed in another tab.')
  expect(text).not.toContain(locale === 'ru' ? 'Не удалось сохранить черновик:' : 'Could not save draft:')
  expect(ui.serialized()).toBe(saved)
})

it('retains the last saved draft if safe locking is unavailable and permits retry', async () => {
  const ui = await mount(),
    saved = ui.serialized()
  vi.stubGlobal('navigator', {})
  await ui.click('Box')
  await flushClearance()
  expect(ui.serialized()).toBe(saved)
  expect(ui.text(ui.all()[0])).toContain('Safe draft locking is unavailable')
  vi.stubGlobal('navigator', {
    locks: { request: (_name: string, _options: unknown, action: () => unknown) => Promise.resolve(action()) },
  })
  await ui.click('Retry saving draft')
  expect(ui.doc().bodies).toHaveLength(JSON.parse(saved).bodies.length + 1)
})

it('does not label corrupt or missing saved geometry as successfully restored', async () => {
  const corrupt = await mount({}, '{broken document')
  await vi.waitFor(() => expect(corrupt.text(corrupt.all()[0])).toContain('Saved JSON is corrupt'))
  expect(corrupt.all().some(n => n.props['aria-label'] === 'Unsaved')).toBe(true)
  expect(corrupt.serialized()).toBe('{broken document')
  vi.stubGlobal('indexedDB', new IDBFactory())
  const marker = JSON.stringify({ version: 1, solidDraftId: 'missing-snapshot' })
  const missing = await mount({}, marker)
  await vi.waitFor(() => expect(missing.text(missing.all()[0])).toContain('Saved draft snapshot is missing'))
  expect(missing.all().some(n => n.props['aria-label'] === 'Unsaved')).toBe(true)
  expect(missing.serialized()).toBe(marker)
})

it('keeps history intact on cancelled or failed worker restore and ignores late replies after an edit', async () => {
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument'
      ? new Promise((resolve, reject) => requests.push({ job, resolve, reject }))
      : undefined,
  )
  const ui = await mount()
  await ui.click('Box')
  const before = ui.doc()
  await ui.click('↶')
  expect(ui.button('↶').props.disabled).toBe(true)
  expect(ui.text(ui.all()[0])).toContain('Restoring history')
  await commandKey(ui, 'Escape')
  requests[0].resolve(parseDirectDocument(requests[0].job.text))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.button('↶').props.disabled).toBe(false)
  await ui.click('↶')
  requests[1].reject(Error('restore failed'))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('restore failed')
  await ui.click('↶')
  await ui.click('Box')
  const changed = ui.doc()
  requests[2].resolve(parseDirectDocument(requests[2].job.text))
  await flushClearance()
  expect(ui.doc()).toEqual(changed)
  await ui.click('↶')
  requests[3].resolve(parseDirectDocument(requests[3].job.text))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.button('↷').props.disabled).toBe(false)
})

it('uses the restored worker response for display without another history document clone', async () => {
  const { DirectHistory } = await import('../src/app/directModeling')
  const ui = await mount()
  await ui.click('Box')
  const before = ui.doc()
  const read = vi.spyOn(DirectHistory.prototype, 'document', 'get')
  try {
    await ui.click('↶')
    await flushClearance()
    expect(read).not.toHaveBeenCalled()
    await ui.click('↷')
    await flushClearance()
    expect(read).not.toHaveBeenCalled()
    expect(ui.doc()).toEqual(before)
  } finally {
    read.mockRestore()
  }
})

it.each([false, true])('pans without copying geometry or creating history (cancel=%s)', async cancel => {
  const { DirectHistory } = await import('../src/app/directModeling')
  const ui = await mount(),
    svg = ui.svg(),
    before = ui.doc(),
    view = svg.props.viewBox
  const read = vi.spyOn(DirectHistory.prototype, 'document', 'get')
  try {
    svg.props.onPointerdown({ ...ui.event(svg, 100, 100), button: 1 })
    await nextTick()
    svg.props.onPointermove({ ...ui.event(svg, 140, 120), button: 1 })
    await nextTick()
    expect(svg.props.viewBox).not.toEqual(view)
    if (cancel) await commandKey(ui, 'Escape')
    else {
      svg.props.onPointerup({ ...ui.event(svg, 140, 120), button: 1 })
      await flushClearance()
    }
    expect(read).not.toHaveBeenCalled()
    expect(ui.doc()).toEqual(before)
    expect(ui.button('↶').props.disabled).toBe(true)
  } finally {
    read.mockRestore()
  }
})

it('imports compact instances through history while preserving cache validation and locks', async () => {
  const { serializeDirectDocument } = await import('../src/app/directModeling')
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Create linked instance')
  await commandKey(ui, 'Enter')
  const before = ui.doc(),
    input = ui.all().find(n => n.tag === 'input' && n.props.accept === '.json,application/json')!
  async function load(doc: unknown) {
    const text = JSON.stringify(doc)
    await input.props.onChange({
      target: { files: [{ size: text.length, text: async () => text }], value: 'project.json' },
    })
    await flushClearance()
  }
  const compact = JSON.parse(serializeDirectDocument(before)),
    instance = before.bodies.find(b => b.instance)!
  await load(compact)
  expect(ui.doc().bodies).toEqual(before.bodies)
  const stable = ui.doc()
  const invalid = structuredClone(compact)
  invalid.bodies.find((b: DirectBody) => b.instance).brep = {}
  await load(invalid)
  expect(ui.doc()).toEqual(stable)
  await load({ ...compact, blenderProjectId: null })
  expect(ui.doc()).toEqual(stable)
  await ui.click('Lock: ' + instance.name)
  const changed = structuredClone(compact)
  changed.bodies.find((b: DirectBody) => b.instance).instance.matrix[0][3] += 10
  await load(changed)
  expect(ui.doc()).toEqual(stable)
  expect(ui.text(ui.all()[0])).toContain('Object is locked')
})

it('cancels worker import on Escape and new edits, then applies one undoable import', async () => {
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount(),
    before = ui.doc(),
    input = ui.all().find(n => n.tag === 'input' && n.props.accept === '.json,application/json')!
  const text = JSON.stringify({ version: 1, sketches: [], bodies: [] })
  const load = () =>
    input.props.onChange({ target: { files: [{ size: text.length, text: async () => text }], value: 'project.json' } })
  const first = load()
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Checking import')
  await commandKey(ui, 'Escape')
  requests[0].resolve(parseDirectDocument(requests[0].job.text))
  await first
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  const second = load()
  await flushClearance()
  await ui.click('Box')
  const edited = ui.doc()
  requests[1].resolve(parseDirectDocument(requests[1].job.text))
  await second
  await flushClearance()
  expect(ui.doc()).toEqual(edited)
  const third = load()
  await flushClearance()
  requests[2].resolve(parseDirectDocument(requests[2].job.text))
  await third
  await flushClearance()
  expect(ui.doc().bodies).toHaveLength(0)
  previewWorkerRun.mockReset()
  await ui.click('↶')
  expect(ui.doc()).toEqual(edited)
})

it('keeps working geometry while display refinement is pending and rejects replies after smooth toggle and Escape', async () => {
  const { prepareSolidDisplay } = await import('../src/kernel/solidDisplayPreparation')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  displayWorkerRun.mockImplementation(job => new Promise(resolve => requests.push({ job, resolve })))
  const ui = await mount({ seedDocument: cylinderSeed() })
  await flushClearance()
  const before = ui.doc(),
    coarse = before.bodies[0].mesh.indices.length / 6
  const faces = () => ui.all(ui.svg()).filter(n => n.tag === 'polygon' && n.props['data-body'] === 'imported-cylinder')
  expect(faces()).toHaveLength(coarse)
  expect(requests).toHaveLength(1)
  await ui.click('Smooth B-rep display')
  requests[0].resolve(prepareSolidDisplay(requests[0].job.mesh, requests[0].job.brep))
  await flushClearance()
  expect(faces()).toHaveLength(coarse)
  await ui.click('Smooth B-rep display')
  expect(requests).toHaveLength(2)
  await commandKey(ui, 'Escape')
  requests[1].resolve(prepareSolidDisplay(requests[1].job.mesh, requests[1].job.brep))
  await flushClearance()
  expect(faces()).toHaveLength(coarse)
  expect(ui.doc()).toEqual(before)
  await ui.click('Smooth B-rep display')
  await ui.click('Smooth B-rep display')
  const current = requests.at(-1)!,
    result = prepareSolidDisplay(current.job.mesh, current.job.brep)
  current.resolve(result)
  await flushClearance()
  expect(faces()).toHaveLength(result.mesh.indices.length / 6)
  expect(faces().length).toBeGreaterThan(coarse)
  expect(ui.doc()).toEqual(before)
  await ui.click('Imported cylinder')
  await ui.click('Faces')
  await ui.pointer(faces()[0])
  await flushClearance()
  expect(ui.all(ui.svg()).some(n => n.tag === 'polygon' && String(n.props.style?.color).startsWith('hsl(40 '))).toBe(
    true,
  )
  expect(ui.doc()).toEqual(before)
})

it('discards pending display refinement when the panel closes and retries on reopening', async () => {
  const { prepareSolidDisplay } = await import('../src/kernel/solidDisplayPreparation')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  displayWorkerRun.mockImplementation(job => new Promise(resolve => requests.push({ job, resolve })))
  const ui = await mount({ seedDocument: cylinderSeed() })
  await flushClearance()
  expect(requests).toHaveLength(1)
  await ui.setProps({ open: false })
  requests[0].resolve(prepareSolidDisplay(requests[0].job.mesh, requests[0].job.brep))
  await flushClearance()
  await ui.setProps({ open: true })
  await flushClearance()
  expect(requests).toHaveLength(2)
  const current = requests[1]
  current.resolve(prepareSolidDisplay(current.job.mesh, current.job.brep))
  await flushClearance()
  expect(ui.all().some(n => n.props['aria-label'] === 'display-refinement')).toBe(false)
})

it('restores a saved baseline in a worker and discards startup replies after Escape or a new edit', async () => {
  vi.stubGlobal('indexedDB', new IDBFactory())
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount()
  await flushClearance()
  expect(requests).toHaveLength(1)
  expect(ui.text(ui.all()[0])).toContain('Restoring geometry')
  await commandKey(ui, 'Escape')
  await ui.click('Box')
  const edited = ui.doc()
  requests[0].resolve(parseDirectDocument(requests[0].job.text))
  await flushClearance()
  expect(ui.doc()).toEqual(edited)
  expect(ui.text(ui.all()[0])).not.toContain('Restoring geometry')
  const restored = await mount()
  await flushClearance()
  expect(requests).toHaveLength(2)
  requests[1].resolve(parseDirectDocument(requests[1].job.text))
  await flushClearance()
  expect(restored.all().some(n => n.props['data-body'] === 'b')).toBe(true)
  expect(restored.button('↶').props.disabled).toBe(true)
  expect(restored.text(restored.all()[0])).not.toContain('Restoring geometry')
})

it('cancels shared draft loading, ignores late replies and preserves the local branch in Undo', async () => {
  const ui = await mount()
  await ui.click('Box')
  const local = ui.doc()
  const external = structuredClone(local)
  external.bodies[0].name = 'Shared replacement'
  localStorage.setItem('scad-solid-modeler-v1', stringifyMeshJson(external))
  ui.storageChanged()
  await flushClearance()
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument'
      ? new Promise((resolve, reject) => requests.push({ job, resolve, reject }))
      : undefined,
  )
  await ui.click('Load saved version · keep local in Undo')
  expect(requests).toHaveLength(1)
  expect(ui.text(ui.all()[0])).toContain('Loading shared version')
  await commandKey(ui, 'Escape')
  requests[0].resolve(parseDirectDocument(requests[0].job.text))
  await flushClearance()
  expect(ui.text(ui.all()[0])).not.toContain('Shared replacement')
  expect(ui.button('Load saved version · keep local in Undo').props.disabled).toBe(false)
  await ui.click('Load saved version · keep local in Undo')
  requests[1].reject(Error('shared decode failed'))
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('shared decode failed')
  expect(ui.text(ui.all()[0])).not.toContain('Shared replacement')
  await ui.click('Load saved version · keep local in Undo')
  requests[2].resolve(parseDirectDocument(requests[2].job.text))
  await flushClearance()
  expect(ui.doc()).toEqual(external)
  previewWorkerRun.mockReset()
  await ui.click('↶')
  expect(ui.doc()).toEqual(local)
})

it('does not replace newer local edits with a delayed shared draft or expose its late error', async () => {
  const ui = await mount()
  await ui.click('Box')
  const external = ui.doc()
  external.bodies[0].name = 'Stale shared body'
  localStorage.setItem('scad-solid-modeler-v1', stringifyMeshJson(external))
  ui.storageChanged()
  await flushClearance()
  let fail!: (error: Error) => void
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? new Promise((_resolve, reject) => (fail = reject)) : undefined,
  )
  await ui.click('Load saved version · keep local in Undo')
  await ui.click('Box')
  fail(Error('obsolete shared failure'))
  await flushClearance()
  expect(ui.text(ui.all()[0])).not.toContain('Stale shared body')
  expect(ui.text(ui.all()[0])).not.toContain('obsolete shared failure')
  expect(ui.all().filter(n => n.props['data-body']).length).toBeGreaterThan(0)
})

it('imports RushGraph through a cancellable worker and preserves the prior scene in Undo', async () => {
  const { importSolidRushGraph } = await import('../src/exchange/solidRushGraphImport')
  const ui = await mount(),
    before = ui.doc(),
    text = readFileSync('tests/fixtures/solid-rush-import.json', 'utf8')
  const input = ui.all().find(n => n.tag === 'input' && n.props.accept === '.json,application/json')!
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'rushGraphImport' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const load = () =>
    input.props.onChange({ target: { files: [{ size: text.length, text: async () => text }], value: 'rush.json' } })
  const first = load()
  await flushClearance()
  expect(requests).toHaveLength(1)
  await commandKey(ui, 'Escape')
  requests[0].resolve(await importSolidRushGraph(requests[0].job.document, text))
  await first
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  const second = load()
  await flushClearance()
  requests[1].resolve(await importSolidRushGraph(requests[1].job.document, text))
  await second
  await flushClearance()
  expect(ui.doc().bodies).toEqual(before.bodies)
  expect(ui.doc().curves?.map(c => c.name)).toEqual(['path'])
  expect(ui.doc().surfaces?.map(s => s.name)).toEqual(['skin'])
  const imported = ui.doc()
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(imported)
  const third = load()
  await flushClearance()
  await ui.click('Box')
  const edited = ui.doc()
  requests[2].resolve(await importSolidRushGraph(requests[2].job.document, text))
  await third
  await flushClearance()
  expect(ui.doc()).toEqual(edited)
})

it.each([false, true])('cancels RushGraph import on group change; late failure=%s', async failure => {
  const { importSolidRushGraph } = await import('../src/exchange/solidRushGraphImport')
  const ui = await mount({
    seedDocument: { version: 1, sketches: [], bodies: [], groups: [{ name: 'Destination', source: '' }] },
  })
  const before = ui.doc(),
    text = readFileSync('tests/fixtures/solid-rush-import.json', 'utf8')
  const input = ui.all().find(n => n.tag === 'input' && n.props.accept === '.json,application/json')!
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'rushGraphImport'
      ? new Promise((resolve, reject) => requests.push({ job, resolve, reject }))
      : undefined,
  )
  const load = () =>
    input.props.onChange({ target: { files: [{ size: text.length, text: async () => text }], value: 'rush.json' } })
  const first = load()
  await flushClearance()
  expect(requests).toHaveLength(1)
  await ui.click('Active group: Destination')
  if (failure) requests[0].reject(Error('obsolete import destination'))
  else requests[0].resolve(await importSolidRushGraph(requests[0].job.document, text))
  await first
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).not.toContain('obsolete import destination')
  const second = load()
  await flushClearance()
  expect(requests[1].job.group).toBe('Destination')
  requests[1].resolve(await importSolidRushGraph(requests[1].job.document, text, requests[1].job.group))
  await second
  await flushClearance()
  for (const item of [...(ui.doc().curves ?? []), ...(ui.doc().surfaces ?? [])]) expect(item.group).toBe('Destination')
  expect(ui.doc().curves).toHaveLength(1)
  expect(ui.doc().surfaces).toHaveLength(1)
  const after = ui.doc()
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(after)
})

it.each([false, true])('discards RushGraph file read after group change; failure=%s', async failure => {
  const ui = await mount({
    seedDocument: { version: 1, sketches: [], bodies: [], groups: [{ name: 'Destination', source: '' }] },
  })
  const before = ui.doc(),
    text = readFileSync('tests/fixtures/solid-rush-import.json', 'utf8')
  const input = ui.all().find(n => n.tag === 'input' && n.props.accept === '.json,application/json')!
  let resolve!: (text: string) => void, reject!: (e: Error) => void
  const read = new Promise<string>((yes, no) => {
    resolve = yes
    reject = no
  })
  const pending = input.props.onChange({
    target: { files: [{ size: text.length, text: () => read }], value: 'rush.json' },
  })
  await flushClearance()
  await ui.click('Active group: Destination')
  const count = previewWorkerRun.mock.calls.filter(([job]) => job.kind === 'rushGraphImport').length
  if (failure) reject(Error('obsolete file read'))
  else resolve(text)
  await pending
  await flushClearance()
  expect(previewWorkerRun.mock.calls.filter(([job]) => job.kind === 'rushGraphImport')).toHaveLength(count)
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).not.toContain('obsolete file read')
})

it('cancels primitive construction on Escape, parameter change and closure, then adds one undoable body', async () => {
  const { addSolidPrimitive } = await import('../src/kernel/solidPrimitive')
  const ui = await mount(),
    before = ui.doc()
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  primitiveWorkerRun.mockImplementation(
    job => new Promise((resolve, reject) => requests.push({ job, resolve, reject })),
  )
  await ui.click('Box')
  expect(ui.text(ui.all()[0])).toContain('Creating body')
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  requests[0].resolve(addSolidPrimitive(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.click('Box')
  const size = ui.all().find(n => n.tag === 'input' && n.props.max === '10000')!
  size.props['onUpdate:modelValue'](30)
  await flushClearance()
  requests[1].resolve(addSolidPrimitive(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.click('Box')
  requests[2].resolve(addSolidPrimitive(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.doc().bodies).toHaveLength(before.bodies.length + 1)
  expect(analyzeNurbsBrep(ui.doc().bodies.at(-1)!.brep!).signedVolumeMm3).toBeCloseTo(27000, 5)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Sphere')
  await ui.setProps({ open: false })
  requests[3].reject(Error('obsolete primitive failure'))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).not.toContain('obsolete primitive failure')
})

it('cancels stale G2 tube requests and retries with the corrected transition size', async () => {
  const { addSolidPrimitive } = await import('../src/kernel/solidPrimitive')
  const ui = await mount(),
    before = ui.doc()
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  primitiveWorkerRun.mockImplementation(
    job => new Promise((resolve, reject) => requests.push({ job, resolve, reject })),
  )
  const toggle = ui
    .all()
    .find(
      n =>
        n.tag === 'input' &&
        n.props.type === 'checkbox' &&
        n.parent &&
        ui.text(n.parent).includes('G2 tube end transitions'),
    )!
  toggle.props['onUpdate:modelValue'](true)
  await flushClearance()
  const extent = ui
    .all()
    .find(
      n => n.tag === 'input' && n.props.step === '0.1' && n.parent && ui.text(n.parent).includes('G2 transition size'),
    )!
  await ui.click('Tube')
  expect(requests[0].job.options.g2TransitionSize).toBe(0.5)
  extent.props['onUpdate:modelValue'](0.25)
  await flushClearance()
  requests[0].reject(Error('obsolete G2 failure'))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).not.toContain('obsolete G2 failure')
  await ui.click('Tube')
  requests[1].reject(Error('BREP_G2_ANNULAR_LIMITS'))
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Check the inner radius')
  extent.props['onUpdate:modelValue'](0.1)
  await flushClearance()
  await ui.click('Retry creation')
  expect(requests[2].job.options.g2TransitionSize).toBe(0.1)
  requests[2].resolve(addSolidPrimitive(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  expect(ui.doc().bodies).toHaveLength(before.bodies.length + 1)
  expect(ui.doc().bodies.at(-1)!.brep!.faces).toHaveLength(32)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Tube')
  await commandKey(ui, 'Escape')
  requests[3].resolve(addSolidPrimitive(requests[3].job.document, requests[3].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
})

it('keeps independent end transitions through cancellation, Retry and history', async () => {
  const { addSolidPrimitive } = await import('../src/kernel/solidPrimitive')
  const ui = await mount(),
    before = ui.doc()
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  primitiveWorkerRun.mockImplementation(
    job => new Promise((resolve, reject) => requests.push({ job, resolve, reject })),
  )
  const toggle = (text: string) =>
    ui
      .all()
      .find(n => n.tag === 'input' && n.props.type === 'checkbox' && n.parent && ui.text(n.parent).includes(text))!
  toggle('G2 tube end transitions').props['onUpdate:modelValue'](true)
  await flushClearance()
  toggle('Individual tube transitions').props['onUpdate:modelValue'](true)
  await flushClearance()
  async function extent(text: string, value: number) {
    ui.all()
      .find(n => n.tag === 'input' && n.props.type === 'number' && n.parent && ui.text(n.parent).includes(text))!
      .props.onInput({ target: { valueAsNumber: value } })
    await flushClearance()
  }
  await extent('Outer bottom', 0.1)
  await extent('Outer top', 0.25)
  await extent('Inner top', 0.5)
  await extent('Inner bottom', 0.75)
  await ui.click('Tube')
  expect(requests[0].job.options.g2TransitionSizes).toEqual([0.1, 0.25, 0.5, 0.75])
  await extent('Inner bottom', 0.6)
  requests[0].resolve(addSolidPrimitive(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.click('Tube')
  requests[1].reject(
    Object.assign(Error('Adjacent positive transition extents must fit their common wall or cap'), {
      code: 'BREP_G2_ANNULAR_LIMITS',
    }),
  )
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Check the inner radius')
  expect(ui.all().filter(n => n.tag === 'input' && n.props['aria-invalid'] === true).length).toBeGreaterThanOrEqual(4)
  await extent('Inner bottom', 0.75)
  await ui.click('Retry creation')
  expect(requests[2].job.options.g2TransitionSizes).toEqual([0.1, 0.25, 0.5, 0.75])
  requests[2].resolve(addSolidPrimitive(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  const accepted = structuredClone(ui.doc())
  expect(accepted.bodies).toHaveLength(before.bodies.length + 1)
  expect(accepted.bodies.at(-1)!.brep!.faces).toHaveLength(32)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(accepted)
})

it('discards vertex measurement replies after a changed input and Escape without editing history', async () => {
  const { measureSolidVertices } = await import('../src/kernel/solidMeasurements')
  const ui = await mount()
  await ui.click('Box')
  const before = ui.doc()
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  measurementWorkerRun.mockImplementation(job =>
    job.kind === 'measureVertices' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  await ui.click('Properties')
  await ui.click('Measurements')
  expect(requests).toHaveLength(1)
  const input = ui.all().find(n => n.props['aria-label'] === 'Vertex B')!
  input.props['onUpdate:modelValue'](3)
  await flushClearance()
  expect(requests).toHaveLength(2)
  const result = (job: MainSolidJob) => measureSolidVertices(job.a, job.indexA, job.b, job.indexB)
  requests[0].resolve(result(requests[0].job))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-measurement'] === 'distance')).toBe(false)
  requests[1].resolve(result(requests[1].job))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-measurement'] === 'distance')).toBe(true)
  input.props['onUpdate:modelValue'](2)
  await flushClearance()
  await commandKey(ui, 'Escape')
  requests[2].resolve(result(requests[2].job))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-measurement'] === 'distance')).toBe(false)
  expect(ui.doc()).toEqual(before)
})

it('shows only the current edge curvature and ignores errors after the panel closes', async () => {
  const { measureSolidEdgeCurvature } = await import('../src/kernel/solidMeasurements')
  const seed = cylinderSeed(),
    edge = seed.bodies[0].brep!.edges.findIndex(e => e.curve.degree === 2)
  const ui = await mount({ seedDocument: seed })
  await ui.click('Imported cylinder')
  await ui.click('Edges')
  ui.all()
    .find(n => n.props['aria-label'] === 'Select edge')!
    .props.onChange({ target: { value: String(edge) } })
  await flushClearance()
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  measurementWorkerRun.mockImplementation(job =>
    job.kind === 'measureEdge' ? new Promise((resolve, reject) => requests.push({ job, resolve, reject })) : undefined,
  )
  await ui.click('Properties')
  await ui.click('Measurements')
  const field = ui.all().find(n => n.props['aria-label'] === 'Edge parameter')!
  field.props['onUpdate:modelValue'](0.25)
  await flushClearance()
  const result = (job: MainSolidJob) => measureSolidEdgeCurvature(job.body, job.edge, job.parameter)
  requests[0].resolve(result(requests[0].job))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-measurement'] === 'curvature')).toBe(false)
  requests[1].resolve(result(requests[1].job))
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Local curvature radius: 3.000000 mm')
  field.props['onUpdate:modelValue'](0.75)
  await flushClearance()
  await ui.setProps({ open: false })
  requests[2].reject(Error('obsolete curvature error'))
  await flushClearance()
  expect(ui.text(ui.all()[0])).not.toContain('obsolete curvature error')
})

it('ignores boundary reports after changed boundaries, selection and Escape', async () => {
  const { measureSurfaceBoundaries } = await import('../src/kernel/solidSurfaceDiagnostics')
  const fixture = readFileSync('tests/fixtures/solid-surface-boundary.json', 'utf8'),
    ui = await mount({}, fixture)
  await ui.click('Surface A')
  await ui.click('Surface B', true)
  const before = ui.doc()
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  boundaryWorkerRun.mockImplementation(job => new Promise((resolve, reject) => requests.push({ job, resolve, reject })))
  await ui.click('Inspect surface boundary')
  expect(requests).toHaveLength(1)
  const field = ui.all().find(n => n.props['aria-label'] === 'Boundary A')!
  field.props['onUpdate:modelValue']('vMax')
  await flushClearance()
  expect(requests).toHaveLength(2)
  const result = (job: MainSolidJob) => measureSurfaceBoundaries(job.a, job.b, job.options)
  requests[0].resolve(result(requests[0].job))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-boundary-inspection'])).toBe(false)
  const latest = result(requests[1].job)
  requests[1].resolve(latest)
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Maximum gap: ' + latest.maxGapMm.toFixed(6))
  field.props['onUpdate:modelValue']('uMax')
  await flushClearance()
  await ui.click('Surface A')
  requests[2].reject(Error('obsolete boundary error'))
  await flushClearance()
  expect(ui.text(ui.all()[0])).not.toContain('obsolete boundary error')
  await ui.click('Surface B', true)
  await flushClearance()
  expect(requests).toHaveLength(4)
  await commandKey(ui, 'Escape')
  requests[3].resolve(result(requests[3].job))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-boundary-inspection'])).toBe(false)
  expect(ui.doc()).toEqual(before)
})

it('keeps surface display tied to current geometry, cancels and retries without document edits', async () => {
  await geometryKernel.warmGeometryKernel()
  const { tessellateSolidNurbsSurface } = await import('../src/kernel/solidNurbs')
  const fixture = readFileSync('tests/fixtures/solid-surface-boundary.json', 'utf8')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  surfaceDisplayWorkerRun.mockImplementation(job => new Promise(resolve => requests.push({ job, resolve })))
  const ui = await mount({}, fixture),
    before = ui.doc()
  await flushClearance()
  expect(requests).toHaveLength(1)
  expect(ui.all().some(n => n.props['data-surface'])).toBe(false)
  await commandKey(ui, 'Escape')
  requests[0].resolve(tessellateSolidNurbsSurface(requests[0].job.item))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-surface'])).toBe(false)
  await ui.click('Refresh surfaces')
  expect(requests).toHaveLength(2)
  requests[1].resolve(tessellateSolidNurbsSurface(requests[1].job.item))
  await flushClearance()
  expect(requests).toHaveLength(3)
  requests[2].resolve(tessellateSolidNurbsSurface(requests[2].job.item))
  await flushClearance()
  expect(ui.all().filter(n => n.props['data-surface'] === 'surface-a')).toHaveLength(64)
  expect(ui.all().filter(n => n.props['data-surface'] === 'surface-b')).toHaveLength(64)
  await ui.click('Surface A')
  const control = ui.all().find(n => n.tag === 'input' && n.parent && ui.text(n.parent).startsWith('U segments'))!
  control.props.onChange({ target: { value: '8', valueAsNumber: 8 } })
  await flushClearance()
  expect(requests).toHaveLength(4)
  expect(ui.all().some(n => n.props['data-surface'] === 'surface-a')).toBe(false)
  requests[3].resolve(tessellateSolidNurbsSurface(requests[3].job.item))
  await flushClearance()
  expect(ui.all().filter(n => n.props['data-surface'] === 'surface-a')).toHaveLength(128)
  await ui.click('↶')
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().filter(n => n.props['data-surface'] === 'surface-a')).toHaveLength(64)
})

it.each(['en', 'ru'])(
  'retries failed topology preparation on the same body without a cached null: %s',
  async locale => {
    topologyWorkerRun.mockRejectedValueOnce(Error('internal topology failure'))
    const ui = await mount({ locale })
    await ui.click('Cube')
    const before = ui.doc()
    await flushClearance()
    const retry = locale === 'ru' ? 'Повторить выбор граней' : 'Retry face selection'
    expect(ui.text(ui.all()[0])).toContain(
      locale === 'ru' ? 'Не удалось подготовить выбор граней.' : 'Could not prepare face selection.',
    )
    expect(ui.text(ui.all()[0])).not.toContain('internal topology failure')
    const requests = topologyWorkerRun.mock.calls.length
    await ui.click(retry)
    await flushClearance()
    expect(topologyWorkerRun.mock.calls.length).toBe(requests + 1)
    expect(ui.all().some(n => n.tag === 'button' && ui.text(n) === retry)).toBe(false)
    expect(ui.all().some(n => n.props['aria-label'] === 'topology-preparation')).toBe(false)
    expect(ui.doc()).toEqual(before)
  },
)

it.each(['success', 'failure'])(
  'ignores a late topology response after changing the selected body: %s',
  async outcome => {
    await geometryKernel.warmGeometryKernel()
    const make = (id: string, size: number) => {
      const brep = createBrepBox([0, 0, 0], [size, size, size])
      return { id, name: id, brep, mesh: tessellateNurbsBrep(brep, 2) }
    }
    const a = make('Topology A', 10),
      b = make('Topology B', 20)
    const requests: { job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }[] = []
    topologyWorkerRun.mockImplementation(
      job => new Promise((resolve, reject) => requests.push({ job, resolve, reject })),
    )
    const ui = await mount({}, stringifyMeshJson({ version: 1, sketches: [], bodies: [a, b] }))
    await ui.click(a.name)
    expect(requests.length).toBeGreaterThan(0)
    const old = requests.at(-1)!
    await ui.click(b.name)
    const current = requests.at(-1)!
    expect(current).not.toBe(old)
    if (outcome === 'failure') old.reject(Error('obsolete topology failure'))
    else old.resolve(solidTopology(old.job.mesh))
    await flushClearance()
    expect(ui.text(ui.all()[0])).not.toContain('obsolete topology failure')
    expect(ui.all().some(n => n.tag === 'button' && ui.text(n) === 'Retry face selection')).toBe(false)
    expect(ui.button(b.name).props['aria-pressed']).toBe(true)
    expect(ui.all().some(n => n.props['aria-label'] === 'topology-preparation')).toBe(true)
    current.resolve(solidTopology(current.job.mesh))
    await flushClearance()
    expect(ui.all().some(n => n.props['aria-label'] === 'topology-preparation')).toBe(false)
    expect(ui.button(b.name).props['aria-pressed']).toBe(true)
    expect(ui.doc().bodies.map(body => body.id)).toEqual([a.id, b.id])
  },
)

it('drops authored edge responses after changing the body or leaving edge mode', async () => {
  await geometryKernel.warmGeometryKernel()
  const { solidBodyEdges } = await import('../src/kernel/solidBodyEdges')
  const make = (id: string, size: number) => {
    const brep = createBrepBox([0, 0, 0], [size, size, size])
    return { id, name: id, brep, mesh: tessellateNurbsBrep(brep, 2) }
  }
  const a = make('Edges A', 10),
    b = make('Edges B', 20),
    requests: { job: MainSolidJob; resolve: (value: unknown) => void }[] = []
  bodyEdgesWorkerRun.mockImplementation(job => new Promise(resolve => requests.push({ job, resolve })))
  const ui = await mount({}, stringifyMeshJson({ version: 1, sketches: [], bodies: [a, b] }))
  await ui.click(a.name)
  await ui.click('Pick edges')
  const old = requests.at(-1)!
  expect(old.job.body.id).toBe(a.id)
  await ui.click(b.name)
  const current = requests.at(-1)!
  expect(current.job.body.id).toBe(b.id)
  old.resolve(solidBodyEdges(old.job.body))
  await flushClearance()
  expect(ui.all().filter(n => n.props['data-topology-edge'])).toHaveLength(0)
  expect(ui.all().some(n => n.props['aria-label'] === 'body-edges')).toBe(true)
  current.resolve(solidBodyEdges(current.job.body))
  await flushClearance()
  expect(ui.all().filter(n => n.props['data-topology-edge'])).toHaveLength(b.brep.edges.length)
  await ui.click(a.name)
  const late = requests.at(-1)!
  await ui.click('Pick bodies')
  late.resolve(solidBodyEdges(late.job.body))
  await flushClearance()
  expect(ui.all().filter(n => n.props['data-topology-edge'])).toHaveLength(0)
  expect(ui.all().some(n => n.props['aria-label'] === 'body-edges')).toBe(false)
  expect(ui.doc().bodies.map(body => body.id)).toEqual([a.id, b.id])
})

it('does not apply a late sketch plane after selecting another body', async () => {
  await geometryKernel.warmGeometryKernel()
  const { prepareSolidFaceSketch } = await import('../src/kernel/solidFaceSketch')
  const make = (id: string, size: number) => {
    const brep = createBrepBox([0, 0, 0], [size, size, size])
    return { id, name: id, brep, mesh: tessellateNurbsBrep(brep, 2) }
  }
  const a = make('Plane A', 10),
    b = make('Plane B', 20),
    requests: { job: MainSolidJob; resolve: (value: unknown) => void }[] = []
  faceSketchWorkerRun.mockImplementation(job => new Promise(resolve => requests.push({ job, resolve })))
  const ui = await mount({}, stringifyMeshJson({ version: 1, sketches: [], bodies: [a, b] })),
    svg = ui.svg(),
    camera = defaultDirectCamera()
  const face = solidTopology(a.mesh).faces.find(f => f.normal[2] > 0.99)!,
    triangle = face.triangles[0]
  const expected = Array.from(a.mesh.indices.slice(triangle * 3, triangle * 3 + 3), i =>
    projectDirectPoint(Array.from(a.mesh.positions.slice(i * 3, i * 3 + 3)), camera)
      .slice(0, 2)
      .join(','),
  ).join(' ')
  await ui.click('On face')
  await ui.pointer(
    ui.all(svg).find(n => n.tag === 'polygon' && n.props['data-body'] === a.id && n.props.points === expected)!,
  )
  await flushClearance()
  await flushClearance()
  expect(requests).toHaveLength(1)
  expect(ui.all().some(n => n.props['aria-label'] === 'face-sketch-preparation')).toBe(true)
  await ui.click(b.name)
  requests[0].resolve(prepareSolidFaceSketch(requests[0].job.body, requests[0].job.face))
  await flushClearance()
  expect(ui.button(b.name).props['aria-pressed']).toBe(true)
  expect(ui.all().some(n => n.props['aria-label'] === 'face-sketch-preparation')).toBe(false)
  expect(ui.text(ui.all()[0])).not.toContain('Draw on the highlighted face')
  expect(ui.doc().sketches).toHaveLength(0)
})

it('discards body snap responses after hiding a body and retries failed visible targets', async () => {
  await geometryKernel.warmGeometryKernel()
  const { bodySnapGeometry } = await import('../src/kernel/solidSnapGeometry')
  const make = (id: string, size: number) => {
    const brep = createBrepBox([0, 0, 0], [size, size, size])
    return { id, name: id, brep, mesh: tessellateNurbsBrep(brep, 2) }
  }
  const a = make('Snaps A', 10),
    b = make('Snaps B', 20)
  const requests: { job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }[] = []
  bodySnapsWorkerRun.mockImplementation(
    job => new Promise((resolve, reject) => requests.push({ job, resolve, reject })),
  )
  const ui = await mount({}, stringifyMeshJson({ version: 1, sketches: [], bodies: [a, b] })),
    before = ui.doc()
  await flushClearance()
  const old = requests.at(-1)!
  expect(old.job.body.id).toBe(a.id)
  await ui.click('Hide: ' + a.name)
  await flushClearance()
  const current = requests.at(-1)!
  expect(current.job.body.id).toBe(b.id)
  old.resolve(bodySnapGeometry(old.job.body))
  await flushClearance()
  expect(ui.all().some(n => n.props['aria-label'] === 'snap-preparation')).toBe(true)
  expect(requests.at(-1)).toBe(current)
  current.reject(Error('controlled snap failure'))
  await flushClearance()
  expect(ui.all().some(n => n.props['aria-label'] === 'snap-preparation')).toBe(false)
  expect(ui.text(ui.all()[0])).toContain('Snaps unavailable: ' + b.id)
  await ui.click('Refresh snaps')
  await flushClearance()
  const retry = requests.at(-1)!
  expect(retry).not.toBe(current)
  expect(retry.job.body.id).toBe(b.id)
  retry.resolve(bodySnapGeometry(retry.job.body))
  await flushClearance()
  expect(ui.all().some(n => n.props['aria-label'] === 'snap-preparation')).toBe(false)
  expect(ui.all().some(n => n.props.role === 'alert' && ui.text(n).includes('Snaps unavailable'))).toBe(false)
  expect(ui.doc()).toEqual(before)
})

it('rebuilds snap targets after deletion and undo without accepting the previous snapshot result', async () => {
  await geometryKernel.warmGeometryKernel()
  const { bodySnapGeometry } = await import('../src/kernel/solidSnapGeometry')
  const make = (id: string, size: number) => {
    const brep = createBrepBox([0, 0, 0], [size, size, size])
    return { id, name: id, brep, mesh: tessellateNurbsBrep(brep, 2) }
  }
  const a = make('History snaps A', 10),
    b = make('History snaps B', 20)
  const requests: { job: MainSolidJob; resolve: (value: unknown) => void }[] = []
  bodySnapsWorkerRun.mockImplementation(job => new Promise(resolve => requests.push({ job, resolve })))
  const ui = await mount({}, stringifyMeshJson({ version: 1, sketches: [], bodies: [a, b] })),
    before = ui.doc()
  await flushClearance()
  const old = requests.at(-1)!
  expect(old.job.body.id).toBe(a.id)
  await ui.click(a.name)
  await ui.click('Delete')
  await flushClearance()
  expect(ui.doc().bodies.map(body => body.id)).toEqual([b.id])
  const current = requests.at(-1)!
  expect(current.job.body.id).toBe(b.id)
  old.resolve(bodySnapGeometry(old.job.body))
  await flushClearance()
  expect(requests.at(-1)).toBe(current)
  expect(ui.all().some(n => n.props['aria-label'] === 'snap-preparation')).toBe(true)
  current.resolve(bodySnapGeometry(current.job.body))
  await flushClearance()
  expect(ui.all().some(n => n.props['aria-label'] === 'snap-preparation')).toBe(false)
  await ui.click('↶')
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  const restored = requests.at(-1)!
  expect(restored).not.toBe(current)
  expect(restored.job.body.id).toBe(a.id)
  restored.resolve(bodySnapGeometry(restored.job.body))
  await flushClearance()
  expect(requests.at(-1)).toBe(restored)
  expect(ui.all().some(n => n.props['aria-label'] === 'snap-preparation')).toBe(false)
  expect(ui.doc()).toEqual(before)
})

it('blocks drawing with incomplete sketch snaps, discards cancelled replies and retries', async () => {
  await geometryKernel.warmGeometryKernel()
  const { sketchSnapGeometry } = await import('../src/app/modelingSnaps')
  const requests: { job: MainSolidJob; resolve: (value: unknown) => void }[] = []
  sketchSnapsWorkerRun.mockImplementation(job => new Promise(resolve => requests.push({ job, resolve })))
  const fixture = {
    version: 1,
    bodies: [],
    sketches: [
      {
        id: 'target',
        name: 'Target',
        closed: true,
        points: [
          [0, 0],
          [10, 0],
          [10, 10],
          [0, 10],
        ],
      },
    ],
  }
  const ui = await mount({}, JSON.stringify(fixture)),
    before = ui.doc()
  await ui.click('Rectangle · R')
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  await ui.pointer(svg, 30, -30)
  svg.props.onPointermove(ui.event(svg, 50, -50))
  svg.props.onPointerup(ui.event(svg, 50, -50))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('Sketch snaps are not ready')
  const old = requests.at(-1)!
  await commandKey(ui, 'Escape')
  old.resolve(sketchSnapGeometry(old.job.sketch))
  await flushClearance()
  expect(ui.all().some(n => n.props['aria-label'] === 'sketch-snap-preparation')).toBe(false)
  expect(ui.button('Refresh sketch snaps')).toBeDefined()
  await ui.click('Refresh sketch snaps')
  const current = requests.at(-1)!
  expect(current).not.toBe(old)
  current.resolve(sketchSnapGeometry(current.job.sketch))
  await flushClearance()
  await ui.click('Rectangle · R')
  await ui.pointer(svg, 30, -30)
  svg.props.onPointermove(ui.event(svg, 50, -50))
  svg.props.onPointerup(ui.event(svg, 50, -50))
  await flushClearance()
  expect(ui.doc().sketches).toHaveLength(2)
  expect(ui.doc().sketches[0]).toEqual(before.sketches[0])
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('previews point trimming, cancels without edits and commits the retained end with undo', async () => {
  await geometryKernel.warmGeometryKernel()
  const { evaluateNurbsCurve } = await import('../src/kernel/nurbsCurve')
  const source = {
    version: 1,
    bodies: [],
    sketches: [],
    curves: [
      {
        id: 'arc',
        name: 'Trim target',
        curve: {
          degree: 2,
          knots: [0, 0, 0, 1, 1, 1],
          controlPoints: [
            [10, 0, 0],
            [10, 10, 0],
            [0, 10, 0],
          ],
          weights: [1, Math.SQRT1_2, 1],
        },
      },
    ],
  }
  const ui = await mount({}, JSON.stringify(source)),
    before = ui.doc()
  await ui.click('Trim target')
  await ui.click('Trim NURBS at point')
  expect(
    ui.all().some(n => n.props['aria-label'] === 'Cut point X'),
    ui.text(ui.all()[0]),
  ).toBe(true)
  for (const [axis, value] of [
    ['X', '8 mm'],
    ['Y', '6 mm'],
    ['Z', '0 mm'],
  ]) {
    ui.all()
      .find(n => n.props['aria-label'] === 'Cut point ' + axis)!
      .props['onUpdate:modelValue'](value)
    await flushClearance()
  }
  ui.all()
    .find(n => n.props['aria-label'] === 'Retain endpoint')!
    .props.onChange({ target: { value: 'end' } })
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-preview'] === 'point-trim' && n.props.points.split(' ').length === 49)).toBe(
    true,
  )
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'point-trim-cut')).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-preview'] === 'point-trim')).toBe(false)
  await ui.click('Trim NURBS at point')
  ui.all()
    .find(n => n.props['aria-label'] === 'Cut point X')!
    .props['onUpdate:modelValue']('10 mm')
  ui.all()
    .find(n => n.props['aria-label'] === 'Cut point Y')!
    .props['onUpdate:modelValue']('0 mm')
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Curve endpoint')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  ui.all()
    .find(n => n.props['aria-label'] === 'Cut point X')!
    .props['onUpdate:modelValue']('8 mm')
  ui.all()
    .find(n => n.props['aria-label'] === 'Cut point Y')!
    .props['onUpdate:modelValue']('6 mm')
  ui.all()
    .find(n => n.props['aria-label'] === 'Retain endpoint')!
    .props.onChange({ target: { value: 'end' } })
  await flushClearance()
  await ui.click('Apply · Enter')
  const trimmed = ui.doc().curves![0]
  expect(trimmed.id).toBe('arc')
  expect(trimmed.curve.controlPoints).not.toEqual(before.curves![0].curve.controlPoints)
  const point = evaluateNurbsCurve(trimmed.curve, trimmed.curve.knots[trimmed.curve.degree]).point
  expect(point[0]).toBeCloseTo(8, 7)
  expect(point[1]).toBeCloseTo(6, 7)
  const changed = ui.doc()
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(changed)
})

it('discards obsolete point trim previews after input changes and Escape', async () => {
  await geometryKernel.warmGeometryKernel()
  const { applySolidNurbsEdit } = await import('../src/kernel/solidNurbsEdit')
  const requests: { job: MainSolidJob; resolve: (value: unknown) => void }[] = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'nurbsEdit' && job.options.kind === 'trim-point'
      ? new Promise(resolve => requests.push({ job, resolve }))
      : undefined,
  )
  const source = {
    version: 1,
    bodies: [],
    sketches: [],
    curves: [
      {
        id: 'line',
        name: 'Trim line',
        curve: {
          degree: 1,
          knots: [0, 0, 1, 1],
          controlPoints: [
            [0, 0, 0],
            [10, 0, 0],
          ],
          weights: [1, 1],
        },
      },
    ],
  }
  const ui = await mount({}, JSON.stringify(source)),
    before = ui.doc()
  await ui.click('Trim line')
  await ui.click('Trim NURBS at point')
  const old = requests.at(-1)!
  ui.all()
    .find(n => n.props['aria-label'] === 'Cut point X')!
    .props['onUpdate:modelValue']('6 mm')
  await flushClearance()
  const current = requests.at(-1)!
  expect(current).not.toBe(old)
  old.resolve(applySolidNurbsEdit(old.job.document, old.job.options))
  await flushClearance()
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  current.resolve(applySolidNurbsEdit(current.job.document, current.job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-preview'] === 'point-trim')).toBe(false)
})

it('invalidates screen trim requests on another click, numeric mode and Escape', async () => {
  await geometryKernel.warmGeometryKernel()
  const requests: { job: MainSolidJob; resolve: (value: unknown) => void }[] = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'nurbsEdit' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const source = {
    version: 1,
    bodies: [],
    sketches: [],
    curves: [
      {
        id: 'line',
        name: 'Trim line',
        curve: {
          degree: 1,
          knots: [0, 0, 1, 1],
          controlPoints: [
            [0, 0, 10],
            [10, 0, 20],
          ],
          weights: [1, 1],
        },
      },
    ],
  }
  const ui = await mount({}, JSON.stringify(source)),
    before = ui.doc()
  await ui.click('Trim line')
  await ui.click('Trim NURBS at point')
  const target = () =>
    ui.all(ui.svg()).find(n => n.tag === 'polyline' && n.props.stroke === '#ffc977' && n.props.onPointerdown)!
  await ui.pointer(target(), 11, 12)
  await flushClearance()
  const old = requests.at(-1)!
  expect(old.job.options).toMatchObject({ kind: 'trim-screen-point', point: [11, 12], keep: 'start' })
  expect(old.job.options.matrix.flat().every(Number.isFinite)).toBe(true)
  await ui.pointer(target(), 13, 14)
  await flushClearance()
  const current = requests.at(-1)!
  expect(current).not.toBe(old)
  old.resolve(structuredClone(before))
  await flushClearance()
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  await ui.click('Enter coordinates')
  expect(requests.at(-1)!.job.options.kind).toBe('trim-point')
  current.resolve(structuredClone(before))
  await flushClearance()
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  const numeric = requests.at(-1)!
  await commandKey(ui, 'Escape')
  numeric.resolve(structuredClone(before))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-preview'] === 'point-trim')).toBe(false)
})

it('updates section diagnostics without materializing a history geometry copy', async () => {
  const { DirectHistory } = await import('../src/app/directModeling')
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  const read = vi.spyOn(DirectHistory.prototype, 'document', 'get')
  try {
    await ui.click('Body diagnostics')
    const offset = ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Section offset, mm')!
    offset.props['onUpdate:modelValue']('6 mm')
    await flushClearance()
    expect(ui.all().some(n => n.props['data-diagnostic'] === 'section')).toBe(true)
    expect(read).not.toHaveBeenCalled()
    expect(ui.doc()).toEqual(before)
  } finally {
    read.mockRestore()
  }
})

it('invalidates section previews on malformed input and explains a zero normal at its fields', async () => {
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Body diagnostics')
  const normal = (axis: string) => ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Normal ' + axis)!
  const count = () =>
    previewWorkerRun.mock.calls.filter(([job]) => job.kind === 'brepTool' && job.options.kind === 'display').length
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'section')).toBe(true)
  const requests = count()
  normal('X').props['onUpdate:modelValue']('invalid')
  await flushClearance()
  expect(normal('X').props['aria-invalid']).toBe(true)
  expect(count()).toBe(requests)
  const localError = normal('X').props['aria-errormessage']
  expect(localError).toBeTruthy()
  expect(normal('X').props['aria-describedby'].split(' ')).toEqual(['solid-section-error', localError])
  expect(ui.all().some(n => n.props.id === localError && ui.text(n) === 'Enter a finite number')).toBe(true)
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'section')).toBe(false)
  expect(ui.text(ui.all()[0])).toContain('Section not checked. Correct the highlighted plane fields.')
  expect(ui.button('Retry diagnostics').props.disabled).toBe(true)
  normal('X').props['onUpdate:modelValue']('0')
  normal('Z').props['onUpdate:modelValue']('0')
  await flushClearance()
  expect(normal('X').props['aria-errormessage']).toBeUndefined()
  expect(normal('X').props['aria-describedby']).toBe('solid-section-error')
  expect(ui.all().some(n => n.props.id === localError)).toBe(false)
  expect(ui.text(ui.all()[0])).toContain('The plane normal is zero or outside the numeric range.')
  expect(
    ui.all().find(n => n.props.role === 'group' && n.props['aria-label'] === 'Plane normal')!.props['aria-invalid'],
  ).toBe(true)
  expect(normal('Z').props['aria-describedby']).toBe('solid-section-error')
  await ui.click('XY plane')
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'section')).toBe(true)
  expect(ui.doc()).toEqual(before)
})

it('retries failed diagnostic workers without modifying the body', async () => {
  let displayRequests = 0
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'brepTool' && job.options.kind === 'display' && displayRequests++ === 0
      ? Promise.reject(Error('display worker failed'))
      : undefined,
  )
  contactWorkerRun.mockRejectedValueOnce(Error('contact worker failed'))
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Body diagnostics')
  expect(ui.text(ui.all()[0])).toContain('Could not inspect the selected body mesh. Retry the inspection.')
  expect(ui.text(ui.all()[0])).toContain('Self-intersection inspection incomplete. Retry;')
  expect(ui.all().find(n => n.props['data-testid'] === 'diagnostic-body')!.props['data-body-id']).toBe('b')
  await ui.click('Retry diagnostics')
  expect(displayRequests).toBe(2)
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'section')).toBe(true)
  expect(ui.text(ui.all()[0])).not.toContain('display worker failed')
  expect(ui.text(ui.all()[0])).not.toContain('contact worker failed')
  expect(ui.doc()).toEqual(before)
})

it('ignores an in-flight diagnostic result when a plane field becomes invalid', async () => {
  const { applySolidBrepTool } = await import('../src/kernel/solidBrepTool')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'brepTool' && job.options.kind === 'display'
      ? new Promise(resolve => requests.push({ job, resolve }))
      : undefined,
  )
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Body diagnostics')
  const before = ui.doc(),
    old = requests[0]
  const offset = () => ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Section offset, mm')!
  offset().props['onUpdate:modelValue']('')
  await flushClearance()
  old.resolve(applySolidBrepTool(old.job.document, old.job.options))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'section')).toBe(false)
  expect(ui.text(ui.all()[0])).toContain('Section not checked. Correct the highlighted plane fields.')
  expect(ui.doc()).toEqual(before)
  offset().props['onUpdate:modelValue']('6 mm')
  await flushClearance()
  const latest = requests.at(-1)!
  expect(latest).not.toBe(old)
  latest.resolve(applySolidBrepTool(latest.job.document, latest.job.options))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'section')).toBe(true)
  expect(ui.doc()).toEqual(before)
})

it('navigates all detected contacts and never calls an incomplete empty scan clean', async () => {
  const mesh = {
    positions: new Float64Array([0, 0, 0, 2, 0, 0, 0, 2, 0]),
    indices: new Uint32Array([0, 1, 2, 0, 1, 2, 0, 1, 2]),
  }
  const ui = await mount({
    initialDocument: { version: 1, sketches: [], bodies: [{ id: 'overlap', name: 'Overlap', mesh }] },
  })
  await ui.click('Overlap')
  await ui.click('Body diagnostics')
  const before = ui.doc()
  expect(ui.text(ui.all()[0])).toContain('Contacts found: 3')
  expect(ui.all().filter(n => n.props['data-diagnostic'] === 'intersection')).toHaveLength(3)
  expect(ui.all().filter(n => n.props['data-diagnostic'] === 'intersection-selected')).toHaveLength(2)
  await ui.click('Next contact')
  expect(ui.text(ui.all()[0])).toContain('Disallowed triangle contact: 1 / 3')
  await ui.click('Next contact')
  expect(ui.text(ui.all()[0])).toContain('Disallowed triangle contact: 2 / 3')
  expect(ui.button('Next contact').props.disabled).toBe(true)
  await ui.click('Previous contact')
  expect(ui.text(ui.all()[0])).toContain('Disallowed triangle contact: 1 / 3')
  contactWorkerRun.mockResolvedValueOnce({
    contacts: [],
    contact: null,
    triangleIds: [],
    lines: [],
    complete: false,
    stopReason: 'work-limit',
    work: 200_000,
    maxWork: 200_000,
    maxContacts: 10_000,
    relativeTolerance: 1e-9,
    scope: 'display-mesh-all-contacts',
  })
  await ui.click('Retry diagnostics')
  expect(ui.text(ui.all()[0])).toContain('Inspection is incomplete.')
  expect(ui.text(ui.all()[0])).not.toContain('No disallowed mesh contacts found')
  const effort = ui.all().find(n => n.props['aria-label'] === 'Contact inspection effort')!
  effort.props['onUpdate:modelValue'](1_000_000)
  await flushClearance()
  expect(contactWorkerRun.mock.calls.at(-1)![0].maxWork).toBe(1_000_000)
  expect(ui.text(ui.all()[0])).toContain('Contacts found: 3')
  expect(ui.doc()).toEqual(before)
})

it('discards a contact report computed with an older inspection effort', async () => {
  const { inspectSolidIntersections } = await import('../src/kernel/solidDiagnostics')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  contactWorkerRun.mockImplementation(job => new Promise(resolve => requests.push({ job, resolve })))
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Body diagnostics')
  const before = ui.doc()
  const old = requests[0],
    effort = ui.all().find(n => n.props['aria-label'] === 'Contact inspection effort')!
  effort.props['onUpdate:modelValue'](1_000_000)
  await flushClearance()
  const current = requests.at(-1)!
  expect(current.job.maxContacts).toBe(50_000)
  old.resolve(inspectSolidIntersections(old.job.mesh))
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Inspecting mesh contacts…')
  expect(ui.text(ui.all()[0])).not.toContain('No disallowed mesh contacts found')
  current.resolve(
    inspectSolidIntersections(current.job.mesh, { maxWork: current.job.maxWork, maxContacts: current.job.maxContacts }),
  )
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('No disallowed mesh contacts found')
  expect(ui.doc()).toEqual(before)
})

it('shows bounded edge distance, rejects stale inputs, and clears canceled witnesses', async () => {
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  measurementWorkerRun.mockImplementation(job =>
    job.kind === 'curveDistance' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount({ seedDocument: cylinderSeed() })
  await ui.click('Imported cylinder')
  await ui.click('Properties')
  await ui.click('Measurements')
  await ui.click('Distance between edges')
  const before = ui.doc(),
    field = () => ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Edge B')!
  const result = {
    method: 'interval-de-boor-pair-subdivision',
    distanceIntervalMm: [2, 2.0001],
    parameters: [0, 0],
    points: [
      [0, 0, 0],
      [0, 0, 2],
    ],
    pointEnclosures: [
      [
        [0, 0],
        [0, 0],
        [0, 0],
      ],
      [
        [0, 0],
        [0, 0],
        [2, 2],
      ],
    ],
    converged: true,
    reason: 'tolerance',
    cells: 5,
    maxCells: 10000,
    toleranceMm: 0.001,
  }
  expect(requests).toHaveLength(1)
  field().props['onUpdate:modelValue'](3)
  await flushClearance()
  requests[0].resolve(result)
  await flushClearance()
  expect(ui.all().some(n => n.props['data-measurement'] === 'edge-distance')).toBe(false)
  requests[1].resolve({ ...result, converged: false, reason: 'work-limit', distanceIntervalMm: [1, 3] })
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Calculation incomplete')
  expect(ui.all().some(n => n.props['data-measurement'] === 'edge-distance')).toBe(true)
  field().props['onUpdate:modelValue'](2)
  await flushClearance()
  await commandKey(ui, 'Escape')
  requests[2].resolve(result)
  await flushClearance()
  expect(ui.all().some(n => n.props['data-measurement'] === 'edge-distance')).toBe(false)
  await ui.click('Properties')
  await ui.click('Measurements')
  await flushClearance()
  field().props['onUpdate:modelValue'](9999)
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Choose an existing edge B.')
  expect(ui.doc()).toEqual(before)
})

it('discards surface-distance reports after budget changes, selection changes and Escape', async () => {
  await geometryKernel.warmGeometryKernel()
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  measurementWorkerRun.mockImplementation(job =>
    job.kind === 'surfaceDistance' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const fixture = readFileSync('tests/fixtures/solid-surface-boundary.json', 'utf8'),
    ui = await mount({}, fixture)
  await ui.click('Surface A')
  await ui.click('Surface B', true)
  const before = ui.doc()
  await ui.click('Distance between surfaces')
  const field = () => ui.all().find(n => n.props['aria-label'] === 'Surface calculation budget')!
  const result = {
    method: 'interval-tensor-de-boor-pair-subdivision',
    scope: 'untrimmed-surfaces',
    distanceIntervalMm: [0.2499, 0.2501],
    parameters: [
      [1, 0],
      [0, 0],
    ],
    points: [
      [10, 0, 0],
      [10.25, 0, 0],
    ],
    pointEnclosures: [
      [
        [10, 10],
        [0, 0],
        [0, 0],
      ],
      [
        [10.25, 10.25],
        [0, 0],
        [0, 0],
      ],
    ],
    converged: true,
    reason: 'tolerance',
    cells: 1,
    maxCells: 10000,
    toleranceMm: 0.001,
  }
  field().props['onUpdate:modelValue'](100000)
  await flushClearance()
  requests[0].resolve(result)
  await flushClearance()
  expect(ui.all().some(n => n.props['data-measurement'] === 'surface-distance')).toBe(false)
  requests[1].resolve({
    ...result,
    maxCells: 100000,
    converged: false,
    reason: 'work-limit',
    distanceIntervalMm: [0.1, 0.3],
  })
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Calculation incomplete')
  expect(ui.all().some(n => n.props['data-measurement'] === 'surface-distance')).toBe(true)
  field().props['onUpdate:modelValue'](10000)
  await flushClearance()
  await commandKey(ui, 'Escape')
  requests[2].resolve(result)
  await flushClearance()
  expect(ui.all().some(n => n.props['data-measurement'] === 'surface-distance')).toBe(false)
  await ui.click('Distance between surfaces')
  await ui.click('Surface A')
  requests[3].resolve(result)
  await flushClearance()
  expect(ui.all().some(n => n.props['data-measurement'] === 'surface-distance')).toBe(false)
  expect(ui.doc()).toEqual(before)
})

it('discards stale face witnesses and keeps missing witnesses out of the viewport', async () => {
  await geometryKernel.warmGeometryKernel()
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  measurementWorkerRun.mockImplementation(job =>
    job.kind === 'faceDistance' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const fixture = JSON.parse(readFileSync('tests/fixtures/face-distance.json', 'utf8'))
  const ui = await mount({}, JSON.stringify(fixture.document))
  await ui.click('Plate with hole')
  await ui.click('Properties')
  await ui.click('Measurements')
  await ui.click('Distance between faces')
  const before = ui.doc(),
    field = () => ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Face A')!
  expect(requests).toHaveLength(1)
  field().props['onUpdate:modelValue'](10)
  await flushClearance()
  requests[0].resolve(fixture.result)
  await flushClearance()
  expect(ui.all().some(n => n.props['data-measurement'] === 'face-distance')).toBe(false)
  requests[1].resolve({
    ...fixture.result,
    converged: false,
    reason: 'domain-work-limit',
    distanceIntervalMm: [0, null],
    points: null,
    parameters: null,
    pointEnclosures: null,
  })
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Calculation incomplete')
  expect(ui.all().some(n => n.props['data-measurement'] === 'face-distance')).toBe(false)
  field().props['onUpdate:modelValue'](9)
  await flushClearance()
  await commandKey(ui, 'Escape')
  requests[2].resolve(fixture.result)
  await flushClearance()
  expect(ui.all().some(n => n.props['data-measurement'] === 'face-distance')).toBe(false)
  await ui.click('Properties')
  await ui.click('Measurements')
  await flushClearance()
  field().props['onUpdate:modelValue'](9999)
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Choose an existing face A.')
  expect(ui.doc()).toEqual(before)
})

it('invalidates global shell reports on budget changes, cancellation and invalid targets', async () => {
  await geometryKernel.warmGeometryKernel()
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  measurementWorkerRun.mockImplementation(job =>
    job.kind === 'shellDistance' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const fixture = JSON.parse(readFileSync('tests/fixtures/face-distance.json', 'utf8'))
  const ui = await mount({}, JSON.stringify(fixture.document))
  await ui.click('Plate with hole')
  await ui.click('Properties')
  await ui.click('Measurements')
  await ui.click('Distance between shells')
  expect(ui.text(ui.all()[0])).toContain('Choose a different body B.')
  expect(ui.all().some(n => n.props['data-measurement'] === 'distance')).toBe(false)
  expect(requests).toHaveLength(0)
  const target = () => ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Body B')!
  const budget = () => ui.all().find(n => n.props['aria-label'] === 'Shell calculation budget')!
  target().props['onUpdate:modelValue']('probe')
  await flushClearance()
  const before = ui.doc(),
    result = {
      ...fixture.result,
      method: 'interval-trimmed-face-pairs',
      scope: 'boundary-shells-bounded-joins',
      containment: 'not-classified',
      faces: [fixture.faceA, fixture.faceB],
      pairs: 60,
      evaluatedPairs: 1,
    }
  budget().props['onUpdate:modelValue'](1000000)
  await flushClearance()
  requests[0].resolve(result)
  await flushClearance()
  expect(ui.all().some(n => n.props['data-measurement'] === 'shell-distance')).toBe(false)
  requests[1].resolve({
    ...result,
    converged: false,
    reason: 'domain-work-limit',
    distanceIntervalMm: [0, null],
    points: null,
    parameters: null,
    pointEnclosures: null,
    faces: null,
  })
  await flushClearance()
  await vi.waitFor(() => expect(ui.text(ui.all()[0])).toContain('upper bound is unknown'))
  expect(ui.all().some(n => n.props['data-measurement'] === 'shell-distance')).toBe(false)
  budget().props['onUpdate:modelValue'](100000)
  await flushClearance()
  await commandKey(ui, 'Escape')
  requests[2].resolve(result)
  await flushClearance()
  expect(ui.all().some(n => n.props['data-measurement'] === 'shell-distance')).toBe(false)
  await ui.click('Properties')
  await ui.click('Measurements')
  await flushClearance()
  target().props['onUpdate:modelValue']('plate')
  await flushClearance()
  expect(target().props['aria-invalid']).toBe(true)
  expect(ui.text(ui.all()[0])).toContain('Choose a different body B.')
  expect(ui.doc()).toEqual(before)
})

it('invalidates a pending transform on malformed input and rebuilds when validity returns', async () => {
  const { applySolidSceneEdit } = await import('../src/kernel/solidSceneEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'sceneEdit' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Transform selection')
  quantityField(ui, 'X').props['onUpdate:modelValue']('5')
  await flushClearance()
  const old = requests.at(-1)!,
    count = requests.length
  quantityField(ui, 'X').props['onUpdate:modelValue']('-')
  await flushClearance()
  expect(requests).toHaveLength(count)
  old.resolve(applySolidSceneEdit(old.job.document, old.job.options))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-preview-body'])).toBe(false)
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  quantityField(ui, 'X').props['onUpdate:modelValue']('5')
  await flushClearance()
  expect(requests).toHaveLength(count + 1)
  const fresh = requests.at(-1)!
  fresh.resolve(applySolidSceneEdit(fresh.job.document, fresh.job.options))
  await flushClearance()
  await commandKey(ui, 'Enter')
  expect(Math.min(...ui.doc().bodies[0].mesh.positions.filter((_, i) => i % 3 === 0))).toBeCloseTo(5)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it.each([
  ['Extrude', 'Height, mm', 'extrusion', '12'],
  ['Revolve', 'Angle, °', 'revolve', '180'],
  ['Fillet', 'Radius, mm', 'sketchEdit', '2'],
] as const)(
  'discards %s preview on invalid quantity and resumes at the same value',
  async (command, field, kind, value) => {
    const { applySolidRevolve } = await import('../src/kernel/solidRevolve')
    const { applyDirectExtrusionProfile } = await import('../src/app/directExtrusion')
    const { applySolidSketchEdit } = await import('../src/kernel/solidSketchEdit')
    const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
    previewWorkerRun.mockImplementation(job =>
      job.kind === kind ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
    )
    const ui = await mount()
    await ui.click('Profile')
    const before = ui.doc()
    const compute = (job: MainSolidJob) =>
      kind === 'revolve'
        ? applySolidRevolve(job.document, job.options)
        : kind === 'extrusion'
          ? applyDirectExtrusionProfile(job.document, job.options)
          : applySolidSketchEdit(job.document, job.options)
    vi.useFakeTimers()
    try {
      await ui.click(command)
      quantityField(ui, field).props['onUpdate:modelValue'](value)
      await vi.advanceTimersByTimeAsync(100)
      await flushClearance()
      const old = requests.at(-1)!,
        count = requests.length
      expect(old).toBeDefined()
      quantityField(ui, field).props['onUpdate:modelValue']('-')
      await vi.advanceTimersByTimeAsync(100)
      await flushClearance()
      expect(requests).toHaveLength(count)
      old.resolve(compute(old.job))
      await flushClearance()
      await commandKey(ui, 'Enter')
      expect(ui.doc()).toEqual(before)
      expect(ui.button('Apply · Enter').props.disabled).toBe(true)
      quantityField(ui, field).props['onUpdate:modelValue'](value)
      await vi.advanceTimersByTimeAsync(100)
      await flushClearance()
      expect(requests).toHaveLength(count + 1)
      const fresh = requests.at(-1)!
      fresh.resolve(compute(fresh.job))
      await flushClearance()
      await ui.click('Apply · Enter')
      expect(ui.doc()).not.toEqual(before)
      await ui.click('↶')
      expect(ui.doc()).toEqual(before)
    } finally {
      vi.useRealTimers()
    }
  },
)

it.each([
  ['Lock', false],
  ['Lock', true],
  ['Hide', false],
  ['Hide', true],
] as const)('invalidates body preview on %s with completed=%s', async (action, completed) => {
  const { applySolidBodyEdit } = await import('../src/kernel/solidBodyEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? undefined : new Promise(resolve => requests.push({ job, resolve })),
  )
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Split')
  quantityField(ui, 'Distance, mm').props['onUpdate:modelValue']('5 mm')
  await flushClearance()
  const pending = [...requests],
    latest = pending.at(-1)!
  if (completed) {
    latest.resolve(applySolidBodyEdit(latest.job.document, latest.job.options))
    await flushClearance()
    expect(ui.button('Apply · Enter').props.disabled).toBe(false)
  }
  await ui.click(action + ': Cube')
  for (const request of pending) request.resolve(applySolidBodyEdit(request.job.document, request.job.options))
  await flushClearance()
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props.class === 'operation-card')).toBe(false)
  expect(ui.all().some(n => n.props['data-preview-body'])).toBe(false)
  expect(ui.button('Cube').props.disabled).toBe(true)
  await ui.click((action === 'Lock' ? 'Unlock' : 'Show') + ': Cube')
  await ui.click('Cube')
  await ui.click('Split')
  quantityField(ui, 'Distance, mm').props['onUpdate:modelValue']('5 mm')
  await flushClearance()
  const current = requests.at(-1)!
  expect(pending).not.toContain(current)
  current.resolve(applySolidBodyEdit(current.job.document, current.job.options))
  await flushClearance()
  await commandKey(ui, 'Enter')
  expect(ui.doc().bodies).toHaveLength(2)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('retries a failed body calculation without changing inputs or adding history before Apply', async () => {
  const { applySolidBodyEdit } = await import('../src/kernel/solidBodyEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument'
      ? undefined
      : new Promise((resolve, reject) => requests.push({ job, resolve, reject })),
  )
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Split')
  quantityField(ui, 'Distance, mm').props['onUpdate:modelValue']('5 mm')
  await flushClearance()
  const failed = requests.at(-1)!
  failed.reject(Error('worker unavailable'))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  await ui.click('Retry calculation')
  const retry = requests.at(-1)!
  expect(retry).not.toBe(failed)
  expect(retry.job).toEqual(failed.job)
  expect(ui.button('Retry calculation').props.disabled).toBe(true)
  retry.resolve(applySolidBodyEdit(retry.job.document, retry.job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).not.toContain('worker unavailable')
  expect(ui.button('Retry calculation').props.disabled).toBe(false)
  const count = requests.length
  await commandKey(ui, 'Enter')
  await flushClearance()
  expect(requests).toHaveLength(count)
  expect(ui.doc().bodies).toHaveLength(2)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Split')
  expect(ui.all().some(node => node.tag === 'button' && ui.text(node) === 'Retry calculation')).toBe(false)
})

it.each([
  ['CAD_CRASH', 'The calculation stopped unexpectedly'],
  ['CAD_TIMEOUT', 'The calculation timed out'],
  ['CAD_TRANSPORT', 'A valid calculation result could not be received'],
  ['CAD_PROTOCOL', 'A valid calculation result could not be received'],
  ['BREP_RESOURCE_LIMIT', 'The calculation budget was exhausted'],
  ['BREP_ANALYSIS_INDETERMINATE', 'Calculation accuracy is unconfirmed'],
] as const)('explains %s body failures with a recovery action', async (code, message) => {
  const requests: Array<{ reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? undefined : new Promise((_resolve, reject) => requests.push({ reject })),
  )
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Split')
  const keys = ui.all().find(n => String(n.props.class ?? '').includes('command-keys'))!
  expect(ui.text(keys)).not.toContain('Enter')
  expect(ui.text(keys)).toContain('Esc')
  requests.at(-1)!.reject(Object.assign(Error('internal implementation detail'), { code }))
  await flushClearance()
  const text = ui.text(ui.all()[0])
  expect(text).toContain(message)
  expect(text).toContain('The model is unchanged')
  expect(text).not.toContain('internal implementation detail')
  expect(ui.doc()).toEqual(before)
  if (code === 'BREP_RESOURCE_LIMIT' || code === 'BREP_ANALYSIS_INDETERMINATE') expect(text).toContain('Cube: ')
  expect(ui.button('Retry calculation').props.disabled).toBe(false)
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
})

it.each([
  ['BREP_RESOURCE_LIMIT', 'Исчерпан лимит вычислений'],
  ['BREP_ANALYSIS_INDETERMINATE', 'Точность расчёта не подтверждена'],
] as const)('localizes %s body failures in Russian without changing the model', async (code, message) => {
  const requests: Array<{ reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument' ? undefined : new Promise((_resolve, reject) => requests.push({ reject })),
  )
  const ui = await mount({ locale: 'ru' })
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Разрезать')
  requests.at(-1)!.reject(Object.assign(Error('internal implementation detail'), { code }))
  await flushClearance()
  const text = ui.text(ui.all()[0])
  expect(text).toContain('Cube: ' + message)
  expect(text).toContain('Модель не изменена')
  expect(text).not.toContain('internal implementation detail')
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
})

it('opens guided subtraction without cloning the history for every selected body', async () => {
  const { DirectHistory } = await import('../src/app/directModeling')
  const first = await mount(),
    cube = first.doc().bodies[0]
  const bodies = ['A', 'B', 'C'].map(id => ({ ...structuredClone(cube), id, name: id }))
  const ui = await mount({}, stringifyMeshJson({ version: 1, sketches: [], bodies }))
  await ui.click('A')
  await ui.click('B', true)
  await ui.click('C', true)
  const before = ui.doc(),
    read = vi.spyOn(DirectHistory.prototype, 'document', 'get')
  try {
    await ui.click('Subtract: A − B')
    expect(read).not.toHaveBeenCalled()
    expect(ui.doc()).toEqual(before)
    await commandKey(ui, 'Escape')
    expect(ui.doc()).toEqual(before)
  } finally {
    read.mockRestore()
  }
})

it.each(['CAD_CRASH', 'CAD_TIMEOUT', 'CAD_TRANSPORT', 'CAD_PROTOCOL'])(
  'recovers Boolean from %s without changing operands or history on failure',
  async code => {
    const { applySolidBoolean } = await import('../src/kernel/solidBoolean')
    await import('../src/kernel/solidMinkowski')
    const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
    previewWorkerRun.mockImplementation(job =>
      job.kind === 'boolean' ? new Promise((resolve, reject) => requests.push({ job, resolve, reject })) : undefined,
    )
    const brep = createBrepCylinder(3, 5),
      mesh = tessellateNurbsBrep(brep, 4)
    const body = (id: string) => ({
      id,
      name: id,
      brep: structuredClone(brep),
      mesh: { positions: mesh.positions, indices: mesh.indices },
    })
    const ui = await mount({}, stringifyMeshJson({ version: 1, sketches: [], bodies: [body('Stock'), body('Cutter')] }))
    const before = ui.doc()
    await ui.click('Stock')
    await ui.click('Cutter', true)
    await ui.click('B-rep Union')
    requests[0].reject(Object.assign(Error('transport implementation detail'), { code }))
    await flushClearance()
    expect(ui.doc()).toEqual(before)
    expect(ui.text(ui.all()[0])).toContain('The model is unchanged')
    expect(ui.text(ui.all()[0])).not.toContain('transport implementation detail')
    if (code === 'CAD_CRASH') expect(ui.text(ui.all()[0])).toContain('Run the operation again with the selected bodies')
    await ui.click('B-rep Union')
    expect(requests[1].job).toEqual(requests[0].job)
    requests[1].resolve(applySolidBoolean(requests[1].job.document, requests[1].job.options))
    await flushClearance()
    expect(ui.doc().bodies).toHaveLength(1)
    await ui.click('↶')
    expect(ui.doc()).toEqual(before)
  },
)

it.each(['Extrude · E', 'Revolve'])(
  'retries %s preview after a worker crash and commits only the successful result',
  async command => {
    const { applyDirectExtrusionProfile } = await import('../src/app/directExtrusion')
    const { applySolidRevolve } = await import('../src/kernel/solidRevolve')
    const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
    previewWorkerRun.mockImplementation(job =>
      ['extrusion', 'revolve'].includes(job.kind)
        ? new Promise((resolve, reject) => requests.push({ job, resolve, reject }))
        : undefined,
    )
    const ui = await mount()
    await ui.click('Profile')
    const before = ui.doc()
    vi.useFakeTimers()
    try {
      await ui.click(command)
      await vi.advanceTimersByTimeAsync(100)
      requests[0].reject(Object.assign(Error('internal crash'), { code: 'CAD_CRASH' }))
      await flushClearance()
      expect(ui.text(ui.all()[0])).toContain('The calculation stopped unexpectedly')
      expect(ui.doc()).toEqual(before)
      expect(ui.button('Apply · Enter').props.disabled).toBe(true)
      await ui.click('Retry calculation')
      expect(ui.button('Retry calculation').props.disabled).toBe(true)
      await vi.advanceTimersByTimeAsync(100)
      const { id: _oldId, ...oldOptions } = requests[0].job.options,
        { id: _newId, ...newOptions } = requests[1].job.options
      expect(newOptions).toEqual(oldOptions)
      expect(requests[1].job.document).toEqual(requests[0].job.document)
      const job = requests[1].job
      requests[1].resolve(
        job.kind === 'extrusion'
          ? applyDirectExtrusionProfile(job.document, job.options)
          : applySolidRevolve(job.document, job.options),
      )
      await flushClearance()
      expect(ui.doc()).toEqual(before)
      expect(ui.button('Apply · Enter').props.disabled).toBe(false)
      await commandKey(ui, 'Enter')
      expect(requests).toHaveLength(2)
      expect(ui.doc().bodies).toHaveLength(before.bodies.length + 1)
      await ui.click('↶')
      expect(ui.doc()).toEqual(before)
    } finally {
      vi.useRealTimers()
    }
  },
)

it.each(['en', 'ru'])('C9 sweep smooth: Sweep builds a new body along an arc path (%s)', async locale => {
  await geometryKernel.warmGeometryKernel()
  const { circleNurbsCurve, circleNurbsArc } = await import('../src/kernel/nurbsConstructors')
  const seed = {
    version: 1,
    sketches: [],
    bodies: [],
    curves: [
      { id: 'prof', name: 'Ring profile', curve: circleNurbsCurve([20, 0, 0], [0, 1, 0], 2) },
      { id: 'arc', name: 'Arc path', curve: circleNurbsArc([0, 0, 0], [0, 0, 1], 20, 0, 90) },
    ],
  } as unknown as DirectDocument
  const ui = await mount({ locale }, stringifyMeshJson(seed))
  await ui.click('Ring profile')
  await ui.click('Arc path', true)
  const before = ui.doc()
  await ui.click(locale === 'ru' ? 'Перенос профиля по пути' : 'Sweep')
  await ui.click(locale === 'ru' ? 'Новое тело' : 'New body')
  await flushClearance()
  const field = ui.all().find(n => n.props['data-sweep-path-tolerance'] !== undefined)!
  expect(ui.text(field)).toContain(locale === 'ru' ? 'Точность гладкого пути, мм' : 'Smooth path tolerance, mm')
  const hint = ui
    .all()
    .find(
      n =>
        n.tag === 'small' && ui.text(n).includes(locale === 'ru' ? 'дуге, кругу или сплайну' : 'arc, circle or spline'),
    )
  expect(hint).toBeTruthy()
  await commandKey(ui, 'Enter')
  const after = ui.doc()
  expect(after.bodies).toHaveLength(1)
  expect(after.bodies[0].brep!.faces.length).toBeGreaterThan(2)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('C19 twists a sweep along its path and marks an angle a ring cannot take', async () => {
  await geometryKernel.warmGeometryKernel()
  const { circleNurbsCurve, polylineNurbsCurve } = await import('../src/kernel/nurbsConstructors')
  const profile = polylineNurbsCurve([
    [18, 0, -1],
    [22, 0, -1],
    [22, 0, 1],
    [18, 0, 1],
    [18, 0, -1],
  ])
  const seed = {
    version: 1,
    sketches: [],
    bodies: [],
    curves: [
      { id: 'prof', name: 'Bar profile', curve: profile },
      { id: 'ring', name: 'Ring path', curve: circleNurbsCurve([0, 0, 0], [0, 0, 1], 20) },
    ],
  } as unknown as DirectDocument
  const ui = await mount({ locale: 'en' }, stringifyMeshJson(seed))
  await ui.click('Bar profile')
  await ui.click('Ring path', true)
  await ui.click('Sweep')
  await ui.click('New body')
  const field = () => {
    const row = ui.all().find(n => n.props['data-sweep-twist'] !== undefined)!
    return ui.all(row).find(n => n.tag === 'input')!
  }
  const type = async (value: string) => {
    field().props['onUpdate:modelValue'](value)
    await flushClearance()
  }
  await type('90')
  await commandKey(ui, 'Enter')
  expect(ui.doc().bodies).toHaveLength(0)
  expect(field().props['aria-invalid']).toBe(true)
  await type('360')
  await commandKey(ui, 'Enter')
  expect(ui.doc().bodies).toHaveLength(1)
  expect(ui.doc().bodies[0].brep!.faces.length).toBeGreaterThan(100)
})

it('leads a sweep by a guide and shows where a guide is too short', async () => {
  await geometryKernel.warmGeometryKernel()
  const { polylineNurbsCurve } = await import('../src/kernel/nurbsConstructors')
  const curve = (id: string, name: string, points: number[][]) => ({
    id,
    name,
    curve: polylineNurbsCurve(points as [number, number, number][]),
  })
  const seed = {
    version: 1,
    sketches: [],
    bodies: [],
    curves: [
      curve('prof', 'Bar profile', [
        [-2, -1, 0],
        [2, -1, 0],
        [2, 1, 0],
        [-2, 1, 0],
        [-2, -1, 0],
      ]),
      curve('path', 'Up', [
        [0, 0, 0],
        [0, 0, 20],
      ]),
      curve('short', 'Short guide', [
        [3, 0, 0],
        [3, 0, 12],
      ]),
      curve('long', 'Long guide', [
        [3, 0, 0],
        [3, 3, 20],
      ]),
    ],
  } as unknown as DirectDocument
  const ui = await mount({ locale: 'ru' }, stringifyMeshJson(seed))
  await ui.click('Bar profile')
  await ui.click('Up', true)
  await ui.click('Перенос профиля по пути')
  await ui.click('Новое тело')
  const choose = async (id: string) => {
    const row = ui.all().find(n => n.props['data-sweep-guide'] !== undefined)!
    const select = ui.all(row).find(n => n.tag === 'select')!
    expect(
      ui
        .all(select)
        .filter(n => n.tag === 'option')
        .map(n => n.props.value),
    ).toEqual(['', 'short', 'long'])
    select.props['onUpdate:modelValue'](id)
    await flushClearance()
  }
  const marks = () => ui.all().filter(n => n.props['data-diagnostic'] === 'patch-gap')
  await choose('short')
  expect(ui.all().some(n => n.props['data-sweep-twist'] !== undefined)).toBe(false)
  await vi.waitFor(() => expect(marks()).toHaveLength(1))
  expect(ui.all().some(n => ui.text(n).includes('Направляющая кончается раньше пути'))).toBe(true)
  await choose('long')
  await vi.waitFor(() => expect(marks()).toHaveLength(0))
  await vi.waitFor(() =>
    expect(ui.all().some(n => n.props['data-diagnostic'] === 'sweep-guide' && ui.text(n).includes('от 3'))).toBe(true),
  )
  await commandKey(ui, 'Enter')
  expect(ui.doc().bodies).toHaveLength(1)
})

it('C9 sweep smooth: a path tighter than the profile is refused with the sweep path message', async () => {
  await geometryKernel.warmGeometryKernel()
  const { circleNurbsCurve, circleNurbsArc } = await import('../src/kernel/nurbsConstructors')
  const seed = {
    version: 1,
    sketches: [],
    bodies: [],
    curves: [
      { id: 'prof', name: 'Wide profile', curve: circleNurbsCurve([1.5, 0, 0], [0, 1, 0], 2) },
      { id: 'arc', name: 'Tight path', curve: circleNurbsArc([0, 0, 0], [0, 0, 1], 1.5, 0, 90) },
    ],
  } as unknown as DirectDocument
  const ui = await mount({}, stringifyMeshJson(seed))
  await ui.click('Wide profile')
  await ui.click('Tight path', true)
  const before = ui.doc()
  await ui.click('Sweep')
  await ui.click('New body')
  await flushClearance()
  await settle()
  await commandKey(ui, 'Enter')
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  const alert = ui.all().find(n => n.props.id === 'advanced-command-error')!
  expect(ui.text(alert)).toContain('bends tighter than the profile radius')
})

it.each(['Extrude · E', 'Revolve'])(
  'C9: %s offers Intersect and sends extra target bodies in one command',
  async command => {
    const requests: Array<{ kind: string; options: Record<string, unknown> }> = []
    const ui = await mount()
    await ui.click('Cube')
    await ui.click('Split')
    await ui.click('Apply · Enter')
    await settle()
    await ui.click('Profile')
    previewWorkerRun.mockImplementation(job => {
      if (['extrusion', 'revolve'].includes(job.kind))
        requests.push(job as { kind: string; options: Record<string, unknown> })
      return undefined
    })
    const bodies = ui.doc().bodies.map(b => b.id)
    expect(bodies.length).toBeGreaterThanOrEqual(2)
    vi.useFakeTimers()
    try {
      await ui.click(command)
      await vi.advanceTimersByTimeAsync(100)
      expect(ui.all().some(n => n.props['data-extra-targets'] !== undefined)).toBe(false)
      await ui.click('Intersect')
      await vi.advanceTimersByTimeAsync(100)
      expect(ui.button('Intersect').props['aria-checked']).toBe(true)
      const fieldset = ui.all().find(n => n.props['data-extra-targets'] !== undefined)!
      expect(ui.text(fieldset)).toContain('Also apply to bodies')
      const boxes = ui.all(fieldset).filter(n => n.tag === 'input')
      const primary = requests.at(-1)!.options.targetId
      expect(boxes.map(n => n.props.value)).toEqual(bodies.filter(id => id !== primary))
      boxes[0].props['onUpdate:modelValue']([boxes[0].props.value])
      await nextTick()
      await vi.advanceTimersByTimeAsync(100)
      expect(requests.at(-1)!.options).toMatchObject({
        operation: 'intersection',
        targetId: primary,
        targetIds: [boxes[0].props.value],
      })
      await ui.click('New')
      await vi.advanceTimersByTimeAsync(100)
      expect(requests.at(-1)!.options).toMatchObject({ operation: 'new', targetIds: [] })
    } finally {
      vi.useRealTimers()
    }
  },
)
it.each(['en', 'ru'])(
  'C9: Extrude sets its height up to a chosen planar face or construction plane (%s)',
  async locale => {
    const requests: Array<{ kind: string; options: { height: number; offset: number; sketchIds: string[] } }> = []
    const ui = await mount({ locale })
    await ui.click('Cube')
    await ui.click(locale === 'ru' ? 'Разрезать' : 'Split')
    await commandKey(ui, 'Enter')
    await settle()
    await ui.click('Profile')
    previewWorkerRun.mockImplementation(job => {
      if (job.kind === 'extrusion') requests.push(job as never)
      return undefined
    })
    const before = ui.doc()
    vi.useFakeTimers()
    try {
      await ui.click(locale === 'ru' ? 'Выдавить · E' : 'Extrude · E')
      await vi.advanceTimersByTimeAsync(100)
      const field = ui.all().find(n => n.props['data-extrude-up-to-plane'] !== undefined)!
      expect(ui.text(field)).toContain(locale === 'ru' ? 'Высота до грани или плоскости' : 'Height up to face or plane')
      const select = ui.all(field).find(n => n.tag === 'select')!
      const options = ui
        .all(select)
        .filter(n => n.tag === 'option')
        .map(n => n.props.value as string)
        .filter(Boolean)
      expect(options.slice(0, 3)).toEqual(['world:xy', 'world:yz', 'world:xz'])
      const sketch = before.sketches.find(s => s.id === requests.at(-1)!.options.sketchIds[0])!
      const faces = before.bodies.flatMap(b => planarFaceTargets(b))
      expect(options.filter(o => o.startsWith('face:'))).toEqual(faces.map(f => `face:${f.bodyId}:${f.face}`))
      const face = faces.find(f => {
        try {
          return Math.abs(extrudeHeightUpToPlane(sketch.plane, 0, f)) > 1e-3
        } catch {
          return false
        }
      })!
      select.props['onUpdate:modelValue'](`face:${face.bodyId}:${face.face}`)
      await nextTick()
      await vi.advanceTimersByTimeAsync(100)
      expect(requests.at(-1)!.options.height).toBeCloseTo(extrudeHeightUpToPlane(sketch.plane, 0, face), 5)
      const unreachable = faces.find(f => {
        try {
          extrudeHeightUpToPlane(sketch.plane, 0, f)
          return false
        } catch {
          return true
        }
      })!
      select.props['onUpdate:modelValue'](`face:${unreachable.bodyId}:${unreachable.face}`)
      await nextTick()
      expect(ui.all().some(n => n.props['data-up-to-error'] !== undefined)).toBe(true)
      expect(ui.doc()).toEqual(before)
    } finally {
      vi.useRealTimers()
    }
  },
)
it.each(['en', 'ru'])('C9: Extrude sets its height up to a planar face picked in the viewport (%s)', async locale => {
  const requests: Array<{ kind: string; options: { height: number; offset: number; sketchIds: string[] } }> = []
  const ui = await mount({ locale })
  await ui.click('Cube')
  await ui.click(locale === 'ru' ? 'Разрезать' : 'Split')
  await commandKey(ui, 'Enter')
  await settle()
  await ui.click('Profile')
  previewWorkerRun.mockImplementation(job => {
    if (job.kind === 'extrusion') requests.push(job as never)
    return undefined
  })
  const before = ui.doc()
  vi.useFakeTimers()
  try {
    await ui.click(locale === 'ru' ? 'Выдавить · E' : 'Extrude · E')
    await vi.advanceTimersByTimeAsync(100)
    const pick = () => ui.all().find(n => n.props['data-pick-up-to-face'] !== undefined)!
    expect(ui.text(pick())).toBe(locale === 'ru' ? 'Выбрать грань во вьюпорте' : 'Pick face in viewport')
    pick().props.onClick()
    await nextTick()
    expect(pick().props['aria-pressed']).toBe(true)
    expect(ui.text(pick())).toBe(
      locale === 'ru' ? 'Кликните грань тела во вьюпорте' : 'Click a body face in the viewport',
    )
    const sketch = before.sketches.find(s => s.id === requests.at(-1)!.options.sketchIds[0])!
    const reach = (f: ReturnType<typeof planarFaceTargets>[number] | null) => {
      try {
        return f ? Math.abs(extrudeHeightUpToPlane(sketch.plane, 0, f)) > 1e-3 : false
      } catch {
        return false
      }
    }
    const polygon = ui.all(ui.svg()).find(n => {
      if (n.tag !== 'polygon' || !n.props['data-body']) return false
      const body = before.bodies.find(b => b.id === n.props['data-body'])
      return !!body && reach(planarFaceTargetAtTriangle(body, Number(n.props['data-triangle'])))
    })!
    const body = before.bodies.find(b => b.id === polygon.props['data-body'])!,
      face = planarFaceTargetAtTriangle(body, Number(polygon.props['data-triangle']))!
    await ui.pointer(polygon)
    await vi.advanceTimersByTimeAsync(100)
    expect(pick().props['aria-pressed']).toBe(false)
    expect(requests.at(-1)!.options.height).toBeCloseTo(extrudeHeightUpToPlane(sketch.plane, 0, face), 5)
    expect(ui.doc()).toEqual(before)
  } finally {
    vi.useRealTimers()
  }
})
it.each(['en', 'ru'])('C9: Extrude sets its height up to the near or far side of a chosen body (%s)', async locale => {
  const requests: Array<{ kind: string; options: { height: number; offset: number; sketchIds: string[] } }> = []
  const ui = await mount({ locale })
  await ui.click('Cube')
  await ui.click(locale === 'ru' ? 'Разрезать' : 'Split')
  await commandKey(ui, 'Enter')
  await settle()
  await ui.click('Profile')
  previewWorkerRun.mockImplementation(job => {
    if (job.kind === 'extrusion') requests.push(job as never)
    return undefined
  })
  const before = ui.doc()
  vi.useFakeTimers()
  try {
    await ui.click(locale === 'ru' ? 'Выдавить · E' : 'Extrude · E')
    await vi.advanceTimersByTimeAsync(100)
    const field = ui.all().find(n => n.props['data-extrude-up-to'] !== undefined)!
    expect(ui.text(field)).toContain(locale === 'ru' ? 'Высота до тела' : 'Height up to body')
    const select = ui.all(field).find(n => n.tag === 'select')!
    const options = ui
      .all(select)
      .filter(n => n.tag === 'option')
      .map(n => n.props.value as string)
      .filter(Boolean)
    expect(options).toEqual(before.bodies.flatMap(b => [`near:${b.id}`, `far:${b.id}`]))
    const sketch = before.sketches.find(s => s.id === requests.at(-1)!.options.sketchIds[0])!
    let exercised = 0
    for (const side of ['near', 'far'] as const) {
      const body = before.bodies.find(b => {
        try {
          return Math.abs(extrudeHeightUpToBody(sketch.plane, 0, b, side)) > 1e-3
        } catch {
          return false
        }
      })
      if (!body) continue
      exercised++
      select.props['onUpdate:modelValue'](`${side}:${body.id}`)
      await nextTick()
      await vi.advanceTimersByTimeAsync(100)
      expect(requests.at(-1)!.options.height).toBeCloseTo(extrudeHeightUpToBody(sketch.plane, 0, body, side), 5)
    }
    expect(exercised).toBe(2)
    expect(ui.doc()).toEqual(before)
  } finally {
    vi.useRealTimers()
  }
})
it('C9: Extrude shapes its end by a chosen body until the height is changed', async () => {
  const requests: Array<{ options: { height: number; upToSurfaceId?: string } }> = []
  const brep = createBrepCylinder(3, 5),
    mesh = tessellateNurbsBrep(brep, 4)
  const ui = await mount({
    initialDocument: {
      version: 1,
      sketches: [
        {
          id: 'square',
          name: 'Square',
          closed: true,
          points: [
            [0, 0],
            [1, 0],
            [1, 1],
          ],
        },
      ],
      bodies: [{ id: 'rod', name: 'Rod', brep, mesh: { positions: mesh.positions, indices: mesh.indices } }],
    },
  })
  await ui.click('Square')
  previewWorkerRun.mockImplementation(job => {
    if (job.kind === 'extrusion') requests.push(job as never)
    return undefined
  })
  vi.useFakeTimers()
  try {
    await ui.click('Extrude · E')
    await vi.advanceTimersByTimeAsync(100)
    const select = ui
      .all(ui.all().find(n => n.props['data-extrude-up-to'] !== undefined)!)
      .find(n => n.tag === 'select')!
    const shaped = () => ui.all().some(n => n.props['data-up-to-surface'] !== undefined)
    expect(shaped()).toBe(false)
    select.props['onUpdate:modelValue']('surface:rod')
    await nextTick()
    await vi.advanceTimersByTimeAsync(100)
    expect(requests.at(-1)!.options).toMatchObject({ upToSurfaceId: 'rod', height: 5 })
    expect(shaped()).toBe(true)
    quantityField(ui, 'Height, mm').props['onUpdate:modelValue']('3')
    await nextTick()
    await vi.advanceTimersByTimeAsync(100)
    expect(requests.at(-1)!.options).toMatchObject({ height: 3 })
    expect(requests.at(-1)!.options).not.toHaveProperty('upToSurfaceId')
    expect(shaped()).toBe(false)
    // The old height typed again is still a flat end.
    quantityField(ui, 'Height, mm').props['onUpdate:modelValue']('5')
    await nextTick()
    await vi.advanceTimersByTimeAsync(100)
    expect(requests.at(-1)!.options).toMatchObject({ height: 5 })
    expect(requests.at(-1)!.options).not.toHaveProperty('upToSurfaceId')
  } finally {
    vi.useRealTimers()
  }
})
it('the Create button opens the shape bars out of the compact layout', async () => {
  const ui = await mount()
  const state = () => {
    const create = ui.all().find(n => n.props['data-solid-control'] === 'workspace.create')!
    const root = ui.all().find(n => String(n.props.class ?? '').includes('direct-workspace'))!
    return [create.props['aria-expanded'], String(root.props.class).includes('compact-workspace')]
  }
  expect(state()).toEqual([false, true])
  await ui.click('Create')
  expect(state()).toEqual([true, false])
  await ui.click('Create')
  expect(state()).toEqual([false, false])
})
it('C9: the viewport preview replaces extra target bodies before Apply', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Split')
  await ui.click('Apply · Enter')
  await settle()
  await ui.click('Profile')
  const before = ui.doc()
  previewWorkerRun.mockImplementation(job => {
    if (!['extrusion', 'revolve'].includes(job.kind)) return undefined
    const options = job.options as { targetIds?: string[] }
    // A difference that consumes every extra target: the primary stays, the extras vanish.
    return Promise.resolve({
      ...job.document,
      bodies: job.document.bodies.filter((b: { id: string }) => !options.targetIds?.includes(b.id)),
    })
  })
  vi.useFakeTimers()
  try {
    await ui.click('Extrude · E')
    await vi.advanceTimersByTimeAsync(100)
    await ui.click('Cut')
    await vi.advanceTimersByTimeAsync(100)
    const fieldset = ui.all().find(n => n.props['data-extra-targets'] !== undefined)!
    const extra = ui.all(fieldset).find(n => n.tag === 'input')!.props.value as string
    const drawn = () => ui.all().some(n => n.props['data-body'] === extra)
    expect(drawn()).toBe(true)
    ui.all(fieldset)
      .find(n => n.tag === 'input')!
      .props['onUpdate:modelValue']([extra])
    await nextTick()
    await vi.advanceTimersByTimeAsync(100)
    expect(drawn()).toBe(false)
    expect(ui.doc()).toEqual(before)
    ui.all(ui.all().find(n => n.props['data-extra-targets'] !== undefined)!)
      .find(n => n.tag === 'input')!
      .props['onUpdate:modelValue']([])
    await nextTick()
    await vi.advanceTimersByTimeAsync(100)
    expect(drawn()).toBe(true)
  } finally {
    vi.useRealTimers()
  }
})
it('C9: the extra target list is labelled in Russian', async () => {
  const ui = await mount({ locale: 'ru' })
  await ui.click('Cube')
  await ui.click('Разрезать')
  await commandKey(ui, 'Enter')
  await settle()
  await ui.click('Profile')
  expect(ui.doc().bodies).toHaveLength(2)
  await ui.click('Выдавить · E')
  await settle(250)
  await ui.click('Пересечь')
  await settle(250)
  const fieldset = ui.all().find(n => n.props['data-extra-targets'] !== undefined)!
  expect(ui.text(fieldset)).toContain('Также применить к телам')
})

it.each([
  ['Extrude · E', false],
  ['Extrude · E', true],
  ['Revolve', false],
  ['Revolve', true],
] as const)('ignores cancelled retry for %s with late failure=%s after reopening', async (command, lateFailure) => {
  const { applyDirectExtrusionProfile } = await import('../src/app/directExtrusion')
  const { applySolidRevolve } = await import('../src/kernel/solidRevolve')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    ['extrusion', 'revolve'].includes(job.kind)
      ? new Promise((resolve, reject) => requests.push({ job, resolve, reject }))
      : undefined,
  )
  const ui = await mount()
  await ui.click('Profile')
  const before = ui.doc()
  vi.useFakeTimers()
  const result = (job: MainSolidJob) =>
    job.kind === 'extrusion'
      ? applyDirectExtrusionProfile(job.document, job.options)
      : applySolidRevolve(job.document, job.options)
  try {
    await ui.click(command)
    await vi.advanceTimersByTimeAsync(100)
    requests[0].reject(Object.assign(Error('first failure'), { code: 'CAD_CRASH' }))
    await flushClearance()
    await ui.click('Retry calculation')
    await vi.advanceTimersByTimeAsync(100)
    const cancelled = requests[1]
    await commandKey(ui, 'Escape')
    await ui.click(command)
    await vi.advanceTimersByTimeAsync(100)
    expect(ui.all().some(n => n.tag === 'button' && ui.text(n) === 'Retry calculation')).toBe(false)
    if (lateFailure) cancelled.reject(Error('obsolete retry failure'))
    else cancelled.resolve(result(cancelled.job))
    await flushClearance()
    await commandKey(ui, 'Enter')
    expect(ui.doc()).toEqual(before)
    expect(ui.button('Apply · Enter').props.disabled).toBe(true)
    expect(ui.text(ui.all()[0])).not.toContain('obsolete retry failure')
    expect(ui.all().some(n => n.props['data-preview-body'])).toBe(false)
    requests[2].resolve(result(requests[2].job))
    await flushClearance()
    await commandKey(ui, 'Enter')
    expect(ui.doc().bodies).toHaveLength(before.bodies.length + 1)
    await ui.click('↶')
    expect(ui.doc()).toEqual(before)
  } finally {
    vi.useRealTimers()
  }
})

it.each([
  ['Extrude · E', false],
  ['Extrude · E', true],
  ['Revolve', false],
  ['Revolve', true],
] as const)('refreshes %s after destination group change with late failure=%s', async (command, lateFailure) => {
  const { applyDirectExtrusionProfile } = await import('../src/app/directExtrusion')
  const { applySolidRevolve } = await import('../src/kernel/solidRevolve')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    ['extrusion', 'revolve'].includes(job.kind)
      ? new Promise((resolve, reject) => requests.push({ job, resolve, reject }))
      : undefined,
  )
  const ui = await mount({
    seedDocument: {
      version: 1,
      sketches: [
        {
          id: 's',
          name: 'Profile',
          closed: true,
          points: [
            [0, 0],
            [10, 0],
            [10, 10],
            [0, 10],
          ],
        },
      ],
      bodies: [],
      groups: [{ name: 'Destination', source: '' }],
    },
  })
  await ui.click('Profile')
  const before = ui.doc()
  const result = (job: MainSolidJob) =>
    job.kind === 'extrusion'
      ? applyDirectExtrusionProfile(job.document, job.options)
      : applySolidRevolve(job.document, job.options)
  vi.useFakeTimers()
  try {
    await ui.click(command)
    await vi.advanceTimersByTimeAsync(100)
    expect(requests).toHaveLength(1)
    await ui.click('Active group: Destination')
    await vi.advanceTimersByTimeAsync(100)
    expect(requests).toHaveLength(2)
    if (lateFailure) requests[0].reject(Error('obsolete destination preview'))
    else requests[0].resolve(result(requests[0].job))
    await flushClearance()
    expect(ui.doc()).toEqual(before)
    expect(ui.button('Apply · Enter').props.disabled).toBe(true)
    expect(ui.text(ui.all()[0])).not.toContain('obsolete destination preview')
    expect(ui.all().some(n => n.props['data-preview-body'])).toBe(false)
    requests[1].resolve(result(requests[1].job))
    await flushClearance()
    await commandKey(ui, 'Enter')
    expect(ui.doc().bodies).toHaveLength(1)
    expect(ui.doc().bodies[0].group).toBe('Destination')
    await ui.click('↶')
    expect(ui.doc()).toEqual(before)
  } finally {
    vi.useRealTimers()
  }
})

it.each(['Fillet', 'DogEar', 'Circular copies'])('retries sketch command %s after a worker failure', async command => {
  const { applySolidSketchEdit } = await import('../src/kernel/solidSketchEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'sketchEdit' ? new Promise((resolve, reject) => requests.push({ job, resolve, reject })) : undefined,
  )
  const ui = await mount()
  await ui.click('Profile')
  const before = ui.doc()
  await ui.click(command)
  const failed = requests.at(-1)!
  failed.reject(Object.assign(Error('internal transport detail'), { code: 'CAD_TRANSPORT' }))
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('A valid calculation result could not be received')
  expect(ui.doc()).toEqual(before)
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  await ui.click('Retry calculation')
  const retry = requests.at(-1)!
  const { copyIds: _oldIds, ...oldOptions } = failed.job.options,
    { copyIds: _newIds, ...newOptions } = retry.job.options
  expect(newOptions).toEqual(oldOptions)
  expect(retry.job.document).toEqual(failed.job.document)
  expect(ui.button('Retry calculation').props.disabled).toBe(true)
  retry.resolve(applySolidSketchEdit(retry.job.document, retry.job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.button('Apply · Enter').props.disabled).toBe(false)
  const count = requests.length
  await commandKey(ui, 'Enter')
  await flushClearance()
  expect(requests).toHaveLength(count)
  expect(ui.doc()).not.toEqual(before)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it.each(
  ['Fillet', 'DogEar', 'Circular copies'].flatMap(command => [false, true].map(failure => ({ command, failure }))),
)('refreshes sketch $command after group change; late failure=$failure', async ({ command, failure }) => {
  const { applySolidSketchEdit } = await import('../src/kernel/solidSketchEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'sketchEdit' ? new Promise((resolve, reject) => requests.push({ job, resolve, reject })) : undefined,
  )
  const ui = await mount({
    seedDocument: {
      version: 1,
      sketches: [
        {
          id: 's',
          name: 'Profile',
          closed: true,
          points: [
            [0, 0],
            [10, 0],
            [10, 10],
            [0, 10],
          ],
        },
      ],
      bodies: [],
      groups: [{ name: 'Destination', source: '' }],
    },
  })
  await ui.click('Profile')
  const before = ui.doc()
  await ui.click(command)
  const old = requests.at(-1)!
  await ui.click('Active group: Destination')
  const current = requests.at(-1)!
  expect(current).not.toBe(old)
  if (failure) old.reject(Error('obsolete sketch group'))
  else old.resolve(applySolidSketchEdit(old.job.document, old.job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(ui.text(ui.all()[0])).not.toContain('obsolete sketch group')
  current.resolve(applySolidSketchEdit(current.job.document, current.job.options))
  await flushClearance()
  await commandKey(ui, 'Enter')
  await flushClearance()
  expect(ui.doc()).not.toEqual(before)
  if (command === 'Circular copies')
    for (const sketch of ui.doc().sketches.filter(s => s.id !== 's')) expect(sketch.group).toBe('Destination')
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('cancels obsolete pair inspection when enabling within-face diagnostics', async () => {
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    ['faceContacts', 'selfIntersection'].includes(job.kind)
      ? new Promise(resolve => requests.push({ job, resolve }))
      : undefined,
  )
  const brep = createBrepBox([0, 0, 0], [10, 10, 10]),
    mesh = tessellateNurbsBrep(brep, 2)
  const ui = await mount(
    {},
    stringifyMeshJson({ version: 1, sketches: [], bodies: [{ id: 'exact', name: 'Exact', brep, mesh }] }),
  )
  await ui.click('Exact')
  const before = ui.doc()
  await ui.click('Body diagnostics')
  await ui.click('Inspect face contacts')
  const old = requests.at(-1)!
  const toggle = ui
    .all()
    .find(
      n =>
        n.tag === 'input' &&
        n.props.type === 'checkbox' &&
        n.parent &&
        ui.text(n.parent).includes('Inspect within faces'),
    )!
  toggle.props['onUpdate:modelValue'](true)
  await flushClearance()
  const latest = requests.at(-1)!
  expect(latest.job.kind).toBe('selfIntersection')
  expect(latest.job.maxSpans).toBe(10000)
  old.resolve({ pairs: [], contactPairCount: 99 })
  await flushClearance()
  expect(ui.text(ui.all()[0])).not.toContain('Contacts: 99')
  latest.resolve({
    pairs: [],
    absenceProven: false,
    faces: [{ face: 2, result: null }],
    contactPairCount: 0,
    sharedBoundaryPairCount: 0,
    unresolvedPairCount: 1,
    unvisitedPairs: 0,
  })
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Absence of self-intersections is unproven')
  expect(ui.text(ui.all()[0])).toContain('Unvisited or unproven faces: 3')
  expect(ui.doc()).toEqual(before)
})

it('hides rear faces of a closed B-rep in CPU view while preserving two-sided mesh display', async () => {
  const closed = await mount({ seedDocument: cylinderSeed() })
  await flushClearance()
  const count = (ui: Awaited<ReturnType<typeof mount>>) =>
    ui.all(ui.svg()).filter(n => n.tag === 'polygon' && n.props['data-body'] === 'imported-cylinder').length
  const doc = closed.doc(),
    before = JSON.stringify(doc)
  expect(count(closed)).toBeGreaterThan(0)
  const meshOnly = structuredClone(doc)
  delete meshOnly.bodies[0].brep
  const open = await mount({ seedDocument: meshOnly })
  await flushClearance()
  expect(count(open)).toBe(meshOnly.bodies[0].mesh.indices.length / 3)
  expect(JSON.stringify(closed.doc())).toBe(before)
})

it.each(['variable', 'corner'])('locates an oversized %s fillet and recovers without losing history', async mode => {
  const ui = await mount()
  await ui.click('Box')
  const before = ui.doc(),
    body = before.bodies.at(-1)!,
    brep = body.brep!
  const max = [0, 1, 2].map(axis => Math.max(...brep.vertices.map(v => v.point[axis])))
  const vertex = brep.vertices.findIndex(v => v.point.every((x, i) => x === max[i]))
  const indexes =
    mode === 'corner'
      ? brep.edges.flatMap((e, i) => (e.vertices.includes(vertex) ? [i] : []))
      : [
          brep.edges.findIndex(e => {
            const [a, b] = e.vertices.map(v => brep.vertices[v].point)
            return a[0] === b[0] && a[1] === b[1]
          }),
        ]
  await ui.click('Edges')
  for (const [i, index] of indexes.entries()) {
    const edge = ui.all(ui.svg()).find(n => n.props['data-topology-edge'] === brep.topologyIds!.edges[index])!
    edge.props.onPointerdown({ ...ui.event(edge), shiftKey: i > 0 })
    await nextTick()
  }
  await ui.click('Fillet 3D')
  ui.all()
    .find(n => n.tag === 'select' && n.props['aria-label'] === 'Fillet type')!
    .props['onUpdate:modelValue'](mode)
  await flushClearance()
  quantityField(ui, mode === 'variable' ? 'Radius A, mm' : 'Radius / size, mm').props['onUpdate:modelValue']('30')
  // One end inside its faces would be enough to hold the round.
  if (mode === 'variable') quantityField(ui, 'Radius B, mm').props['onUpdate:modelValue']('40')
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain(body.name + ' · edges ')
  expect(ui.text(ui.all()[0])).toContain('Reduce the radius or chamfer size')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(ui.doc()).toEqual(before)
  for (const index of indexes)
    expect(
      ui.all(ui.svg()).find(n => n.props['data-topology-edge'] === brep.topologyIds!.edges[index])!.props.stroke,
    ).toBe('#f87171')
  quantityField(ui, mode === 'variable' ? 'Radius A, mm' : 'Radius / size, mm').props['onUpdate:modelValue']('1')
  if (mode === 'variable') quantityField(ui, 'Radius B, mm').props['onUpdate:modelValue']('2')
  await flushClearance()
  expect(ui.button('Apply · Enter').props.disabled).toBe(false)
  await ui.click('Apply · Enter')
  const after = ui.doc()
  expect(after).not.toEqual(before)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(after)
})

it('renders material opacity and keeps geometry intact through history and reload', async () => {
  const ui = await mount()
  await ui.click('Box')
  await ui.click('Properties')
  const before = ui.doc(),
    body = before.bodies.at(-1)!
  const change = async (value: string) => {
    ui.all()
      .find(n => n.tag === 'input' && n.props['aria-label'] === 'Opacity')!
      .props.onChange({ target: { value } })
    await flushClearance()
  }
  await change('0.35')
  expect(ui.doc().bodies.at(-1)!.material?.opacity).toBe(0.35)
  expect(ui.doc().bodies.at(-1)!.brep).toEqual(body.brep)
  expect(ui.doc().bodies.at(-1)!.mesh).toEqual(body.mesh)
  const polygons = () => ui.all(ui.svg()).filter(n => n.tag === 'polygon' && n.props['data-body'] === body.id)
  expect(polygons().length).toBeGreaterThanOrEqual(12)
  expect(polygons().every(n => n.props.opacity === 0.35 && n.props.stroke === 'none')).toBe(true)
  const after = ui.doc()
  await change('1.1')
  expect(ui.doc()).toEqual(after)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(after)
  const restored = await mount({}, ui.serialized())
  expect(restored.doc()).toEqual(after)
})

it('maps CPU split fragments back to their original selectable face', async () => {
  const ui = await mount()
  await ui.click('Box')
  await ui.click('Properties')
  ui.all()
    .find(n => n.tag === 'input' && n.props['aria-label'] === 'Opacity')!
    .props.onChange({ target: { value: '0.35' } })
  await flushClearance()
  const before = ui.doc(),
    body = before.bodies.at(-1)!,
    faces = solidTopology(body.mesh).faces
  await ui.click('Faces')
  await flushClearance()
  const fragments = ui.all(ui.svg()).filter(n => n.tag === 'polygon' && n.props['data-body'] === body.id)
  expect(fragments.length).toBeGreaterThan(body.mesh.indices.length / 3)
  for (const fragment of fragments) {
    const triangle = Number(fragment.props['data-triangle']),
      expected = faces.findIndex(f => f.triangles.includes(triangle))
    expect(expected).toBeGreaterThanOrEqual(0)
    ui.all()
      .find(n => n.props['aria-label'] === 'Select face')!
      .props['onUpdate:modelValue'](-1)
    await flushClearance()
    fragment.props.onPointerdown(ui.event(fragment))
    await flushClearance()
    const highlighted = ui
      .all(ui.svg())
      .filter(
        n =>
          n.tag === 'polygon' && n.props['data-body'] === body.id && String(n.props.style?.color).startsWith('hsl(40 '),
      )
    expect(highlighted.length).toBeGreaterThan(0)
    expect([...new Set(highlighted.map(n => Number(n.props['data-triangle'])))].sort((a, b) => a - b)).toEqual(
      [...faces[expected].triangles].sort((a, b) => a - b),
    )
  }
  expect(ui.doc()).toEqual(before)
})

it('reports approximate CPU transparency and clears the status after reducing the scene', async () => {
  const { TransparentBsp } = await import('../src/render/transparentBsp')
  const ui = await mount()
  await ui.click('Box')
  await ui.click('Properties')
  const fail = vi.spyOn(TransparentBsp.prototype, 'ordered').mockImplementation(() => {
    throw Error('Transparency operation limit exceeded')
  })
  try {
    ui.all()
      .find(n => n.tag === 'input' && n.props['aria-label'] === 'Opacity')!
      .props.onChange({ target: { value: '0.35' } })
    await flushClearance()
    const before = ui.doc()
    expect(ui.all().some(n => n.props['aria-label'] === 'transparency-limit')).toBe(true)
    expect(ui.all(ui.svg()).some(n => n.props['data-body'])).toBe(true)
    await ui.click('Scene')
    await ui.click('Hide: ' + before.bodies.at(-1)!.name)
    expect(ui.all().some(n => n.props['aria-label'] === 'transparency-limit')).toBe(false)
    expect(ui.doc()).toEqual(before)
  } finally {
    fail.mockRestore()
  }
})

it('reuses CPU transparency geometry during orbit and invalidates it after scene and material edits', async () => {
  const build = vi.spyOn(transparencyKernel, 'buildTransparentBsp')
  try {
    const ui = await mount()
    await ui.click('Box')
    await ui.click('Properties')
    const opacity = () => ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Opacity')!
    opacity().props.onChange({ target: { value: '0.35' } })
    await flushClearance()
    const before = ui.doc(),
      svg = ui.svg(),
      down = { ...ui.event(svg, 0, 0), button: 2 }
    svg.props.onPointerdown(down)
    await flushClearance()
    const calls = build.mock.calls.length,
      points = () =>
        ui
          .all(svg)
          .filter(n => n.props['data-body'])
          .map(n => n.props.points)
    const initial = points()
    for (let i = 1; i <= 5; i++) {
      svg.props.onPointermove({ ...ui.event(svg, i * 10, i * 4), button: 2 })
      await flushClearance()
    }
    expect(build.mock.calls.length).toBe(calls)
    expect(points()).not.toEqual(initial)
    expect(ui.doc()).toEqual(before)
    svg.props.onPointerup({ ...ui.event(svg, 50, 20), button: 2 })
    await flushClearance()
    const settled = build.mock.calls.length
    await ui.click('Box')
    await flushClearance()
    expect(build.mock.calls.length).toBeGreaterThan(settled)
    const edited = ui.doc()
    await ui.click('↶')
    expect(ui.doc()).toEqual(before)
    await ui.click('↷')
    expect(ui.doc()).toEqual(edited)
    await ui.click('Scene')
    const target = edited.bodies.at(-1)!
    ui.all()
      .find(n => n.props['data-scene-key'] === 'object:' + target.id)!
      .children.find(n => n.tag === 'button')!
      .props.onClick({ shiftKey: false })
    await flushClearance()
    await ui.click('Properties')
    const materialCalls = build.mock.calls.length
    opacity().props.onChange({ target: { value: '0.5' } })
    await flushClearance()
    expect(build.mock.calls.length).toBeGreaterThan(materialCalls)
    expect(ui.doc().bodies).toHaveLength(edited.bodies.length)
    expect(ui.doc().bodies.find(b => b.id === target.id)!.material?.opacity).toBe(0.5)
  } finally {
    build.mockRestore()
  }
})

it('refreshes transparent world fragments after smooth refinement and orbit settle without changing the cylinder', async () => {
  const { prepareSolidDisplay } = await import('../src/kernel/solidDisplayPreparation')
  const build = vi.spyOn(transparencyKernel, 'buildTransparentBsp'),
    requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  displayWorkerRun.mockImplementation(job => new Promise(resolve => requests.push({ job, resolve })))
  try {
    const seed = cylinderSeed()
    seed.bodies[0].material = { name: 'Glass', color: '#2288dd', opacity: 0.35 }
    const ui = await mount({ seedDocument: seed })
    await flushClearance()
    const before = ui.doc(),
      svg = ui.svg()
    const geometry = () =>
      ui
        .all(svg)
        .filter(n => n.props['data-body'] === 'imported-cylinder')
        .map(n => n.props.points)
    const coarse = geometry(),
      calls = build.mock.calls.length
    expect(requests).toHaveLength(1)
    requests[0].resolve(prepareSolidDisplay(requests[0].job.mesh, requests[0].job.brep))
    await flushClearance()
    expect(build.mock.calls.length).toBeGreaterThan(calls)
    const smooth = geometry()
    expect(smooth).not.toEqual(coarse)
    svg.props.onPointerdown({ ...ui.event(svg), button: 2 })
    await flushClearance()
    const moving = build.mock.calls.length
    svg.props.onPointermove({ ...ui.event(svg, 20, 10), button: 2 })
    await flushClearance()
    expect(build.mock.calls.length).toBe(moving)
    svg.props.onPointerup({ ...ui.event(svg, 20, 10), button: 2 })
    await flushClearance()
    expect(build.mock.calls.length).toBeGreaterThan(moving)
    expect(ui.doc()).toEqual(before)
    await ui.click('Smooth B-rep display')
    expect(geometry()).not.toEqual(smooth)
    expect(ui.doc()).toEqual(before)
  } finally {
    build.mockRestore()
  }
})

it('invalidates transparent world fragments for changed Push Pull preview and clears them on Escape', async () => {
  const build = vi.spyOn(transparencyKernel, 'buildTransparentBsp')
  try {
    const ui = await mount()
    await ui.click('Cube')
    await ui.click('Properties')
    ui.all()
      .find(n => n.props['aria-label'] === 'Opacity')!
      .props.onChange({ target: { value: '0.35' } })
    await flushClearance()
    const before = ui.doc()
    await ui.click('Faces')
    await ui.pointer(ui.all(ui.svg()).find(n => n.props['data-body'])!)
    const calls = build.mock.calls.length
    await ui.click('Push / Pull')
    await flushClearance()
    expect(build.mock.calls.length).toBeGreaterThan(calls)
    const preview = () =>
      ui
        .all(ui.svg())
        .filter(n => n.props['data-preview-body'])
        .map(n => n.props.points)
    const initial = preview()
    expect(initial.length).toBeGreaterThan(0)
    const previewCalls = build.mock.calls.length
    quantityField(ui, 'Distance, mm').props['onUpdate:modelValue']('3')
    await flushClearance()
    expect(build.mock.calls.length).toBeGreaterThan(previewCalls)
    expect(preview()).not.toEqual(initial)
    expect(ui.doc()).toEqual(before)
    await commandKey(ui, 'Escape')
    expect(preview()).toEqual([])
    expect(ui.doc()).toEqual(before)
    expect(ui.all(ui.svg()).some(n => n.props['data-body'] === before.bodies[0].id)).toBe(true)
  } finally {
    build.mockRestore()
  }
})

it('keeps working cylinder fragment lighting equal to the original face shade across orbit cameras', async () => {
  const { directFaceShade } = await import('../src/app/directModelingTools')
  const seed = cylinderSeed()
  seed.bodies[0].material = { name: 'Glass', color: '#2288dd', opacity: 0.35 }
  const ui = await mount({ seedDocument: seed })
  await ui.click('Smooth B-rep display')
  await ui.click('Imported cylinder')
  const before = ui.doc(),
    svg = ui.svg(),
    initial = defaultDirectCamera()
  svg.props.onPointerdown({ ...ui.event(svg), button: 2 })
  await flushClearance()
  for (const [x, y] of [
    [0, 0],
    [30, 10],
    [-40, 35],
    [85, -40],
  ]) {
    svg.props.onPointermove({ ...ui.event(svg, x, y), button: 2 })
    await flushClearance()
    const camera = { yaw: initial.yaw - x * 0.007, pitch: Math.max(-1.5, Math.min(1.5, initial.pitch + y * 0.007)) }
    const fragments = ui.all(svg).filter(n => n.props['data-body'] === 'imported-cylinder')
    expect(fragments.length).toBeGreaterThan(0)
    for (const fragment of fragments) {
      const shade = Number(String(fragment.props.style.color).match(/45% ([\d.]+)%/)?.[1])
      expect(shade).toBe(directFaceShade(before.bodies[0].mesh, Number(fragment.props['data-triangle']), camera))
    }
  }
  svg.props.onPointerup({ ...ui.event(svg, 85, -40), button: 2 })
  await flushClearance()
  expect(ui.doc()).toEqual(before)
})

it('explains how to fix an insufficient closed sweep section count and keeps the document unchanged', async () => {
  const profile = {
    id: 'profile',
    name: 'Profile',
    curve: {
      degree: 1,
      knots: [0, 0, 1, 1],
      controlPoints: [
        [1, 0, 0],
        [1.2, 0, 0],
      ],
      weights: [1, 1],
    },
  }
  const path = {
    id: 'path',
    name: 'Path',
    curve: {
      degree: 2,
      knots: [0, 0, 0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1, 1, 1],
      controlPoints: [
        [1, 0, 0],
        [1, 1, 0],
        [0, 1, 0],
        [-1, 1, 0],
        [-1, 0, 0],
        [-1, -1, 0],
        [0, -1, 0],
        [1, -1, 0],
        [1, 0, 0],
      ],
      weights: Array.from({ length: 9 }, (_, i) => (i % 2 ? Math.SQRT1_2 : 1)),
    },
  }
  const ui = await mount({ seedDocument: { version: 1, bodies: [], sketches: [], curves: [profile, path] } })
  await ui.click('Profile')
  await ui.click('Path', true)
  const before = ui.doc()
  await ui.click('Sweep')
  ui.all()
    .find(n => n.props['aria-label'] === 'Sweep orientation')!
    .props['onUpdate:modelValue']('framed')
  await flushClearance()
  ui.all()
    .find(n => n.props['aria-label'] === 'Sweep sections')!
    .props['onUpdate:modelValue'](3)
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Use at least 4 sections for a closed path.')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
})

it('prepares incompatible Coons weights with budget refusal, cancel and exact source history', async () => {
  const points = [
    [
      [0, 0, 0],
      [2, 0, 0],
    ],
    [
      [0, 2, 0],
      [2, 2, 0],
    ],
    [
      [0, 0, 0],
      [0, 2, 0],
    ],
    [
      [2, 0, 0],
      [2, 2, 0],
    ],
  ]
  const curves = points.map((controlPoints, i) => ({
    id: `prepared-edge-${i}`,
    name: `Prepared edge ${i}`,
    curve: { degree: 1, knots: [0, 0, 1, 1], controlPoints, weights: i === 0 ? [1, 0.5] : [1, 1] },
  }))
  const ui = await mount({ seedDocument: { version: 1, bodies: [], sketches: [], curves } })
  for (let i = 0; i < 4; i++) await ui.click(`Prepared edge ${i}`, i > 0)
  const before = ui.doc()
  await ui.click('Coons patch')
  await vi.waitFor(() =>
    expect(ui.all().some(n => n.props['aria-label'] === 'Prepare patch boundary weights')).toBe(true),
  )
  const enabled = ui.all().find(n => n.props['aria-label'] === 'Prepare patch boundary weights')!
  enabled.props.onChange({ target: { checked: true } })
  await flushClearance()
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'patch-preparation')).toBe(true)
  expect(ui.doc()).toEqual(before)
  quantityField(ui, 'Preparation budget, mm').props['onUpdate:modelValue'](0)
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Boundary preparation exceeds the budget')
  expect(ui.text(ui.all()[0])).toContain('Bottom · vMin:')
  expect(ui.all().filter(n => n.props['data-diagnostic'] === 'patch-budget')).toHaveLength(1)
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(ui.doc()).toEqual(before)
  quantityField(ui, 'Preparation budget, mm').props['onUpdate:modelValue'](1e-6)
  await flushClearance()
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'patch-budget')).toBe(false)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Coons patch')
  await commandKey(ui, 'Enter')
  expect(ui.doc().surfaces).toHaveLength(1)
  expect(ui.doc().curves).toEqual(before.curves)
  const committed = ui.doc()
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(committed)
})

it('ignores stale Coons preparation bounds and errors after retry and cancellation', async () => {
  const { buildSolidSurface } = await import('../src/kernel/solidSurfaceConstruction')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'surfaceBuild' ? new Promise((resolve, reject) => requests.push({ job, resolve, reject })) : undefined,
  )
  const points = [
    [
      [0, 0, 0],
      [2, 0, 0],
    ],
    [
      [0, 2, 0],
      [2, 2, 0],
    ],
    [
      [0, 0, 0],
      [0, 2, 0],
    ],
    [
      [2, 0, 0],
      [2, 2, 0],
    ],
  ]
  const curves = points.map((controlPoints, i) => ({
    id: `async-patch-${i}`,
    name: `Async boundary ${i}`,
    curve: { degree: 1, knots: [0, 0, 1, 1], controlPoints, weights: i === 0 ? [1, 0.5] : [1, 1] },
  }))
  const ui = await mount({ seedDocument: { version: 1, bodies: [], sketches: [], curves } })
  for (let i = 0; i < 4; i++) await ui.click(`Async boundary ${i}`, i > 0)
  const before = ui.doc()
  await ui.click('Coons patch')
  await vi.waitFor(() =>
    expect(ui.all().some(n => n.props['aria-label'] === 'Prepare patch boundary weights')).toBe(true),
  )
  ui.all()
    .find(n => n.props['aria-label'] === 'Prepare patch boundary weights')!
    .props.onChange({ target: { checked: true } })
  await flushClearance()
  quantityField(ui, 'Preparation budget, mm').props['onUpdate:modelValue'](0)
  await flushClearance()
  quantityField(ui, 'Preparation budget, mm').props['onUpdate:modelValue'](1e-6)
  await flushClearance()
  expect(requests).toHaveLength(4)
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  const latest = buildSolidSurface(requests[3].job.document, requests[3].job.options)
  requests[3].resolve(latest)
  await flushClearance()
  const diagnostic = ui.text(ui.all().find(n => n.props['data-diagnostic'] === 'patch-preparation')!)
  requests[2].resolve(buildSolidSurface(requests[2].job.document, requests[2].job.options))
  await flushClearance()
  requests[1].resolve(buildSolidSurface(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  requests[0].reject(Error('stale boundary failure'))
  await flushClearance()
  expect(ui.button('Apply · Enter').props.disabled).toBe(false)
  expect(ui.text(ui.all().find(n => n.props['data-diagnostic'] === 'patch-preparation')!)).toBe(diagnostic)
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(latest.document)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('Coons patch')
  expect(requests).toHaveLength(5)
  await commandKey(ui, 'Escape')
  requests[4].resolve(buildSolidSurface(requests[4].job.document, requests[4].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'patch-preparation')).toBe(false)
})

it.each(['en', 'ru'])('recovers Coons roles and directions with local error markers (%s)', async locale => {
  const points = [
    [
      [0, 0, 0],
      [2, 0, 0],
    ],
    [
      [0, 2, 0],
      [2, 2, 0],
    ],
    [
      [0, 0, 0],
      [0, 2, 0],
    ],
    [
      [2, 0, 0],
      [2, 2, 0],
    ],
  ]
  const curves = points.map((controlPoints, i) => ({
    id: `role-${i}`,
    name: `Role ${i}`,
    curve: { degree: 1, knots: [0, 0, 1, 1], controlPoints, weights: [1, 1] },
  }))
  const ui = await mount({ locale, seedDocument: { version: 1, bodies: [], sketches: [], curves } })
  for (let i = 0; i < 4; i++) await ui.click(`Role ${i}`, i > 0)
  const before = ui.doc()
  await ui.click('Coons patch')
  const topLabel = locale === 'ru' ? 'Верх · vMax' : 'Top · vMax'
  const top = ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === topLabel)!
  top.props.onKeydown({ key: 'Home', preventDefault() {}, stopPropagation() {} })
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain(
    locale === 'ru' ? 'Для каждой роли выберите отдельную кривую.' : 'Choose a distinct curve for each role.',
  )
  expect(ui.button(locale === 'ru' ? 'Готово · Enter' : 'Apply · Enter').props.disabled).toBe(true)
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  top.props.onKeydown({ key: 'ArrowDown', preventDefault() {}, stopPropagation() {} })
  await flushClearance()
  const reverse = ui
    .all()
    .find(
      n =>
        n.tag === 'input' &&
        n.props.type === 'checkbox' &&
        n.parent &&
        ui.text(n.parent).includes(locale === 'ru' ? 'Развернуть: Справа' : 'Reverse: Right'),
    )!
  reverse.props['onUpdate:modelValue'](true)
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain(locale === 'ru' ? 'Угол 2' : 'Corner 2')
  const markers = ui.all().find(n => n.props['data-diagnostic'] === 'patch-gap')!
  expect(markers.children.filter(n => n.tag === 'circle')).toHaveLength(2)
  expect(ui.button(locale === 'ru' ? 'Готово · Enter' : 'Apply · Enter').props.disabled).toBe(true)
  reverse.props['onUpdate:modelValue'](false)
  await flushClearance()
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'patch-gap')).toBe(false)
  await commandKey(ui, 'Enter')
  expect(ui.doc().surfaces).toHaveLength(1)
  expect(ui.doc().curves).toEqual(before.curves)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('refuses a drag with pending snaps without materializing or cloning history geometry', async () => {
  const { DirectHistory } = await import('../src/app/directModeling')
  bodySnapsWorkerRun.mockImplementation(() => new Promise(() => {}))
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc(),
    svg = ui.svg()
  const gizmo = ui.all(svg).find(n => n.tag === 'g' && n.props.onPointerdown && n.children.some(c => c.tag === 'line'))!
  expect(gizmo).toBeDefined()
  const read = vi.spyOn(DirectHistory.prototype, 'document', 'get')
  try {
    await ui.pointer(gizmo, 0, 0)
    expect(ui.text(ui.all()[0])).toContain('Body snaps are not ready')
    expect(read).not.toHaveBeenCalled()
    expect(ui.doc()).toEqual(before)
  } finally {
    read.mockRestore()
  }
})
it('revolves a retained holed profile in exact mode and preserves it through cancel and Undo', async () => {
  await geometryKernel.warmGeometryKernel()
  const { authorBrepProfile } = await import('../src/kernel/geometry/brepProfile')
  const { withRetainedProfile } = await import('../src/app/retainedSketchProfile')
  const profile = authorBrepProfile({
    kind: 'polygon',
    rings: [
      [
        [3, 0],
        [6, 0],
        [6, 4],
        [3, 4],
      ],
      [
        [4, 1],
        [4, 3],
        [5, 3],
        [5, 1],
      ],
    ],
  })
  const sketch = withRetainedProfile({ id: 'retained', name: 'Retained holes', closed: true, points: [] }, profile)
  const ui = await mount({}, JSON.stringify({ version: 1, bodies: [], sketches: [sketch] }))
  await ui.click(sketch.name)
  const before = ui.doc()
  await ui.click('Revolve')
  const geometry = ui
    .all()
    .find(n => n.tag === 'select' && n.parent && ui.text(n.parent).startsWith('Revolve surfaces'))!
  expect(geometry.props['onUpdate:modelValue']).toBeDefined()
  expect(geometry.children.find(n => n.tag === 'option' && n.props.value === 'faceted')!.props.disabled).toBe(true)
  geometry.props.onKeydown({ key: 'Home', preventDefault() {}, stopPropagation() {} })
  quantityField(ui, 'Angle, °').props['onUpdate:modelValue']('90')
  await vi.waitFor(() => expect(ui.button('Apply · Enter').props.disabled).toBe(false), { timeout: 3000 })
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await ui.click('Revolve')
  await vi.waitFor(() => expect(ui.button('Apply · Enter').props.disabled).toBe(false), { timeout: 3000 })
  await ui.click('Apply · Enter')
  expect(ui.doc().bodies[0].name).toMatch(/exact B-rep/)
  expect(ui.doc().bodies[0].brep!.faces.filter(face => face.holes.length === 1)).toHaveLength(2)
  expect(ui.doc().sketches[0].retainedProfile).toEqual(profile)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('marks rational profile crossings in both views and refuses Enter without changing source geometry', async () => {
  await geometryKernel.warmGeometryKernel()
  const arch = {
    id: 'arch',
    name: 'Rational arch',
    curve: {
      degree: 2,
      knots: [0, 0, 0, 1, 1, 1],
      controlPoints: [
        [0, 0],
        [1, 5],
        [2, 0],
      ],
      weights: [1, 0.8, 1],
    },
  }
  const lines = {
    id: 'lines',
    name: 'Closing lines',
    closed: false,
    points: [
      [2, 0],
      [2, 2],
      [0, 2],
      [0, 0],
    ],
  }
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [lines], curves: [arch], bodies: [] }))
  await ui.click(arch.name)
  await ui.click(lines.name, true)
  const before = ui.doc()
  await ui.click('Prepare profile')
  await flushClearance()
  const markers = ui.all().filter(n => n.props['data-diagnostic'] === 'profile-curve-intersection')
  expect(markers).toHaveLength(4)
  expect(markers.every(n => n.props['data-segments'] === '0,2')).toBe(true)
  expect(
    ui
      .all()
      .filter(n => n.props['data-diagnostic'] === 'profile-curve-segment' && n.props['data-status'] === 'intersection'),
  ).toHaveLength(4)
  expect(ui.text(ui.all()[0])).toContain('The marked segments intersect')
  expect(ui.text(ui.all()[0])).toContain('Self-intersections within a single curve are outside this check')
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  await commandKey(ui, 'Enter')
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'profile-curve-intersection')).toBe(false)
})

it('discards a late rational crossing diagnostic after Escape', async () => {
  const { prepareSolidProfile } = await import('../src/kernel/solidProfilePreparation')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'profilePrepare' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const arch = {
    id: 'arch',
    name: 'Late arch',
    curve: {
      degree: 2,
      knots: [0, 0, 0, 1, 1, 1],
      controlPoints: [
        [0, 0],
        [1, 5],
        [2, 0],
      ],
      weights: [1, 0.8, 1],
    },
  }
  const lines = {
    id: 'lines',
    name: 'Late lines',
    closed: false,
    points: [
      [2, 0],
      [2, 2],
      [0, 2],
      [0, 0],
    ],
  }
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [lines], curves: [arch], bodies: [] }))
  await ui.click(arch.name)
  await ui.click(lines.name, true)
  const before = ui.doc()
  await ui.click('Prepare profile')
  expect(requests).toHaveLength(1)
  await commandKey(ui, 'Escape')
  const request = requests[0]!
  request.resolve(prepareSolidProfile(request.job.document, request.job.ids, request.job.tolerance))
  await flushClearance()
  expect(ui.all().some(n => n.props['data-diagnostic'] === 'profile-curve-intersection')).toBe(false)
  expect(ui.doc()).toEqual(before)
})

for (const locale of ['en', 'ru'])
  it('C3 live array: palette command, panel, undo/redo, later edit and patternCount mark in ' + locale, async () => {
    await geometryKernel.warmGeometryKernel()
    const ru = locale === 'ru'
    const ui = await mount({ locale })
    await ui.click(ru ? 'Куб' : 'Box')
    const source = ui.doc().bodies.at(-1)!
    const members = () => ui.doc().bodies.filter(b => b.instance?.pattern && b.instance.sourceId === source.id)
    const command = () => ui.commands().find(c => c.id === 'live-pattern')!
    const open = () => ui.click(ru ? 'Живой массив' : 'Live array')
    const kind = () => ui.all().find(n => n.tag === 'select' && n.props['data-field'] === 'patternKind')!
    expect(command().enabled).not.toBe(false)
    await open()
    quantityField(ui, ru ? 'Строки' : 'Rows').props['onUpdate:modelValue']('2')
    quantityField(ui, ru ? 'Столбцы' : 'Columns').props['onUpdate:modelValue']('3')
    await flushClearance()
    await commandKey(ui, 'Enter')
    await flushClearance()
    expect(ui.doc().bodies.find(b => b.id === source.id)!.livePattern).toMatchObject({
      kind: 'grid',
      rows: 2,
      columns: 3,
    })
    expect(members()).toHaveLength(5)
    await ui.click('↶')
    expect(members()).toHaveLength(0)
    expect(ui.doc().bodies.find(b => b.id === source.id)!.livePattern).toBeUndefined()
    await ui.click('↷')
    expect(members()).toHaveLength(5)
    // A generated member reopens the panel with the stored parameters and edits the source.
    await ui.click(members()[0]!.name)
    expect(command().enabled).not.toBe(false)
    await open()
    expect(kind().options.some(o => o.props.value === 'none')).toBe(true)
    kind().props['onUpdate:modelValue']('radial')
    await nextTick()
    quantityField(ui, ru ? 'Количество' : 'Count').props['onUpdate:modelValue']('4')
    await flushClearance()
    await commandKey(ui, 'Enter')
    await flushClearance()
    expect(ui.doc().bodies.find(b => b.id === source.id)!.livePattern).toMatchObject({ kind: 'radial', count: 4 })
    expect(members()).toHaveLength(3)
    await ui.click('↶')
    expect(members()).toHaveLength(5)
    await ui.click('↷')
    expect(members()).toHaveLength(3)
    // A refused grid size marks the count fields (C4 `patternCount`) and leaves the document unchanged.
    const before = ui.doc()
    await ui.click(source.name)
    await open()
    kind().props['onUpdate:modelValue']('grid')
    await nextTick()
    quantityField(ui, ru ? 'Строки' : 'Rows').props['onUpdate:modelValue']('1')
    quantityField(ui, ru ? 'Столбцы' : 'Columns').props['onUpdate:modelValue']('1')
    await flushClearance()
    const marked = ui.all().filter(n => n.props['data-field'] === 'patternCount')
    expect(marked).toHaveLength(2)
    for (const field of marked) expect(field.props['aria-invalid']).toBe(true)
    expect(ui.button((ru ? 'Готово' : 'Apply') + ' · Enter').props.disabled).toBe(true)
    await commandKey(ui, 'Escape')
    expect(ui.doc()).toEqual(before)
  })

it.each(['en', 'ru'])(
  'keeps the complete command registry identified and explains disabled actions in %s',
  async locale => {
    const ui = await mount({ locale })
    let ids: string[] = []
    for (const selection of [null, 'Cube', 'Profile']) {
      if (selection) await ui.click(selection)
      const commands = ui.commands(),
        current = commands.map(c => c.id)
      expect(commands).toHaveLength(105)
      expect(commands.find(command => command.id === 'focus-scene')?.label).toBe(
        locale === 'ru' ? 'Перейти к списку объектов' : 'Focus scene objects',
      )
      expect(new Set(current).size).toBe(current.length)
      if (ids.length) expect(current).toEqual(ids)
      else ids = current
      for (const command of commands) {
        expect(command.label.trim(), command.id).not.toBe('')
        if (command.enabled === false) expect(command.disabledReason?.trim(), command.id).toBeTruthy()
      }
    }
    expect(ids).toContain('repeat')
    expect(ids).toContain('scene-panel')
    expect(ids).toContain('profile-bridge-check')
    for (const kind of ['box', 'wedge', 'cylinder', 'frustum', 'tube', 'cone', 'sphere', 'torus'])
      expect(ids).toContain('add-' + kind)
  },
)

for (const locale of ['en', 'ru'])
  it('localizes source deletion and group deletion dependencies without changing history: ' + locale, async () => {
    await geometryKernel.warmGeometryKernel()
    const base = extrudeDirectSketch(
      {
        id: 'profile',
        name: 'Profile',
        closed: true,
        points: [
          [0, 0],
          [10, 0],
          [10, 10],
          [0, 10],
        ],
      },
      10,
      'source',
    )
    const { createSolidInstance } = await import('../src/kernel/solidInstances')
    const seed = createSolidInstance(
      {
        version: 1,
        sketches: [],
        bodies: [{ ...base, name: 'Source', group: 'Sources' }],
        groups: [{ name: 'Sources', source: '' }],
      },
      'source',
      'linked',
      [
        [1, 0, 0, 20],
        [0, 1, 0, 0],
        [0, 0, 1, 0],
        [0, 0, 0, 1],
      ],
    )
    seed.bodies[1].name = 'Linked'
    seed.bodies[1].group = 'Copies'
    const ui = await mount({ locale }, stringifyMeshJson(seed)),
      before = ui.doc()
    await ui.click('Source')
    await ui.click(locale === 'ru' ? 'Удалить' : 'Delete')
    expect(ui.doc()).toEqual(before)
    expect(ui.text(ui.all()[0])).toContain(
      locale === 'ru'
        ? 'Нельзя удалить источник «Source»: остаются связанные экземпляры — 1'
        : 'Cannot delete source “Source”: linked instances remain — 1',
    )
    expect(ui.text(ui.all()[0])).toContain(
      locale === 'ru'
        ? 'Сделайте их независимыми или удалите вместе с источником.'
        : 'Make them independent or delete them together with the source.',
    )
    await ui.click((locale === 'ru' ? 'Удалить группу ' : 'Delete group ') + 'Sources')
    expect(ui.doc()).toEqual(before)
    await ui.click('Linked')
    await ui.click(locale === 'ru' ? 'Сделать независимым' : 'Make independent')
    const detached = ui.doc()
    expect(detached.bodies[1].instance).toBeUndefined()
    await ui.click((locale === 'ru' ? 'Удалить группу ' : 'Delete group ') + 'Sources')
    const removed = ui.doc()
    expect(removed.bodies.map(body => body.id)).toEqual(['linked'])
    expect(removed.bodies[0]).toEqual(detached.bodies[1])
    await ui.click('↶')
    expect(ui.doc()).toEqual(detached)
    await ui.click('↷')
    expect(ui.doc()).toEqual(removed)
  })

it('preserves 1000 linked instances on source refusal and restores deleting the entire group', async () => {
  await geometryKernel.warmGeometryKernel()
  const source = {
    ...extrudeDirectSketch(
      {
        id: 'profile',
        name: 'Profile',
        closed: true,
        points: [
          [0, 0],
          [10, 0],
          [10, 10],
          [0, 10],
        ],
      },
      10,
      'source',
    ),
    name: 'Source',
    group: 'Sources',
  }
  const bodies = [
    source,
    ...Array.from({ length: 1000 }, (_, i) => ({
      id: 'linked-' + i,
      name: 'Linked ' + i,
      group: 'Copies',
      instance: {
        sourceId: source.id,
        matrix: [
          [1, 0, 0, (i % 40) * 20],
          [0, 1, 0, Math.floor(i / 40) * 20],
          [0, 0, 1, 0],
          [0, 0, 0, 1],
        ],
      },
    })),
  ]
  const ui = await mount(
      {},
      stringifyMeshJson({
        version: 1,
        sketches: [],
        bodies,
        groups: [
          { name: 'Sources', source: '' },
          { name: 'Copies', source: '' },
        ],
      }),
    ),
    before = ui.serialized()
  await ui.click('Source')
  await ui.click('Delete')
  expect(ui.serialized()).toBe(before)
  expect(ui.text(ui.all()[0])).toContain('linked instances remain — 1000')
  await ui.click('Delete group Sources')
  expect(ui.serialized()).toBe(before)
  await ui.click('Active group: Copies')
  await ui.click('Move selection to group')
  const grouped = ui.serialized()
  expect(JSON.parse(grouped).bodies.every((body: DirectBody) => body.group === 'Copies')).toBe(true)
  await ui.click('Delete group Copies')
  expect(ui.doc().bodies).toEqual([])
  await ui.click('↶')
  expect(ui.serialized()).toBe(grouped)
  await ui.click('↷')
  expect(ui.doc().bodies).toEqual([])
  // This renders and restores a thousand-instance document under CI contention.
}, 180000)

for (const locale of ['en', 'ru'])
  it('locates invalid vertex and curvature input without worker calls: ' + locale, async () => {
    const seed = cylinderSeed(),
      ui = await mount({ locale, seedDocument: seed })
    await ui.click('Imported cylinder')
    await ui.click(locale === 'ru' ? 'Измерить вершины / ребро' : 'Measure vertices / edge')
    const field = (en: string, ru: string) => ui.all().find(n => n.props['aria-label'] === (locale === 'ru' ? ru : en))!
    const before = ui.doc(),
      vertex = field('Vertex B', 'Вершина B'),
      calls = measurementWorkerRun.mock.calls.length
    vertex.props['onUpdate:modelValue'](9999)
    await flushClearance()
    expect(vertex.props['aria-invalid']).toBe(true)
    expect(vertex.props['aria-describedby']).toBe('vertex-measurement-error')
    expect(ui.text(ui.all()[0])).toContain(
      locale === 'ru' ? 'Укажите существующую вершину B.' : 'Choose an existing vertex B.',
    )
    expect(measurementWorkerRun.mock.calls.length).toBe(calls)
    vertex.props['onUpdate:modelValue'](2)
    await flushClearance()
    await ui.click(locale === 'ru' ? 'Рёбра' : 'Edges')
    field('Select edge', 'Выбрать ребро').props.onChange({
      target: { value: String(seed.bodies[0].brep!.edges.findIndex(edge => edge.curve.degree === 2)) },
    })
    await flushClearance()
    const parameter = field('Edge parameter', 'Параметр ребра'),
      edgeCalls = measurementWorkerRun.mock.calls.length
    for (const invalid of [-1, 1.1, NaN, '']) {
      parameter.props['onUpdate:modelValue'](invalid)
      await flushClearance()
      expect(parameter.props['aria-invalid']).toBe(true)
      expect(parameter.props['aria-describedby']).toBe('curvature-measurement-error')
      expect(ui.text(ui.all()[0])).toContain(
        locale === 'ru' ? 'Задайте параметр ребра от 0 до 1.' : 'Set an edge parameter between 0 and 1.',
      )
      expect(measurementWorkerRun.mock.calls.length).toBe(edgeCalls)
    }
    parameter.props['onUpdate:modelValue'](0.25)
    await flushClearance()
    expect(parameter.props['aria-invalid']).toBe(false)
    const picker = field('Select edge', 'Выбрать ребро')
    picker.props.onKeydown({ key: 'Home', preventDefault() {}, stopPropagation() {} })
    await flushClearance()
    expect(picker.props.value).toBe(-1)
    picker.props.onKeydown({ key: 'ArrowDown', preventDefault() {}, stopPropagation() {} })
    await flushClearance()
    expect(picker.props.value).toBe(seed.bodies[0].brep!.edges.findIndex(edge => edge.curve.degree === 2))
    expect(ui.doc()).toEqual(before)
  })

for (const locale of ['en', 'ru'])
  it('localizes current measurement worker failures and retries both reports: ' + locale, async () => {
    const { measureSolidVertices, measureSolidEdgeCurvature } = await import('../src/kernel/solidMeasurements')
    const ui = await mount({ locale, seedDocument: cylinderSeed() })
    await ui.click('Imported cylinder')
    await ui.click(locale === 'ru' ? 'Рёбра' : 'Edges')
    const picker = ui.all().find(n => n.props['aria-label'] === (locale === 'ru' ? 'Выбрать ребро' : 'Select edge'))!
    picker.props.onKeydown({ key: 'ArrowDown', preventDefault() {}, stopPropagation() {} })
    await flushClearance()
    let failVertices = true,
      failCurvature = true
    measurementWorkerRun.mockImplementation(async job => {
      if (job.kind === 'measureVertices') {
        if (failVertices) {
          failVertices = false
          return Promise.reject(Error('private vertex failure'))
        }
        return measureSolidVertices(job.a, job.indexA, job.b, job.indexB)
      }
      if (failCurvature) {
        failCurvature = false
        return Promise.reject(Error('private curvature failure'))
      }
      return measureSolidEdgeCurvature(job.body, job.edge, job.parameter)
    })
    const before = ui.doc()
    await ui.click(locale === 'ru' ? 'Измерить вершины / ребро' : 'Measure vertices / edge')
    expect(ui.text(ui.all()[0])).toContain(
      locale === 'ru' ? 'Не удалось измерить вершины.' : 'Could not measure these vertices.',
    )
    expect(ui.text(ui.all()[0])).toContain(
      locale === 'ru' ? 'Не удалось измерить кривизну.' : 'Could not measure curvature.',
    )
    expect(ui.text(ui.all()[0])).not.toContain('private')
    await ui.click(locale === 'ru' ? 'Повторить измерение вершин' : 'Retry vertex measurement')
    await ui.click(locale === 'ru' ? 'Повторить измерение кривизны' : 'Retry curvature measurement')
    expect(ui.all().some(n => n.props['data-measurement'] === 'distance')).toBe(true)
    expect(ui.all().some(n => n.props['data-measurement'] === 'curvature')).toBe(true)
    expect(ui.doc()).toEqual(before)
  })

for (const locale of ['en', 'ru'] as const)
  it('localizes mesh clearance failures and retries without edits: ' + locale, async () => {
    await geometryKernel.warmGeometryKernel()
    const body = (id: string, min: number[], max: number[]) => {
      const brep = createBrepBox(min, max)
      return { id, name: id, brep, mesh: tessellateNurbsBrep(brep, 1) }
    }
    const ui = await mount(
      { locale },
      stringifyMeshJson({
        version: 1,
        sketches: [],
        bodies: [body('Mesh A', [0, 0, 0], [10, 10, 10]), body('Mesh B', [13, 0, 0], [23, 10, 10])],
      }),
    )
    await ui.click('Mesh A')
    await ui.click('Mesh B', true)
    const before = ui.doc()
    clearanceWorkerRun.mockRejectedValueOnce(new Error('Private mesh worker transport failure'))
    await ui.click(locale === 'ru' ? 'Зазор двух тел по сетке' : 'Two-body mesh clearance')
    await flushClearance()
    const text = ui.text(ui.all()[0])
    expect(text).toContain(
      locale === 'ru' ? 'Не удалось вычислить зазор по сетке.' : 'Could not compute mesh clearance.',
    )
    expect(text).not.toContain('Private mesh worker')
    expect(ui.all().some(n => n.props['data-measurement'] === 'clearance')).toBe(false)
    await ui.click(locale === 'ru' ? 'Повторить расчёт зазора' : 'Retry mesh clearance')
    await flushClearance()
    expect(ui.text(ui.all()[0])).toContain(locale === 'ru' ? 'Зазор: 3.000000 mm' : 'Clearance: 3.000000 mm')
    expect(ui.all().some(n => n.props['data-measurement'] === 'clearance')).toBe(true)
    expect(ui.doc()).toEqual(before)
    expect(
      ui
        .all()
        .some(
          n =>
            n.tag === 'button' && ui.text(n) === (locale === 'ru' ? 'Повторить расчёт зазора' : 'Retry mesh clearance'),
        ),
    ).toBe(false)
  })

for (const locale of ['en', 'ru'] as const)
  it('validates and retries surface boundary inspection: ' + locale, async () => {
    await geometryKernel.warmGeometryKernel()
    const ui = await mount({ locale }, readFileSync('tests/fixtures/solid-surface-boundary.json', 'utf8'))
    await ui.click('Surface A')
    await ui.click('Surface B', true)
    const before = ui.doc()
    boundaryWorkerRun.mockRejectedValueOnce(new Error('Private surface boundary transport failure'))
    await ui.click(locale === 'ru' ? 'Проверить стык поверхностей' : 'Inspect surface boundary')
    await flushClearance()
    expect(ui.text(ui.all()[0])).toContain(
      locale === 'ru' ? 'Не удалось проверить стык поверхностей.' : 'Could not inspect the surface boundary.',
    )
    expect(ui.text(ui.all()[0])).not.toContain('Private surface')
    await ui.click(locale === 'ru' ? 'Повторить проверку стыка' : 'Retry surface boundary inspection')
    await flushClearance()
    expect(ui.all().filter(n => n.props['data-boundary-inspection'])).toHaveLength(2)
    for (const [name, bad, good] of [
      [locale === 'ru' ? 'Точек проверки' : 'Sample count', 1, 65],
      [locale === 'ru' ? 'Допуск зазора, мм' : 'Gap tolerance, mm', 0, 0.01],
      [locale === 'ru' ? 'Допуск угла, °' : 'Angle tolerance, °', 91, 1],
    ] as const) {
      const field = ui.all().find(n => n.props['aria-label'] === name)!,
        requests = boundaryWorkerRun.mock.calls.length
      field.props['onUpdate:modelValue'](bad)
      await flushClearance()
      expect(field.props['aria-invalid']).toBe(true)
      expect(field.props['aria-describedby']).toBe('surface-boundary-error')
      expect(boundaryWorkerRun.mock.calls.length).toBe(requests)
      expect(ui.all().filter(n => n.props['data-boundary-inspection'])).toHaveLength(0)
      field.props['onUpdate:modelValue'](good)
      await flushClearance()
      expect(ui.all().filter(n => n.props['data-boundary-inspection'])).toHaveLength(2)
    }
    expect(ui.doc()).toEqual(before)
  })

for (const locale of ['en', 'ru'] as const)
  it('retries surface distance after localized transport failure: ' + locale, async () => {
    await geometryKernel.warmGeometryKernel()
    const ui = await mount({ locale }, readFileSync('tests/fixtures/solid-surface-boundary.json', 'utf8'))
    await ui.click('Surface A')
    await ui.click('Surface B', true)
    const before = ui.doc()
    measurementWorkerRun.mockImplementationOnce(async (job: MainSolidJob) => {
      expect(job.kind).toBe('surfaceDistance')
      throw new Error('Private surface distance transport failure')
    })
    await ui.click(locale === 'ru' ? 'Расстояние между поверхностями' : 'Distance between surfaces')
    await flushClearance()
    expect(ui.text(ui.all()[0])).toContain(
      locale === 'ru' ? 'Не удалось измерить поверхности.' : 'Could not measure the surfaces.',
    )
    expect(ui.text(ui.all()[0])).not.toContain('Private surface')
    await ui.click(locale === 'ru' ? 'Повторить измерение поверхностей' : 'Retry surface distance')
    await flushClearance()
    expect(ui.all().some(n => n.props['data-surface-distance'] !== undefined)).toBe(true)
    expect(ui.doc()).toEqual(before)
  })

it('creates an exact polyline contour through coordinate inputs and preserves history', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount()
  await ui.click('Polyline')
  const before = ui.doc()
  const field = (axis: string) => ui.all().find(n => n.props['aria-label'] === 'Point coordinate ' + axis)!
  for (const [x, y] of [
    [0, 0],
    [20, 0],
    [20, 10],
    [0, 10],
  ]) {
    field('X').props['onUpdate:modelValue'](x)
    field('Y').props['onUpdate:modelValue'](y)
    await nextTick()
    await ui.click('Add point')
  }
  expect(ui.button('Add point').props.disabled).toBe(true)
  expect(ui.doc()).toEqual(before)
  await ui.click('Close contour')
  const after = ui.doc()
  expect(after.sketches).toHaveLength(before.sketches.length + 1)
  expect(after.sketches.at(-1)!.points).toEqual([
    [0, 0],
    [20, 0],
    [20, 10],
    [0, 10],
  ])
  expect(after.sketches.at(-1)!.closed).toBe(true)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(after)
  await ui.click('Polyline')
  field('X').props['onUpdate:modelValue']('bad')
  await nextTick()
  expect(ui.button('Add point').props.disabled).toBe(true)
  expect(ui.doc()).toEqual(after)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(after)
})

it('creates an exact circle from numeric inputs without committing its preview', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount()
  await commandKey(ui, 'c')
  const before = ui.doc()
  const field = (name: string) => ui.all().find(n => n.props['aria-label'] === name)!
  field('Point coordinate X').props['onUpdate:modelValue']('2 cm')
  field('Point coordinate Y').props['onUpdate:modelValue'](-5)
  field('Circle radius').props['onUpdate:modelValue']('6 mm')
  await nextTick()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-circle')).toBe(true)
  await ui.click('Create circle')
  const after = ui.doc()
  expect(after.sketches.at(-1)!.analytic).toEqual({ kind: 'circle', center: [20, -5], radius: 6, start: 0, sweep: 360 })
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(after)
  await commandKey(ui, 'c')
  field('Circle radius').props['onUpdate:modelValue']('bad')
  await nextTick()
  expect(ui.button('Create circle').props.disabled).toBe(true)
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-circle')).toBe(false)
  field('Circle radius').props['onUpdate:modelValue']('9 mm')
  await nextTick()
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-circle')).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(after)
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-circle')).toBe(false)
})

it.each([120, -120])('authors an exact directed arc with sweep %s and cancels preview', async sweep => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount()
  await ui.click('Arc')
  const before = ui.doc()
  const field = (name: string) => ui.all().find(n => n.props['aria-label'] === name)!
  field('Point coordinate X').props['onUpdate:modelValue']('2 cm')
  field('Point coordinate Y').props['onUpdate:modelValue'](-5)
  field('Arc radius').props['onUpdate:modelValue']('6 mm')
  field('Arc start angle').props['onUpdate:modelValue']('30 deg')
  field('Arc sweep').props['onUpdate:modelValue'](sweep)
  await nextTick()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-arc')).toBe(true)
  await ui.click('Create arc')
  const after = ui.doc()
  expect(after.sketches.at(-1)!.analytic).toEqual({ kind: 'arc', center: [20, -5], radius: 6, start: 30, sweep })
  expect(after.sketches.at(-1)!.closed).toBe(false)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(after)
  await ui.click('Arc')
  for (const invalid of ['bad', 0, 0.01, -0.05, 360, -360]) {
    field('Arc sweep').props['onUpdate:modelValue'](invalid)
    await nextTick()
    expect(ui.button('Create arc').props.disabled).toBe(true)
    expect(ui.all().some(n => n.props['data-preview'] === 'numeric-arc')).toBe(false)
  }
  field('Arc sweep').props['onUpdate:modelValue'](-90)
  await nextTick()
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-arc')).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(after)
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-arc')).toBe(false)
})

it('creates a numeric rectangle with exact dimensions, preview, cancel and history', async () => {
  const ui = await mount()
  await commandKey(ui, 'r')
  const before = ui.doc()
  const field = (name: string) => ui.all().find(n => n.props['aria-label'] === name)!
  field('Origin coordinate X').props['onUpdate:modelValue']('2 cm')
  field('Origin coordinate Y').props['onUpdate:modelValue'](-5)
  field('Rectangle size Width').props['onUpdate:modelValue']('10 mm')
  field('Rectangle size Height').props['onUpdate:modelValue'](6)
  await nextTick()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-rectangle')).toBe(true)
  await ui.click('Create rectangle')
  const after = ui.doc()
  expect(after.sketches.at(-1)!.points).toEqual([
    [20, -5],
    [30, -5],
    [30, 1],
    [20, 1],
  ])
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(after)
  await commandKey(ui, 'r')
  for (const value of ['bad', 0, -1]) {
    field('Rectangle size Width').props['onUpdate:modelValue'](value)
    await nextTick()
    expect(ui.button('Create rectangle').props.disabled).toBe(true)
  }
  field('Rectangle size Width').props['onUpdate:modelValue'](10)
  await nextTick()
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(after)
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-rectangle')).toBe(false)
})
it('creates a retained numeric slot from its prepared preview and preserves history', async () => {
  const ui = await mount()
  await ui.click('Slot')
  const before = ui.doc()
  const field = (name: string) => ui.all().find(n => n.props['aria-label'] === name)!
  field('Origin coordinate X').props['onUpdate:modelValue'](0)
  field('Origin coordinate Y').props['onUpdate:modelValue'](0)
  field('End coordinate X').props['onUpdate:modelValue'](10)
  field('End coordinate Y').props['onUpdate:modelValue'](0)
  field('Slot width, mm').props['onUpdate:modelValue']('0.4 cm')
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-slot')).toBe(true)
  await ui.click('Create slot')
  const after = ui.doc()
  expect(after.sketches.at(-1)!.retainedProfile!.areaMm2).toBeCloseTo(40 + 4 * Math.PI, 10)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(after)
  await ui.click('Slot')
  field('End coordinate X').props['onUpdate:modelValue'](0)
  await flushClearance()
  expect(ui.button('Create slot').props.disabled).toBe(true)
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-slot')).toBe(false)
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(after)
})
it('discards cancelled and superseded numeric slot preparation replies', async () => {
  const { prepareSolidProfile } = await import('../src/kernel/solidProfilePreparation')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'profilePrepare' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount()
  await ui.click('Slot')
  const before = ui.doc()
  expect(requests).toHaveLength(1)
  const field = ui.all().find(n => n.props['aria-label'] === 'End coordinate X')!
  field.props['onUpdate:modelValue'](10)
  await flushClearance()
  expect(requests).toHaveLength(2)
  const reply = (r: (typeof requests)[number]) => prepareSolidProfile(r.job.document, r.job.ids, r.job.tolerance)
  requests[0].resolve(reply(requests[0]))
  await flushClearance()
  expect(ui.button('Create slot').props.disabled).toBe(true)
  await commandKey(ui, 'Escape')
  requests[1].resolve(reply(requests[1]))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-slot')).toBe(false)
})
it.each(['en', 'ru'])('localizes numeric slot worker failure and recovers through retry in %s', async locale => {
  let fail = true
  previewWorkerRun.mockImplementation(job => {
    if (job.kind === 'profilePrepare' && fail) {
      fail = false
      return Promise.reject(Error('PRIVATE TRANSPORT'))
    }
    return undefined
  })
  const ui = await mount({ locale })
  await ui.click(locale === 'ru' ? 'Паз' : 'Slot')
  const before = ui.doc()
  const expected = locale === 'ru' ? 'Не удалось подготовить паз.' : 'Could not prepare the slot.'
  expect(ui.all().some(n => n.props.role === 'alert' && ui.text(n).includes(expected))).toBe(true)
  expect(ui.all().some(n => ui.text(n).includes('PRIVATE TRANSPORT'))).toBe(false)
  await ui.click(locale === 'ru' ? 'Повторить расчёт паза' : 'Retry slot calculation')
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-slot')).toBe(true)
})

it('cancels automatic slot creation after a mouse drag while its profile worker is pending', async () => {
  const { prepareSolidProfile } = await import('../src/kernel/solidProfilePreparation')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'profilePrepare' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount()
  await ui.click('Slot')
  const before = ui.doc(),
    svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  svg.props.onPointerdown({ ...ui.event(svg, 40, -40), altKey: true })
  svg.props.onPointermove({ ...ui.event(svg, 50, -40), altKey: true })
  svg.props.onPointerup({ ...ui.event(svg, 50, -40), altKey: true })
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Escape')
  for (const r of requests) r.resolve(prepareSolidProfile(r.job.document, r.job.ids, r.job.tolerance))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-preview'] === 'numeric-slot')).toBe(false)
})

it.each([
  ['en', 'Select distinct open sketches or NURBS curves.', 'Remove duplicate inputs'],
  ['ru', 'Select distinct open sketches or NURBS curves.', 'Уберите повторяющиеся входы'],
  [
    'en',
    'Profile input private-id must lie in the same sketch plane; control deviation exceeds 0.0000001 mm.',
    'Control points deviate from the profile plane',
  ],
  [
    'ru',
    'Profile input private-id must lie in the same sketch plane; control deviation exceeds 0.0000001 mm.',
    'Управляющие точки выходят из плоскости профиля',
  ],
  [
    'en',
    'Profile input private-id requires exactly clamped non-periodic endpoints.',
    'NURBS endpoints must be clamped',
  ],
  [
    'ru',
    'Profile input private-id requires exactly clamped non-periodic endpoints.',
    'Концы NURBS должны быть зажаты узлами',
  ],
  ['en', 'Profile inputs must use the same sketch plane.', 'All lines must use one sketch plane'],
  ['ru', 'Profile inputs must use the same sketch plane.', 'Все линии должны использовать одну плоскость'],
  ['en', 'Profile preparation requires open polylines, arcs or NURBS curves.', 'Select open polylines, arcs or NURBS'],
  [
    'ru',
    'Profile preparation requires open polylines, arcs or NURBS curves.',
    'Выберите открытые ломаные, дуги или NURBS',
  ],
])(
  'localizes profile preparation refusal and retries without consuming inputs (%s, %s)',
  async (locale, message, visible) => {
    await geometryKernel.warmGeometryKernel()
    const { prepareSolidProfile } = await import('../src/kernel/solidProfilePreparation')
    const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void; reject: (error: Error) => void }> = []
    previewWorkerRun.mockImplementation(job =>
      job.kind === 'profilePrepare'
        ? new Promise((resolve, reject) => requests.push({ job, resolve, reject }))
        : undefined,
    )
    const sketches = [
      {
        id: 'first',
        name: 'First chain',
        closed: false,
        points: [
          [0, 0],
          [10, 0],
          [10, 6],
        ],
      },
      {
        id: 'second',
        name: 'Second chain',
        closed: false,
        points: [
          [10, 6],
          [0, 6],
          [0, 0],
        ],
      },
    ]
    const ui = await mount({ locale }, JSON.stringify({ version: 1, sketches, bodies: [] }))
    await ui.click('First chain')
    await ui.click('Second chain', true)
    const before = ui.doc()
    await ui.click(locale === 'ru' ? 'Собрать профиль' : 'Prepare profile')
    await flushClearance()
    expect(requests).toHaveLength(1)
    requests[0]!.reject(Error(message))
    await flushClearance()
    expect(ui.text(ui.all()[0])).toContain(visible)
    expect(ui.text(ui.all()[0])).toContain('First chain, Second chain:')
    expect(ui.text(ui.all()[0])).not.toContain(message)
    expect(ui.doc()).toEqual(before)
    await ui.click(locale === 'ru' ? 'Повторить вычисление' : 'Retry calculation')
    await flushClearance()
    expect(requests).toHaveLength(2)
    expect(requests[1]!.job).toEqual(requests[0]!.job)
    const latest = requests[1]!
    latest.resolve(prepareSolidProfile(latest.job.document, latest.job.ids, latest.job.tolerance))
    await flushClearance()
    expect(ui.doc()).toEqual(before)
    await commandKey(ui, 'Enter')
    expect(ui.doc().sketches).toHaveLength(1)
    expect(ui.doc().sketches[0].id).toBe('first')
    await ui.click('↶')
    expect(ui.doc()).toEqual(before)
  },
)

it.each(['en', 'ru'])('blocks undersized analytic arc sweeps before worker dispatch in %s', async locale => {
  await geometryKernel.warmGeometryKernel()
  const arc = {
    id: 'edit-arc',
    name: 'Editable arc',
    closed: false,
    points: [],
    analytic: { kind: 'arc', center: [0, 0], radius: 2, start: 0, sweep: 180 },
  }
  const ui = await mount(
    { locale },
    JSON.stringify(parseDirectDocument(JSON.stringify({ version: 1, sketches: [arc], bodies: [] }))),
  )
  await ui.click(arc.name)
  await ui.click(locale === 'ru' ? 'Параметры кривой' : 'Curve parameters')
  await flushClearance()
  const before = ui.doc()
  const field = quantityField(ui, locale === 'ru' ? 'Угол дуги' : 'Arc sweep')
  for (const sweep of ['0', '0.01', '-0.05']) {
    const jobs = previewWorkerRun.mock.calls.filter(([job]) => job.kind === 'profileEdit').length
    field.props['onUpdate:modelValue'](sweep)
    await flushClearance()
    expect(ui.button(locale === 'ru' ? 'Готово · Enter' : 'Apply · Enter').props.disabled).toBe(true)
    expect(ui.text(ui.all()[0])).toContain(locale === 'ru' ? 'Модуль угла дуги' : 'Arc sweep magnitude')
    expect(previewWorkerRun.mock.calls.filter(([job]) => job.kind === 'profileEdit').length).toBe(jobs)
    const requests = previewWorkerRun.mock.calls.length
    await commandKey(ui, 'Enter')
    expect(previewWorkerRun.mock.calls.length).toBe(requests)
    expect(ui.doc()).toEqual(before)
  }
  field.props['onUpdate:modelValue']('-0.1 deg')
  await flushClearance()
  expect(ui.button(locale === 'ru' ? 'Готово · Enter' : 'Apply · Enter').props.disabled).toBe(false)
  await commandKey(ui, 'Enter')
  expect(ui.doc().sketches[0].analytic?.sweep).toBe(-0.1)
  await ui.click('↶')
  expect(parseDirectDocument(JSON.stringify(ui.doc()))).toEqual(parseDirectDocument(JSON.stringify(before)))
})

it('keeps partial annular mode preview-only and ignores a response after Escape', async () => {
  const brep = createBrepTube(20, 5, 6),
    mesh = tessellateNurbsBrep(brep, 2)
  const seed: DirectDocument = { version: 1, sketches: [], bodies: [{ id: 'annular', name: 'Annular', brep, mesh }] }
  const ui = await mount({ seedDocument: seed })
  await flushClearance()
  const before = ui.doc()
  await ui.click('Edges')
  const edge = ui.all(ui.svg()).find(n => n.props['data-topology-edge'] === brep.topologyIds!.edges[2])!
  edge.props.onPointerdown(ui.event(edge))
  await nextTick()
  await ui.click('Fillet 3D')
  let resolvePreview: (value: unknown) => void = () => {}
  let request: MainSolidJob | undefined
  previewWorkerRun.mockImplementation(job => {
    if (job.kind !== 'partialAnnularPreview') return undefined
    request = job
    return new Promise(resolve => {
      resolvePreview = resolve
    })
  })
  try {
    ui.all()
      .find(n => n.tag === 'select' && n.props['aria-label'] === 'Fillet type')!
      .props['onUpdate:modelValue']('partial-preview')
    await flushClearance()
    expect(request?.kind).toBe('partialAnnularPreview')
    expect(request.edge).toBe(2)
    expect(ui.text(ui.all()[0])).toContain('Preview only: geometry checks remain incomplete')
    expect(ui.button('Apply · Enter').props.disabled).toBe(true)
    await ui.click('Apply · Enter')
    expect(ui.doc()).toEqual(before)
    await ui.click('Cancel · Esc')
    resolvePreview({
      body: seed.bodies[0],
      evidence: { qualification: { status: 'preview-only', commitAllowed: false } },
    })
    await flushClearance()
    expect(ui.doc()).toEqual(before)
    expect(ui.all().some(n => n.tag === 'select' && n.props['aria-label'] === 'Fillet type')).toBe(false)
  } finally {
    previewWorkerRun.mockReset()
  }
})

// Command lifecycle fixture; native runout geometry has separate Rust/WASM qualification.
it('previews G2 runout roles, ignores late responses and keeps retry and history atomic', async () => {
  const requests: Array<{ job: MainSolidJob; resolve: (v: unknown) => void; reject: (e: Error) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'surfaceBuild' && job.options.kind === 'nurbs-runout'
      ? new Promise((resolve, reject) => requests.push({ job, resolve, reject }))
      : undefined,
  )
  const source = {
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
  }
  const plane = { ...source, controlPoints: source.controlPoints.map(row => row.map(p => [p[0], 1, p[1]])) }
  const seed = {
    version: 1,
    bodies: [],
    sketches: [],
    surfaces: [
      { id: 'source-runout', name: 'Source runout', surface: source, segmentsU: 4, segmentsV: 4 },
      { id: 'end-runout', name: 'End runout', surface: plane, segmentsU: 4, segmentsV: 4 },
    ],
    curves: [
      {
        id: 'runout-curve',
        name: 'Runout curve',
        curve: {
          degree: 1,
          knots: [0, 0, 1, 1],
          controlPoints: [
            [0, 1, 0.1],
            [1, 1, 0.1],
          ],
          weights: [1, 1],
        },
      },
    ],
  }
  const ui = await mount({ seedDocument: seed })
  await vi.waitFor(() => ui.button('Source runout'))
  await ui.click('Source runout')
  await ui.click('End runout', true)
  await ui.click('Runout curve', true)
  const before = ui.doc()
  await ui.click('G2 end transition')
  await flushClearance()
  expect(requests).toHaveLength(1)
  expect(requests[0].job.options.ids).toEqual(['source-runout', 'end-runout', 'runout-curve'])
  expect(ui.button('Apply · Enter').props.disabled).toBe(true)
  expect(
    ui
      .all()
      .filter(
        n => n.tag === 'select' && ['Source surface', 'Planar end', 'End boundary'].includes(n.props['aria-label']),
      ),
  ).toHaveLength(3)
  const position = ui.all().find(n => n.props['aria-label'] === 'Seam position, %')!
  position.props['onUpdate:modelValue'](80)
  await flushClearance()
  expect(requests).toHaveLength(2)
  const response = (job: MainSolidJob) => ({
    document: {
      ...job.document,
      surfaces: [
        ...job.document.surfaces,
        { id: job.options.id, name: 'Runout preview', surface: source, segmentsU: 4, segmentsV: 4 },
      ],
    },
    error: '',
    report: null,
    runoutReport: { withinTolerance: true, complete: true },
  })
  const latest = response(requests[1].job)
  requests[1].resolve(latest)
  await flushClearance()
  requests[0].reject(Error('stale runout failure'))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.button('Apply · Enter').props.disabled).toBe(false)
  expect(ui.text(ui.all().find(n => n.props['data-testid'] === 'runout-report')!)).toBe(
    'G2 and curvature ≤10/mm confirmed',
  )
  await commandKey(ui, 'Enter')
  expect(ui.doc().surfaces).toHaveLength(3)
  const committed = ui.doc()
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(committed)
  await ui.click('↶')
  await ui.click('G2 end transition')
  await flushClearance()
  requests[2].reject(Error('RUNOUT_TARGET'))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.click('Retry calculation')
  await flushClearance()
  expect(requests).toHaveLength(4)
  await commandKey(ui, 'Escape')
  requests[3].resolve(response(requests[3].job))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['data-testid'] === 'runout-report')).toBe(false)
})

it.each(['en', 'ru'])('builds and restores a native G2 runout through the command panel (%s)', async locale => {
  const source = {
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
  }
  const plane = { ...source, controlPoints: source.controlPoints.map(row => row.map(p => [p[0], 1, p[1]])) }
  const seed = {
    version: 1,
    bodies: [],
    sketches: [],
    surfaces: [
      { id: 'native-runout-a', name: 'Native source', surface: source, segmentsU: 4, segmentsV: 4 },
      { id: 'native-runout-b', name: 'Native end', surface: plane, segmentsU: 4, segmentsV: 4 },
    ],
    curves: [
      {
        id: 'native-runout-curve',
        name: 'Native end curve',
        curve: {
          degree: 1,
          knots: [0, 0, 1, 1],
          controlPoints: [
            [0, 1, 0.1],
            [1, 1, 0.1],
          ],
          weights: [1, 1],
        },
      },
      {
        id: 'bad-native-runout-curve',
        name: 'Off-plane end curve',
        curve: {
          degree: 1,
          knots: [0, 0, 1, 1],
          controlPoints: [
            [0, 0.5, 0.1],
            [1, 1, 0.1],
          ],
          weights: [1, 1],
        },
      },
    ],
  }
  // A 0.1mm transition must fail the 10/mm curvature guard; 0.5mm is the independent positive fixture.
  seed.curves.push({
    id: 'wide-native-runout-curve',
    name: 'Wide end curve',
    curve: {
      degree: 1,
      knots: [0, 0, 1, 1],
      controlPoints: [
        [0, 1, 0.5],
        [1, 1, 0.5],
      ],
      weights: [1, 1],
    },
  })
  const ui = await mount({ locale, seedDocument: seed })
  await vi.waitFor(() => ui.button('Native source'))
  await ui.click('Native source')
  await ui.click('Native end', true)
  await ui.click('Off-plane end curve', true)
  const before = ui.doc()
  await ui.click(locale === 'ru' ? 'Концевой переход G2' : 'G2 end transition')
  const apply = locale === 'ru' ? 'Готово · Enter' : 'Apply · Enter'
  const curveRole = locale === 'ru' ? 'Граница на торце' : 'End boundary'
  await vi.waitFor(
    () => expect(ui.all().find(n => n.props['aria-label'] === curveRole)!.props['aria-invalid']).toBe(true),
    { timeout: 5000 },
  )
  expect(ui.button(apply).props.disabled).toBe(true)
  expect(ui.doc()).toEqual(before)
  expect(ui.all().filter(n => n.props['data-diagnostic'] === 'runout-target')).toHaveLength(1)
  ui.all()
    .find(
      n =>
        n.tag === 'select' && n.props['aria-label'] === (locale === 'ru' ? 'Край исходной поверхности' : 'Source edge'),
    )!
    .props['onUpdate:modelValue']('vMax')
  await nextTick()
  ui.all()
    .find(n => n.tag === 'select' && n.props['aria-label'] === curveRole)!
    .props.onChange({ target: { value: 'native-runout-curve' } })
  await flushClearance()
  await vi.waitFor(() =>
    expect(ui.text(ui.all().find(n => n.props['data-testid'] === 'runout-report')!)).toBe(
      locale === 'ru'
        ? 'Кривизна превышает 10 мм⁻¹. Измените размер или форму перехода.'
        : 'Curvature exceeds 10/mm. Change the transition size or shape.',
    ),
  )
  expect(ui.button(apply).props.disabled).toBe(true)
  expect(ui.doc()).toEqual(before)
  ui.all()
    .find(n => n.tag === 'select' && n.props['aria-label'] === curveRole)!
    .props.onChange({ target: { value: 'wide-native-runout-curve' } })
  ui.all()
    .find(n => n.props['aria-label'] === (locale === 'ru' ? 'Положение шва, %' : 'Seam position, %'))!
    .props['onUpdate:modelValue'](50)
  quantityField(ui, locale === 'ru' ? 'Длина касательных, мм' : 'Tangent length, mm').props['onUpdate:modelValue'](
    '0.5 mm',
  )
  await flushClearance()
  await vi.waitFor(() => expect(ui.button(apply).props.disabled, ui.text(ui.all()[0])).toBe(false), { timeout: 5000 })
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all().find(n => n.props['data-testid'] === 'runout-report')!)).toBe(
    locale === 'ru' ? 'G2 и кривизна ≤10 мм⁻¹ подтверждены' : 'G2 and curvature ≤10/mm confirmed',
  )
  await commandKey(ui, 'Enter')
  const committed = ui.doc()
  expect(committed.surfaces).toHaveLength(3)
  expect(committed.surfaces?.slice(0, 2)).toEqual(before.surfaces)
  expect(committed.curves).toEqual(before.curves)
  expect(committed.surfaces?.[2].surface.degreeV).toBe(5)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await ui.click('↷')
  expect(ui.doc()).toEqual(committed)
  const restored = await mount({ locale }, ui.serialized())
  expect(restored.doc().surfaces).toEqual(committed.surfaces)
})

it('adds a certified Minkowski body through the visible action and clears its proof on Undo', async () => {
  const { box3d } = await import('./fixtures/minkowski3d-cases')
  const seed = {
    version: 1 as const,
    sketches: [],
    bodies: [
      { id: 'a', name: 'First', mesh: box3d([0, 0, 0], [2, 3, 4]) },
      { id: 'b', name: 'Second', mesh: box3d([-1, -1, -1], [1, 1, 1]) },
    ],
  }
  const ui = await mount({ seedDocument: seed })
  await ui.click('First')
  expect(ui.button('Minkowski sum').props.disabled).toBe(true)
  await ui.click('Second', true)
  expect(ui.button('Minkowski sum').props.disabled).toBe(false)
  const before = ui.doc()
  await ui.click('Minkowski sum')
  expect(ui.doc().bodies).toHaveLength(3)
  expect(ui.doc().bodies.slice(0, 2)).toEqual(before.bodies)
  expect(inspectPolygonMesh(ui.doc().bodies[2].mesh).signedVolumeMm3).toBeCloseTo(120, 8)
  expect(ui.button('Download certificate')).toBeDefined()
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props['aria-label'] === 'Minkowski sum certificate')).toBe(false)
})
it('discards canceled Minkowski results and leaves source bodies untouched on refusal', async () => {
  const { box3d } = await import('./fixtures/minkowski3d-cases')
  const seed = {
    version: 1 as const,
    sketches: [],
    bodies: [
      { id: 'a', name: 'First', mesh: box3d([0, 0, 0], [2, 3, 4]) },
      { id: 'b', name: 'Second', mesh: box3d([-1, -1, -1], [1, 1, 1]) },
    ],
  }
  const ui = await mount({ seedDocument: seed })
  await ui.click('First')
  await ui.click('Second', true)
  const before = ui.doc()
  let finish!: (r: unknown) => void
  previewWorkerRun.mockImplementationOnce(
    () =>
      new Promise(r => {
        finish = r
      }),
  )
  await ui.click('Minkowski sum')
  await commandKey(ui, 'Escape')
  const { applySolidMinkowski } = await import('../src/kernel/solidMinkowski')
  finish(applySolidMinkowski(seed as DirectDocument, { ids: ['a', 'b'], createdId: 'late', ru: false }))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.click('First')
  await ui.click('Second', true)
  previewWorkerRun.mockRejectedValueOnce(Error('Minkowski 3D refused: work budget exceeded'))
  await ui.click('Minkowski sum')
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props.role === 'alert')).toBe(true)
})

it('certifies original B-rep definitions through the Minkowski action and exposes a checked source tolerance', async () => {
  const seed = {
    version: 1 as const,
    sketches: [],
    bodies: [createBrepBox([0, 0, 0], [2, 3, 4]), createBrepBox([-1, -1, -1], [1, 1, 1])].map((brep, i) => ({
      id: i ? 'b' : 'a',
      name: i ? 'Second' : 'First',
      brep,
      mesh: tessellateNurbsBrep(brep, 1),
    })),
  }
  const ui = await mount({ seedDocument: seed })
  await ui.click('First')
  await ui.click('Second', true)
  expect(
    ui.all().some(n => n.tag === 'input' && n.props['aria-label'] === 'Minkowski source surface tolerance, mm'),
  ).toBe(true)
  const before = ui.doc()
  await ui.click('Minkowski sum')
  expect(ui.doc().bodies).toHaveLength(3)
  expect(ui.doc().bodies.slice(0, 2)).toEqual(before.bodies)
  expect(
    ui
      .all()
      .some(
        n =>
          n.props['aria-label'] === 'Minkowski sum certificate' &&
          ui.text(n).includes('Source surface sum enclosures verified.'),
      ),
  ).toBe(true)
  expect(
    ui
      .all()
      .some(
        n =>
          n.props['aria-label'] === 'Minkowski sum certificate' &&
          ui.text(n).includes('Topology preserved through rounding.'),
      ),
  ).toBe(true)
  expect(
    ui
      .all()
      .some(
        n =>
          n.props['aria-label'] === 'Minkowski sum certificate' &&
          ui.text(n).includes('Source surface and sum approximation topology proved.'),
      ),
  ).toBe(true)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})
it('refuses an invalid Minkowski source tolerance without adding a body or history', async () => {
  const seed = {
    version: 1 as const,
    sketches: [],
    bodies: [createBrepBox([0, 0, 0], [2, 3, 4]), createBrepBox([-1, -1, -1], [1, 1, 1])].map((brep, i) => ({
      id: i ? 'b' : 'a',
      name: i ? 'Second' : 'First',
      brep,
      mesh: tessellateNurbsBrep(brep, 1),
    })),
  }
  const ui = await mount({ seedDocument: seed })
  await ui.click('First')
  await ui.click('Second', true)
  const before = ui.doc()
  const field = ui
    .all()
    .find(n => n.tag === 'input' && n.props['aria-label'] === 'Minkowski source surface tolerance, mm')!
  field.props['onUpdate:modelValue'](0)
  await nextTick()
  await ui.click('Minkowski sum')
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props.role === 'alert')).toBe(true)
})

it('shows source-only topology without claiming the sum topology', async () => {
  // Render-only weaker claims; the worker's certificate binding and the actual
  // nonstar geometry paths have separate protocol and cross-runtime checks.
  const { applySolidMinkowski } = await import('../src/kernel/solidMinkowski')
  for (const proved of [true, false]) {
    const seed = {
      version: 1 as const,
      sketches: [],
      bodies: [createBrepBox([0, 0, 0], [2, 3, 4]), createBrepBox([-1, -1, -1], [1, 1, 1])].map((brep, i) => ({
        id: i ? 'b' : 'a',
        name: i ? 'Second' : 'First',
        brep,
        mesh: tessellateNurbsBrep(brep, 1),
      })),
    }
    const ui = await mount({ seedDocument: seed })
    await ui.click('First')
    await ui.click('Second', true)
    previewWorkerRun.mockImplementationOnce((job: MainSolidJob) => ({
      ...applySolidMinkowski(job.document, job.options),
      approximationTopology: null,
      sourceApproximationTopology: [proved, true],
    }))
    await ui.click('Minkowski sum')
    const notice = ui.all().find(n => n.props['aria-label'] === 'Minkowski sum certificate')!
    expect(notice).toBeDefined()
    expect(ui.text(notice)).toContain(
      proved
        ? 'Source body topology is preserved; sum topology is unproved.'
        : 'Source surface approximation topology is unproved.',
    )
    expect(ui.text(notice)).not.toContain('Source surface and sum approximation topology proved.')
  }
})

for (const locale of ['en', 'ru'])
  it('adds explicit edges without clearing selection or editing geometry: ' + locale, async () => {
    const seed = cylinderSeed(),
      ui = await mount({ locale, seedDocument: seed })
    await ui.click('Imported cylinder')
    await ui.click(locale === 'ru' ? 'Рёбра' : 'Edges')
    const field = (en: string, ru: string) => ui.all().find(n => n.props['aria-label'] === (locale === 'ru' ? ru : en))!
    const before = ui.doc(),
      picker = field('Select edge', 'Выбрать ребро')
    picker.props.onKeydown({ key: 'ArrowDown', preventDefault() {}, stopPropagation() {} })
    await flushClearance()
    const first = picker.props.value,
      additional = field('Additional edge', 'Дополнительное ребро')
    const option = additional.children.find((n: Node) => n.props?.value >= 0 && n.props.value !== first)
    expect(option).toBeDefined()
    additional.props['onUpdate:modelValue'](option.props.value)
    await flushClearance()
    await ui.click(locale === 'ru' ? 'Добавить ребро' : 'Add edge')
    expect(ui.text(ui.all()[0])).toContain(locale === 'ru' ? 'Рёбра: 2' : 'Edges: 2')
    additional.props['onUpdate:modelValue'](option.props.value)
    await flushClearance()
    await ui.click(locale === 'ru' ? 'Добавить ребро' : 'Add edge')
    expect(ui.text(ui.all()[0])).toContain(locale === 'ru' ? 'Рёбра: 2' : 'Edges: 2')
    expect(ui.doc()).toEqual(before)
  })

for (const locale of ['en', 'ru'])
  it('rejects a shared version replaced during decoding and retries the latest version: ' + locale, async () => {
    const ui = await mount({ locale })
    await ui.click(locale === 'ru' ? 'Куб' : 'Box')
    const local = ui.doc()
    const stale = structuredClone(local),
      latest = structuredClone(local)
    stale.bodies[0].name = 'Obsolete external version'
    latest.bodies[0].name = 'Latest external version'
    localStorage.setItem('scad-solid-modeler-v1', stringifyMeshJson(stale))
    ui.storageChanged()
    await flushClearance()
    const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
    previewWorkerRun.mockImplementation(job =>
      job.kind === 'restoreDocument' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
    )
    const load =
      locale === 'ru'
        ? 'Загрузить сохранённую версию · локальная останется в Undo'
        : 'Load saved version · keep local in Undo'
    try {
      await ui.click(load)
      expect(requests).toHaveLength(1)
      localStorage.setItem('scad-solid-modeler-v1', stringifyMeshJson(latest))
      ui.storageChanged()
      requests[0].resolve(parseDirectDocument(requests[0].job.text))
      await flushClearance()
      expect(ui.text(ui.all()[0])).not.toContain('Obsolete external version')
      expect(ui.text(ui.all()[0])).not.toContain('Latest external version')
      expect(ui.text(ui.all()[0])).toContain(
        locale === 'ru'
          ? 'Документ изменился во время загрузки. Повторите загрузку.'
          : 'Document changed while loading. Load it again.',
      )
      expect(ui.button(load).props.disabled).toBe(false)
      await ui.click(load)
      expect(requests).toHaveLength(2)
      requests[1].resolve(parseDirectDocument(requests[1].job.text))
      await flushClearance()
      expect(ui.doc()).toEqual(latest)
      expect(ui.text(ui.all()[0])).toContain('Latest external version')
      previewWorkerRun.mockReset()
      await ui.click('↶')
      expect(ui.doc()).toEqual(local)
    } finally {
      previewWorkerRun.mockReset()
    }
  })

it('reports a failed draft reference publication and allows the next edit to save', async () => {
  const ui = await mount()
  await ui.click('Cube')
  const prior = ui.serialized()
  const safe = await import('../src/core/safeStorage')
  const original = safe.storageSet
  const spy = vi
    .spyOn(safe, 'storageSet')
    .mockImplementation((key, value) => (key === 'scad-solid-modeler-v1' ? false : original(key, value)))
  try {
    await ui.click('Box')
    await vi.waitFor(() => expect(ui.text(ui.all()[0])).toContain('Document saved to IndexedDB, but its reference'))
    expect(ui.serialized()).toBe(prior)
  } finally {
    spy.mockRestore()
  }
  await ui.click('Box')
  await vi.waitFor(() => expect(ui.serialized()).not.toBe(prior))
  expect(ui.text(ui.all()[0])).not.toContain('its reference and other tabs could not be updated')
})

it('restores the committed durable geometry after reference publication fails and the editor is reopened', async () => {
  await geometryKernel.warmGeometryKernel()
  vi.stubGlobal('indexedDB', new IDBFactory())
  const heads = await import('../src/kernel/solidDraftHeadStore')
  const actual = await vi.importActual<typeof import('../src/kernel/solidDraftHeadStore')>(
    '../src/kernel/solidDraftHeadStore',
  )
  const read = vi.spyOn(heads, 'readSolidDraftHead').mockImplementation(actual.readSolidDraftHead)
  const write = vi.spyOn(heads, 'writeSolidDraftHead').mockImplementation(actual.writeSolidDraftHead)
  const safe = await import('../src/core/safeStorage'),
    original = safe.storageSet
  let publication: ReturnType<typeof vi.spyOn> | undefined
  try {
    const ui = await mount()
    await vi.waitFor(() => expect(ui.text(ui.all()[0])).not.toContain('Restoring geometry…'))
    await ui.click('Box')
    await vi.waitFor(async () =>
      expect((await actual.readSolidDraftHead('scad-solid-modeler-v1'))?.text).toBe(ui.serialized()),
    )
    const oldReference = ui.serialized()
    publication = vi
      .spyOn(safe, 'storageSet')
      .mockImplementation((key, value) => (key === 'scad-solid-modeler-v1' ? false : original(key, value)))
    await ui.click('Box')
    await vi.waitFor(() => expect(ui.text(ui.all()[0])).toContain('Document saved to IndexedDB, but its reference'))
    const committed = await actual.readSolidDraftHead('scad-solid-modeler-v1')
    expect(committed).not.toBeNull()
    expect(committed!.text).not.toBe(oldReference)
    const expected = parseDirectDocument(committed!.text)
    expect(expected.bodies).toHaveLength(3)
    publication.mockRestore()
    publication = undefined
    mounts.pop()!()
    const recovered = await mount({}, oldReference)
    await vi.waitFor(() => expect(recovered.text(recovered.all()[0])).not.toContain('Restoring geometry…'))
    await recovered.click('Box')
    await vi.waitFor(() => expect(recovered.doc().bodies).toHaveLength(4))
    expect(recovered.doc().bodies.slice(0, 3)).toEqual(JSON.parse(stringifyMeshJson(expected.bodies)))
    await recovered.click('↶')
    await vi.waitFor(() => expect(recovered.doc().bodies).toHaveLength(3))
    expect(recovered.doc().bodies).toEqual(JSON.parse(stringifyMeshJson(expected.bodies)))
  } finally {
    publication?.mockRestore()
    read.mockRestore()
    write.mockRestore()
  }
})

it.each(['Escape', 'selection'])('drops a late duplicate after %s and permits a fresh duplicate', async action => {
  const { applySolidSceneEdit } = await import('../src/kernel/solidSceneEdit')
  const requests: Array<{ job: MainSolidJob; resolve: (value: unknown) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'sceneEdit' ? new Promise(resolve => requests.push({ job, resolve })) : undefined,
  )
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Duplicate')
  expect(requests).toHaveLength(1)
  expect(ui.doc()).toEqual(before)
  if (action === 'Escape') await commandKey(ui, 'Escape')
  else await ui.click('Profile')
  requests[0].resolve(applySolidSceneEdit(requests[0].job.document, requests[0].job.options))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await ui.click('Cube')
  await ui.click('Duplicate')
  expect(requests).toHaveLength(2)
  requests[1].resolve(applySolidSceneEdit(requests[1].job.document, requests[1].job.options))
  await flushClearance()
  expect(ui.doc().bodies).toHaveLength(before.bodies.length + 1)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('retains the model after a duplicate worker failure and allows retry', async () => {
  const { applySolidSceneEdit } = await import('../src/kernel/solidSceneEdit')
  let fail = true
  previewWorkerRun.mockImplementation(job => {
    if (job.kind !== 'sceneEdit') return undefined
    if (fail) return Promise.reject(Error('Duplicate worker unavailable'))
    return Promise.resolve(applySolidSceneEdit(job.document, job.options))
  })
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Duplicate')
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('Duplicate worker unavailable')
  fail = false
  await ui.click('Duplicate')
  await flushClearance()
  expect(ui.doc().bodies).toHaveLength(before.bodies.length + 1)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it.each([
  ['ru', 'Не удалось получить корректный результат вычисления.'],
  ['en', 'A valid calculation result could not be received.'],
])('localizes duplicate worker protocol failures in %s without changing geometry', async (locale, message) => {
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'sceneEdit'
      ? Promise.reject(Object.assign(Error('Malformed worker response'), { code: 'CAD_PROTOCOL' }))
      : undefined,
  )
  const ui = await mount({ locale })
  await ui.click(locale === 'ru' ? 'Куб' : 'Cube')
  const before = ui.doc()
  await ui.click(locale === 'ru' ? 'Копия' : 'Duplicate')
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain(message)
  expect(ui.text(ui.all()[0])).not.toContain('Malformed worker response')
})

it('explains why a mixed body and NURBS selection cannot be duplicated partially', async () => {
  const ui = await mount()
  await ui.click('NURBS curve')
  await ui.click('Cube', true)
  const before = ui.doc(),
    command = ui.commands().find(command => command.id === 'duplicate')!
  expect(command.enabled).toBe(false)
  expect(command.disabledReason).toBe('Select only bodies or sketches to duplicate')
  expect(ui.doc()).toEqual(before)
})

it.each(['ctrlKey', 'metaKey'])('duplicates from %s D with one undoable worker result', async modifier => {
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  const prevented = await commandKey(ui, 'd', undefined, { [modifier]: true })
  await flushClearance()
  expect(prevented).toHaveBeenCalled()
  expect(ui.doc().bodies).toHaveLength(before.bodies.length + 1)
  await commandKey(ui, 'z', undefined, { [modifier]: true })
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'z', undefined, { [modifier]: true, shiftKey: true })
  await flushClearance()
  expect(ui.doc().bodies).toHaveLength(before.bodies.length + 1)
})

it('keeps keyboard duplication consistent with disabled mixed-selection commands', async () => {
  const ui = await mount()
  await ui.click('NURBS curve')
  await ui.click('Cube', true)
  const before = ui.doc()
  previewWorkerRun.mockClear()
  await commandKey(ui, 'd', undefined, { ctrlKey: true })
  await flushClearance()
  expect(previewWorkerRun.mock.calls.some(([job]) => job.kind === 'sceneEdit')).toBe(false)
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('Select only bodies or sketches to duplicate')
})

it('keeps duplicate shortcuts and menu blocked until the active extrusion is cancelled', async () => {
  const ui = await mount()
  await ui.click('Profile')
  await ui.click('Extrude')
  await flushClearance()
  const before = ui.doc(),
    command = ui.commands().find(command => command.id === 'duplicate')!
  expect(command.enabled).toBe(false)
  expect(command.disabledReason).toBe('Finish the current command')
  previewWorkerRun.mockClear()
  await commandKey(ui, 'd', undefined, { ctrlKey: true })
  await flushClearance()
  expect(previewWorkerRun.mock.calls.some(([job]) => job.kind === 'sceneEdit')).toBe(false)
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('Finish the current command')
  await commandKey(ui, 'Escape')
  await commandKey(ui, 'd', undefined, { ctrlKey: true })
  await flushClearance()
  expect(ui.doc().sketches).toHaveLength(before.sketches.length + 1)
  expect(ui.doc().bodies).toEqual(before.bodies)
})

// Roadmap C2: interaction matrix generated from the live command inventories.
// Every Solid palette command and every registry command is enumerated at run
// time; each step either runs headlessly, records a skip with its reason, or
// fails. The report lands in tmp/command-matrix.{json,md} (not committed).
type MatrixStatus = 'pass' | 'skip' | 'fail'
type MatrixCell = { status: MatrixStatus; note?: string }
type MatrixRow = {
  source: 'solid' | 'registry'
  id: string
  label: string
  kind: string
  fixture: string
  steps: Record<string, MatrixCell>
}
const MATRIX_STEPS = [
  'palette',
  'shortcut',
  'exactInput',
  'preview',
  'apply',
  'escape',
  'undoRedo',
  'repeat',
  'selectionChange',
  'workerError',
] as const
// Known defects found by the matrix and recorded in the C2 roadmap row: "<command>:<step>".
const MATRIX_KNOWN_FAILURES = new Set<string>([])
type MatrixUi = Awaited<ReturnType<typeof mount>>
// `panel` fills command fields a user would set for this input after the command opens.
type MatrixFixture = {
  name: string
  other: string
  draft?: string
  setup: (ui: MatrixUi) => Promise<void>
  panel?: (ui: MatrixUi) => Promise<void>
}
const MATRIX_FIXTURES: MatrixFixture[] = [
  { name: 'empty selection', other: 'Cube', setup: async () => {} },
  {
    name: 'closed sketch',
    other: 'Cube',
    setup: async ui => {
      await ui.click('Profile')
    },
  },
  {
    name: 'circle sketch',
    other: 'Cube',
    setup: async ui => {
      await ui.click('Circle')
    },
  },
  {
    name: 'open sketch',
    other: 'Cube',
    setup: async ui => {
      await ui.click('Line')
    },
  },
  {
    name: 'mesh body',
    other: 'Profile',
    setup: async ui => {
      await ui.click('Cube')
    },
  },
  {
    name: 'two closed sketches',
    other: 'Cube',
    setup: async ui => {
      await ui.click('Profile')
      await ui.click('Circle', true)
    },
  },
  {
    name: 'B-rep body',
    other: 'Cube',
    setup: async ui => {
      await ui.click('Box')
    },
  },
  {
    name: 'B-rep and mesh bodies',
    other: 'Profile',
    setup: async ui => {
      await ui.click('Box')
      await ui.click('Cube', true)
    },
  },
  {
    name: 'body face',
    other: 'Profile',
    setup: async ui => {
      await ui.click('Cube')
      await ui.click('Faces')
      await vi.waitFor(() =>
        expect(ui.all(ui.svg()).some(n => n.tag === 'polygon' && n.props.onPointerdown)).toBe(true),
      )
      await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polygon' && n.props.onPointerdown)!)
    },
  },
  {
    name: 'B-rep edge',
    other: 'Cube',
    setup: async ui => {
      await ui.click('Box')
      await ui.click('Edges')
      await vi.waitFor(() => expect(ui.all(ui.svg()).some(n => n.props['data-topology-edge'] !== undefined)).toBe(true))
      await ui.pointer(ui.all(ui.svg()).find(n => n.props['data-topology-edge'] !== undefined)!)
    },
  },
  {
    name: 'NURBS curve',
    other: 'Cube',
    setup: async ui => {
      await ui.click('NURBS curve')
    },
  },
  {
    name: 'NURBS surface',
    other: 'Cube',
    setup: async ui => {
      await ui.click('NURBS surface')
    },
  },
  // Seeded fixtures with inputs the commands accept; they replace the default draft, so `other` is a seeded object.
  {
    name: 'two NURBS curves',
    other: 'Other curve',
    draft: matrixDraft({
      curves: [
        {
          id: 'loft-a',
          name: 'Section A',
          curve: {
            degree: 1,
            knots: [0, 0, 1, 1],
            controlPoints: [
              [0, 0, 0],
              [10, 0, 0],
            ],
            weights: [1, 1],
          },
        },
        {
          id: 'loft-b',
          name: 'Section B',
          curve: {
            degree: 1,
            knots: [0, 0, 1, 1],
            controlPoints: [
              [0, 0, 10],
              [10, 0, 10],
            ],
            weights: [1, 1],
          },
        },
        {
          id: 'other-curve',
          name: 'Other curve',
          curve: {
            degree: 1,
            knots: [0, 0, 1, 1],
            controlPoints: [
              [0, 20, 0],
              [10, 20, 0],
            ],
            weights: [1, 1],
          },
        },
      ],
    }),
    setup: async ui => {
      await ui.click('Section A')
      await ui.click('Section B', true)
    },
  },
  {
    name: 'two NURBS surfaces',
    other: 'Other surface',
    draft: matrixDraft({ surfaces: matrixSurfaces() }),
    setup: async ui => {
      await ui.click('Match reference')
      await ui.click('Match edited', true)
    },
  },
  {
    name: 'four boundary curves',
    other: 'Other curve',
    draft: matrixDraft({
      curves: [
        ...[
          [
            [0, 0, 0],
            [2, 0, 0],
          ],
          [
            [0, 2, 0],
            [2, 2, 0],
          ],
          [
            [0, 0, 0],
            [0, 2, 0],
          ],
          [
            [2, 0, 0],
            [2, 2, 0],
          ],
        ].map((controlPoints, i) => ({
          id: 'edge' + i,
          name: ['Bottom', 'Top', 'Left', 'Right'][i],
          curve: { degree: 1, knots: [0, 0, 1, 1], controlPoints, weights: [1, 1] },
        })),
        {
          id: 'other-curve',
          name: 'Other curve',
          curve: {
            degree: 1,
            knots: [0, 0, 1, 1],
            controlPoints: [
              [0, 20, 0],
              [10, 20, 0],
            ],
            weights: [1, 1],
          },
        },
      ],
    }),
    setup: async ui => {
      for (const [i, name] of ['Bottom', 'Top', 'Left', 'Right'].entries()) await ui.click(name, i > 0)
    },
  },
  {
    name: 'runout source, planar end and spatial curve',
    other: 'Other surface',
    draft: matrixDraft(matrixRunout()),
    setup: async ui => {
      await ui.click('Source runout')
      await ui.click('End runout', true)
      await ui.click('Runout curve', true)
    },
  },
  {
    name: 'two B-rep bodies',
    other: 'Profile',
    setup: async ui => {
      await ui.click('Box')
      await ui.click('Box')
      await settle()
      const name = ui
        .doc()
        .bodies.filter(body => body.brep)
        .at(-1)!.name
      // Both boxes share a name: add the unselected tree entry to the selection.
      for (const row of ui
        .all()
        .filter(n => n.tag === 'button' && ui.text(n).startsWith(name) && n.props['aria-pressed'] === false))
        row.props.onClick({ shiftKey: true })
      await settle()
    },
  },
  {
    name: 'linked instance',
    other: 'Profile',
    setup: async ui => {
      await ui.click('Box')
      await ui.click('Create linked instance')
      await settle(250)
      await commandKey(ui, 'Enter')
      await settle(250)
      const instance = ui.doc().bodies.find(body => body.instance)
      if (instance) await ui.click(instance.name)
    },
  },
  {
    name: 'undo history',
    other: 'Cube',
    setup: async ui => {
      await ui.click('Box')
      await settle()
      await ui.click('↶')
      await settle()
    },
  },
  // Apply inputs for commands whose first enabling fixture is valid but outside their tolerance or domain.
  {
    name: 'straight cubic NURBS curve',
    other: 'Other curve',
    draft: matrixDraft({ curves: [matrixLine('straight-cubic', 'Straight cubic', 3), matrixOtherCurve()] }),
    setup: async ui => {
      await ui.click('Straight cubic')
    },
  },
  {
    name: 'planar biquadratic NURBS surface',
    other: 'Other surface',
    draft: matrixDraft({
      surfaces: [matrixPlane('plane', 'Plane', 0), matrixPlane('other-surface', 'Other surface', 20)],
    }),
    setup: async ui => {
      await ui.click('Plane')
    },
  },
  {
    name: 'overlapping closed profiles',
    other: 'Other profile',
    draft: matrixDraft({
      sketches: [
        { id: 'plate', name: 'Plate', closed: true, points: matrixSquare(-4, 4) },
        { id: 'inset', name: 'Inset', closed: true, points: matrixSquare(0, 6) },
        { id: 'other-profile', name: 'Other profile', closed: true, points: matrixSquare(20, 22) },
      ],
    }),
    setup: async ui => {
      await ui.click('Plate')
      await ui.click('Inset', true)
    },
  },
  {
    name: 'open profile chain',
    other: 'Other profile',
    draft: matrixDraft({
      sketches: [
        {
          id: 'chain-a',
          name: 'Chain A',
          closed: false,
          points: [
            [0, 0],
            [10, 0],
            [10, 10],
          ],
        },
        {
          id: 'chain-b',
          name: 'Chain B',
          closed: false,
          points: [
            [10, 10],
            [0, 10],
            [0, 0],
          ],
        },
        { id: 'other-profile', name: 'Other profile', closed: true, points: matrixSquare(20, 22) },
      ],
    }),
    setup: async ui => {
      await ui.click('Chain A')
      await ui.click('Chain B', true)
    },
  },
  {
    name: 'two polygon sections',
    other: 'Other profile',
    draft: matrixDraft({
      sketches: [
        { id: 'lower', name: 'Lower section', closed: true, points: matrixSquare(0, 2) },
        {
          id: 'upper',
          name: 'Upper section',
          closed: true,
          points: matrixSquare(0, 2),
          plane: { origin: [0, 0, 3], u: [1, 0, 0], v: [0, 1, 0] },
        },
        { id: 'other-profile', name: 'Other profile', closed: true, points: matrixSquare(20, 22) },
      ],
    }),
    setup: async ui => {
      await ui.click('Lower section')
      await ui.click('Upper section', true)
    },
  },
]
// Commands whose first enabling fixture blocks Apply run on the fixture with valid input instead.
const MATRIX_PREFERRED_FIXTURE: Record<string, string> = {
  'nurbs-rebuild': 'straight cubic NURBS curve',
  'nurbs-reduce': 'straight cubic NURBS curve',
  'nurbs-surface-rebuild': 'planar biquadratic NURBS surface',
  'nurbs-surface-reduce': 'planar biquadratic NURBS surface',
  'profile-intersection': 'overlapping closed profiles',
  'profile-prepare': 'open profile chain',
  loft: 'two polygon sections',
  'brep-difference': 'two B-rep bodies',
}
function matrixSquare(from: number, to: number) {
  return [
    [from, from],
    [to, from],
    [to, to],
    [from, to],
  ]
}
function matrixLine(id: string, name: string, degree: number) {
  return {
    id,
    name,
    curve: {
      degree,
      knots: [...Array(degree + 1).fill(0), ...Array(degree + 1).fill(1)],
      controlPoints: Array.from({ length: degree + 1 }, (_, i) => [i, 0, 0]),
      weights: Array(degree + 1).fill(1),
    },
  }
}
function matrixOtherCurve() {
  return {
    ...matrixLine('other-curve', 'Other curve', 1),
    curve: {
      ...matrixLine('', '', 1).curve,
      controlPoints: [
        [0, 20, 0],
        [10, 20, 0],
      ],
    },
  }
}
function matrixPlane(id: string, name: string, offset: number) {
  return {
    id,
    name,
    segmentsU: 4,
    segmentsV: 4,
    surface: {
      degreeU: 2,
      degreeV: 2,
      knotsU: [0, 0, 0, 1, 1, 1],
      knotsV: [0, 0, 0, 1, 1, 1],
      controlPoints: Array.from({ length: 3 }, (_, i) => Array.from({ length: 3 }, (_, j) => [i, j + offset, 0])),
      weights: Array.from({ length: 3 }, () => [1, 1, 1]),
    },
  }
}
function matrixDraft(extra: Record<string, unknown>) {
  return JSON.stringify({ version: 1, sketches: [], bodies: [], ...extra })
}
function matrixSurfaces() {
  const surface = {
    degreeU: 3,
    degreeV: 3,
    knotsU: [0, 0, 0, 0, 1, 1, 1, 1],
    knotsV: [0, 0, 0, 0, 1, 1, 1, 1],
    controlPoints: Array.from({ length: 4 }, (_, i) =>
      Array.from({ length: 4 }, (_, j) => [i, j, 0.15 * i * i + 0.1 * i * j + 0.2 * j * j]),
    ),
    weights: Array.from({ length: 4 }, (_, i) =>
      Array.from({ length: 4 }, (_, j) => 1 + 0.03 * i + 0.02 * j + 0.01 * i * j),
    ),
  }
  const a = { id: 'match-a', name: 'Match reference', surface, segmentsU: 4, segmentsV: 4 },
    b = structuredClone(a),
    c = structuredClone(a)
  b.id = 'match-b'
  b.name = 'Match edited'
  b.surface.controlPoints.forEach(row => row.forEach(p => (p[0] += 5)))
  c.id = 'other-surface'
  c.name = 'Other surface'
  c.surface.controlPoints.forEach(row => row.forEach(p => (p[1] += 20)))
  return [a, b, c]
}
function matrixRunout(height = 0.5) {
  const source = {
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
  }
  const plane = { ...source, controlPoints: source.controlPoints.map(row => row.map(p => [p[0], 1, p[1]])) }
  const other = { ...source, controlPoints: source.controlPoints.map(row => row.map(p => [p[0], p[1] + 20, 0])) }
  return {
    surfaces: [
      { id: 'source-runout', name: 'Source runout', surface: source, segmentsU: 4, segmentsV: 4 },
      { id: 'end-runout', name: 'End runout', surface: plane, segmentsU: 4, segmentsV: 4 },
      { id: 'other-surface', name: 'Other surface', surface: other, segmentsU: 4, segmentsV: 4 },
    ],
    curves: [
      {
        id: 'runout-curve',
        name: 'Runout curve',
        // A 0.5 mm transition stays under the 10/mm curvature guard; 0.1 mm exceeds it.
        curve: {
          degree: 1,
          knots: [0, 0, 1, 1],
          controlPoints: [
            [0, 1, height],
            [1, 1, height],
          ],
          weights: [1, 1],
        },
      },
    ],
  }
}
const mountFixture = (fixture: MatrixFixture) => mount({}, fixture.draft)
// Jobs that only feed display, snapping or restore; a worker error there is not a command failure.
const DISPLAY_JOBS = new Set([
  'restoreDocument',
  'displayMesh',
  'topology',
  'bodyEdges',
  'bodySnaps',
  'sketchSnaps',
  'surfaceMesh',
  'curveDisplay',
  'profileDisplay',
  'faceSketch',
  'surfaceBoundary',
])
const settle = async (ms = 120) => {
  await new Promise(resolve => setTimeout(resolve, ms))
  await flushClearance()
}
const applyButton = (ui: MatrixUi) =>
  ui
    .all()
    .find(
      n =>
        n.tag === 'button' &&
        n.props.class === 'primary' &&
        ui.text(n).endsWith('· Enter') &&
        n.parent?.props.class === 'command-actions',
    )
const commandJobs = () =>
  [previewWorkerRun, primitiveWorkerRun, measurementWorkerRun]
    .flatMap(mock => mock.mock.calls.map(([job]) => job?.kind as string))
    .filter(kind => kind && !DISPLAY_JOBS.has(kind))
const resetWorkers = () => {
  for (const mock of [
    previewWorkerRun,
    primitiveWorkerRun,
    measurementWorkerRun,
    displayWorkerRun,
    topologyWorkerRun,
    bodyEdgesWorkerRun,
    bodySnapsWorkerRun,
    sketchSnapsWorkerRun,
    surfaceDisplayWorkerRun,
    boundaryWorkerRun,
    faceSketchWorkerRun,
  ])
    mock.mockReset()
  downloadArtifactBytes.mockReset()
}
const unmountAll = () => {
  mounts.splice(0).forEach(f => f())
}
const clearWorkerCalls = () => {
  for (const mock of [previewWorkerRun, primitiveWorkerRun, measurementWorkerRun]) mock.mockClear()
}
// Polls until Apply is enabled; a disabled Apply must state its reason.
async function awaitApply(ui: MatrixUi) {
  for (let i = 0; i < 20 && applyButton(ui)?.props.disabled; i++) await settle(100)
  const apply = applyButton(ui),
    reason = apply?.parent && ui.all(apply.parent).find(n => n.props.class === 'command-blocked')
  return { apply, enabled: !!apply && !apply.props.disabled, reason: reason ? ui.text(reason).trim() : '' }
}
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b)
function solidShortcutKey(shortcut: string | undefined) {
  if (!shortcut) return undefined
  const parts = shortcut.split(' '),
    key = parts.at(-1)!
  return {
    key: key === 'Del' ? 'Delete' : key.length === 1 ? key.toLowerCase() : key,
    ctrlKey: parts.includes('Ctrl'),
    shiftKey: parts.includes('Shift'),
  }
}
async function openSolidCommandFromPalette(ui: MatrixUi, id: string) {
  const command = ui.commands().find(c => c.id === id)!
  await commandKey(ui, 'k', undefined, { ctrlKey: true })
  await nextTick()
  const option = ui
    .all()
    .find(
      n =>
        n.props.role === 'option' &&
        ui.all(n).some(c => c.props.class === 'command-label' && ui.text(c) === command.label),
    )
  if (!option) return 'option not rendered'
  option.props.onClick()
  await settle()
  return ui.all().some(n => n.props.role === 'option') ? 'palette stayed open' : ''
}
async function runSolidRow(id: string, fixture: MatrixFixture): Promise<MatrixRow> {
  const steps: Record<string, MatrixCell> = {},
    set = (step: string, status: MatrixStatus, note?: string) => {
      steps[step] = { status, ...(note ? { note } : {}) }
    }
  // A: palette (mouse), preview, Escape.
  resetWorkers()
  let ui = await mountFixture(fixture)
  await fixture.setup(ui)
  clearWorkerCalls()
  const entry = ui.commands().find(c => c.id === id) as { label: string; shortcut?: string }
  const label = entry.label,
    shortcut = entry.shortcut
  let before = ui.doc()
  const paletteError = await openSolidCommandFromPalette(ui, id)
  set('palette', paletteError ? 'fail' : 'pass', paletteError || undefined)
  if (applyButton(ui)) await fixture.panel?.(ui)
  const kind = applyButton(ui) ? 'modal' : same(ui.doc(), before) ? 'view' : 'document'
  if (kind === 'modal') {
    const { enabled, reason } = await awaitApply(ui)
    const jobs = [...new Set(commandJobs())],
      marker = ui.all().some(n => n.props['data-preview'] !== undefined)
    if (enabled)
      set(
        'preview',
        'pass',
        jobs.length
          ? `worker ${jobs.join(',')}`
          : marker
            ? 'data-preview marker'
            : 'synchronous preview, Apply enabled',
      )
    else
      set(
        'preview',
        reason ? 'skip' : 'fail',
        reason ? `Apply blocked for this fixture: ${reason}` : 'Apply disabled without a stated reason',
      )
    await commandKey(ui, 'Escape')
    await settle(60)
    set(
      'escape',
      !applyButton(ui) && same(ui.doc(), before) ? 'pass' : 'fail',
      applyButton(ui) ? 'command still active' : same(ui.doc(), before) ? undefined : 'document changed',
    )
  } else {
    set('preview', 'skip', kind === 'document' ? 'commits immediately, no preview stage' : 'no document effect')
    set('escape', 'skip', kind === 'document' ? 'commits immediately, nothing to cancel' : 'no document effect')
  }
  unmountAll()
  // B: exact input, Apply, Undo/Redo, repeat.
  resetWorkers()
  lastJobs = []
  ui = await mountFixture(fixture)
  await fixture.setup(ui)
  before = ui.doc()
  clearWorkerCalls()
  await ui.click(label)
  await settle(kind === 'modal' ? 250 : 120)
  if (kind === 'modal') {
    await fixture.panel?.(ui)
    await awaitApply(ui)
    const panel = applyButton(ui)?.parent?.parent
    // First editable non-zero quantity: integers step down by one (counts, degrees), decimals scale to 80 %.
    const field =
      panel &&
      ui
        .all(panel)
        .find(
          n =>
            n.tag === 'input' &&
            n.props['onUpdate:modelValue'] &&
            !n.props.disabled &&
            n.props.type !== 'checkbox' &&
            n.props.type !== 'range' &&
            String(n.value) !== '' &&
            Number.isFinite(Number(n.value)) &&
            Number(n.value) !== 0 &&
            Number(n.value) !== 1,
        )
    if (field) {
      const current = Number(field.value),
        next = Number.isInteger(current) ? current - Math.sign(current) : Math.round(current * 8e5) / 1e6
      // Native number inputs cast through v-model.number; quantity fields parse text with units.
      field.props['onUpdate:modelValue'](field.props.type === 'number' ? next : String(next))
      await settle(150)
      const shown = Number(field.value)
      set(
        'exactInput',
        shown === next ? 'pass' : 'fail',
        `${current} -> ${next}${shown === next ? '' : ' (field shows ' + field.value + ')'}`,
      )
    } else {
      // Identity defaults (offsets 0, scale 1) give nothing to apply; enter a 5 mm offset as a user would.
      const zero =
        panel &&
        ui
          .all(panel)
          .find(
            n =>
              n.tag === 'input' &&
              n.props['onUpdate:modelValue'] &&
              !n.props.disabled &&
              n.props.type !== 'checkbox' &&
              n.props.type !== 'range' &&
              String(n.value) !== '' &&
              Number(n.value) === 0,
          )
      if (zero) {
        zero.props['onUpdate:modelValue'](zero.props.type === 'number' ? 5 : '5')
        await settle(150)
        set(
          'exactInput',
          Number(zero.value) === 5 ? 'pass' : 'fail',
          `0 -> 5${Number(zero.value) === 5 ? '' : ' (field shows ' + zero.value + ')'}`,
        )
      } else set('exactInput', 'skip', 'no numeric field in the command panel')
    }
    const { enabled, reason } = await awaitApply(ui)
    if (!enabled) {
      set(
        'apply',
        reason ? 'skip' : 'fail',
        reason ? `Apply blocked for this fixture: ${reason}` : 'Apply disabled without a stated reason',
      )
      set('undoRedo', 'skip', 'nothing applied')
      set('repeat', 'skip', 'nothing applied')
    } else {
      await commandKey(ui, 'Enter')
      await settle()
      lastJobs = [...new Set(commandJobs())]
      const applied = ui.doc(),
        changed = !same(applied, before)
      // A panel whose defaults are an identity (no numeric field to edit) closes on Enter without an edit.
      const identity = !changed && !applyButton(ui) && steps.exactInput?.status === 'skip'
      set(
        'apply',
        identity ? 'skip' : changed && !applyButton(ui) ? 'pass' : 'fail',
        identity
          ? 'defaults are an identity; Enter closed the command without an edit'
          : changed
            ? applyButton(ui)
              ? 'command stayed open'
              : undefined
            : 'Enter did not change the document',
      )
      if (changed) {
        await ui.click('↶')
        const undone = same(ui.doc(), before)
        await ui.click('↷')
        const redone = same(ui.doc(), applied)
        set(
          'undoRedo',
          undone && redone ? 'pass' : 'fail',
          undone ? (redone ? 'one Undo step' : 'Redo did not restore') : 'one Undo did not restore the document',
        )
        let repeat = ui.commands().find(c => c.id === 'repeat')!
        // Most commands consume their input; pick the fixture again as a user would before repeating.
        let consumed = ''
        if (repeat.enabled === false) {
          // Commands that replace their inputs (profile Booleans, preparation) leave nothing to pick again.
          await fixture.setup(ui).catch((e: Error) => (consumed = e.message))
          await settle()
          repeat = ui.commands().find(c => c.id === 'repeat')!
        }
        const repeatBase = ui.doc()
        if (consumed) set('repeat', 'skip', `Apply replaced the fixture input (${consumed})`)
        else if (repeat.enabled === false) set('repeat', 'skip', `Repeat disabled: ${repeat.disabledReason}`)
        else {
          await commandKey(ui, 'R', undefined, { shiftKey: true })
          await settle()
          const active = !!applyButton(ui)
          await commandKey(ui, 'Escape')
          await settle(60)
          set(
            'repeat',
            active && same(ui.doc(), repeatBase) ? 'pass' : 'fail',
            active ? undefined : 'Shift R did not reopen the command',
          )
        }
      } else {
        set('undoRedo', 'skip', 'nothing applied')
        set('repeat', 'skip', 'nothing applied')
      }
    }
  } else if (kind === 'document') {
    set('exactInput', 'skip', 'no parameters')
    set('apply', 'pass', 'commits on execution')
    lastJobs = [...new Set(commandJobs())]
    const applied = ui.doc()
    if (id === 'undo' || id === 'redo') {
      set('undoRedo', 'skip', 'the command is itself Undo/Redo; its effect is checked by every other row')
      set('repeat', 'skip', 'Repeat records parameterised commands only')
    } else {
      await ui.click('↶')
      const undone = same(ui.doc(), before)
      await ui.click('↷')
      const redone = same(ui.doc(), applied)
      set(
        'undoRedo',
        undone && redone ? 'pass' : 'fail',
        undone ? (redone ? 'one Undo step' : 'Redo did not restore') : 'one Undo did not restore the document',
      )
      set('repeat', 'skip', 'Repeat records parameterised commands only')
    }
  } else {
    for (const step of ['exactInput', 'apply', 'undoRedo', 'repeat']) set(step, 'skip', 'no document effect')
    if (!same(ui.doc(), before)) set('apply', 'fail', 'view command changed the document')
  }
  unmountAll()
  // C: shortcut, then selection change while the command is active.
  const key = solidShortcutKey(shortcut)
  if (key) {
    resetWorkers()
    ui = await mountFixture(fixture)
    await fixture.setup(ui)
    before = ui.doc()
    await commandKey(ui, key.key, undefined, { ctrlKey: key.ctrlKey, shiftKey: key.shiftKey })
    await settle()
    const reacted = !!applyButton(ui) || !same(ui.doc(), before) || kind === 'view'
    set(
      'shortcut',
      reacted ? 'pass' : 'fail',
      `${shortcut}${kind === 'view' ? ' (view effect, not observable in the document)' : reacted ? '' : ' had no effect'}`,
    )
    unmountAll()
  } else set('shortcut', 'skip', 'no shortcut assigned')
  if (kind === 'modal') {
    resetWorkers()
    ui = await mountFixture(fixture)
    await fixture.setup(ui)
    before = ui.doc()
    await ui.click(label)
    await settle(250)
    let error = ''
    try {
      await ui.click(fixture.other)
      await settle(250)
    } catch (e) {
      error = String(e).slice(0, 120)
    }
    const active = !!applyButton(ui),
      unchanged = same(ui.doc(), before)
    if (active) {
      await commandKey(ui, 'Escape')
      await settle(60)
    }
    const clean = same(ui.doc(), before) && !applyButton(ui)
    set(
      'selectionChange',
      !error && unchanged && clean ? 'pass' : 'fail',
      error ||
        `${active ? 'kept active' : 'cancelled'} after picking ${fixture.other}${unchanged ? '' : ', document changed'}${clean ? '' : ', Esc did not restore'}`,
    )
    unmountAll()
  } else set('selectionChange', 'skip', kind === 'document' ? 'commits immediately' : 'no document effect')
  // D: injected worker error for the command's own worker jobs.
  const failing = [...new Set(steps.apply?.status === 'pass' ? lastJobs : [])]
  if (failing.length && kind !== 'view') {
    resetWorkers()
    const crash = (job: { kind?: string } | undefined) =>
      failing.includes(job?.kind ?? '')
        ? Promise.reject(Object.assign(Error('internal crash detail'), { code: 'CAD_CRASH' }))
        : undefined
    previewWorkerRun.mockImplementation(crash)
    primitiveWorkerRun.mockImplementation(crash)
    measurementWorkerRun.mockImplementation(crash)
    ui = await mountFixture(fixture)
    await fixture.setup(ui)
    before = ui.doc()
    await ui.click(label)
    await settle(250)
    await fixture.panel?.(ui)
    const apply = applyButton(ui)
    if (apply && !apply.props.disabled) {
      await commandKey(ui, 'Enter')
      await settle()
    }
    // English keeps the kernel text as a secondary detail, so only the localized lead sentence is required.
    const page = ui.text(ui.all()[0]),
      unchanged = same(ui.doc(), before)
    const localized = page.includes('The calculation stopped unexpectedly')
    set(
      'workerError',
      localized && unchanged ? 'pass' : 'fail',
      `${failing.join(',')}${localized ? '' : ', no localized message'}${unchanged ? '' : ', document changed'}`,
    )
    unmountAll()
    resetWorkers()
  } else set('workerError', 'skip', kind === 'view' ? 'no document effect' : 'no command worker job observed')
  return { source: 'solid', id, label, kind, fixture: fixture.name, steps }
}
let lastJobs: string[] = []
// Viewer (registry) commands act on the viewport, section, panels and files of the Source workspace. The real
// dispatcher runs against recording handles, so each command must reach exactly the effect its category names.
async function viewerCommandEffects() {
  const { useCommandDispatch } = await import('../src/composables/useAppCommands')
  const log: string[] = []
  const recorder = (prefix: string, refs: Record<string, unknown>) =>
    new Proxy({} as Record<string, unknown>, {
      get: (_, key: string) =>
        key in refs ? refs[key] : (...args: unknown[]) => log.push(`${prefix}.${key}(${args.map(String).join(',')})`),
    })
  const watched = (name: string, value: unknown) => {
    const state = shallowRef(value)
    return {
      get value() {
        return state.value
      },
      set value(next: unknown) {
        log.push(`${name}=${String(next)}`)
        state.value = next
      },
    }
  }
  const paletteOpen = watched('paletteOpen', false),
    shortcutHelpOpen = watched('shortcutHelpOpen', false),
    dockOpen = watched('dockOpen', true),
    measureActive = shallowRef(false)
  const dispatch = useCommandDispatch({
    palette: {
      paletteCommands: shallowRef([]),
      recordCommandUsage: () => {},
      isCommandEnabled: () => true,
    } as never,
    paletteOpen: paletteOpen as never,
    shortcutHelpOpen: shortcutHelpOpen as never,
    blockingSurfaceOpen: () => false,
    mainTools: () => null,
    openFunctionReferenceFromCommand: () => log.push('panel.functionReference()'),
    openCommandPalette: () => log.push('panel.commandPalette()'),
    renderFull: () => log.push('file.render()'),
    toggleTheme: () => log.push('display.toggleTheme()'),
    dockOpen: dockOpen as never,
    toggleDockPair: () => log.push('panel.dockPair()'),
    measureActive,
    selectedMesh: shallowRef(0),
    meshVisibility: shallowRef([true]),
    viewport: recorder('viewport', { selectionMode: shallowRef('point') }) as never,
    section: recorder('section', {
      sectionEnabled: shallowRef(false),
      sectionFlip: shallowRef(false),
      scanPanelOpen: watched('section.scanPanelOpen', false),
    }) as never,
    files: recorder('file', {}) as never,
    openSkadisBox: () => log.push('panel.skadisBox()'),
    openEditorFind: (replace: boolean) => log.push(`editor.find(${replace})`),
  })
  return {
    run(id: string) {
      log.length = 0
      dispatch.executeCommand(id)
      return [...log]
    },
  }
}

it('C2 matrix: drives every palette command through palette, shortcut, input, preview, Apply, Esc, Undo/Redo, repeat, selection change and worker error', async () => {
  const { COMMAND_REGISTRY, resolveKeyboardCommand } = await import('../src/app/commandRegistry')
  const CommandPalette = (await import('../src/components/CommandPalette.svt')).default
  const { mkdirSync, writeFileSync } = await import('node:fs')
  const rows: MatrixRow[] = []
  // Enumerate the Solid inventory and find the first fixture that enables each command.
  const fixtureFor = new Map<string, MatrixFixture>(),
    labels = new Map<string, { label: string; reason?: string }>()
  for (const fixture of MATRIX_FIXTURES) {
    resetWorkers()
    const ui = await mountFixture(fixture)
    await fixture.setup(ui)
    for (const c of ui.commands()) {
      if (!labels.has(c.id)) labels.set(c.id, { label: c.label, reason: c.disabledReason })
      if (
        c.enabled !== false &&
        (!fixtureFor.has(c.id) || MATRIX_PREFERRED_FIXTURE[c.id] === fixture.name) &&
        (!MATRIX_PREFERRED_FIXTURE[c.id] || fixtureFor.get(c.id)?.name !== MATRIX_PREFERRED_FIXTURE[c.id])
      )
        fixtureFor.set(c.id, fixture)
    }
    unmountAll()
  }
  // Downloads and file handoff leave the modeler; Repeat is its own matrix step.
  const external = new Set([
    'bake',
    'to-mesh',
    'download-svg',
    'download-blender',
    'download-json',
    'download-scad',
    'repeat',
  ])
  for (const [id, { label, reason }] of labels) {
    const fixture = fixtureFor.get(id)
    if (!fixture || external.has(id)) {
      const note = !fixture
        ? `no matrix fixture enables it: ${reason}`
        : id === 'repeat'
          ? 'meta command, covered by the repeat step'
          : 'file handoff, covered by dedicated export tests'
      rows.push({
        source: 'solid',
        id,
        label,
        kind: 'skipped',
        fixture: '-',
        steps: Object.fromEntries(MATRIX_STEPS.map(step => [step, { status: 'skip' as const, note }])),
      })
      continue
    }
    try {
      rows.push(await runSolidRow(id, fixture))
    } catch (error) {
      rows.push({
        source: 'solid',
        id,
        label,
        kind: 'error',
        fixture: fixture.name,
        steps: Object.fromEntries(
          MATRIX_STEPS.map(step => [
            step,
            {
              status: 'fail' as const,
              note: String((error as Error).stack ?? error)
                .split('\n')
                .slice(0, 3)
                .join(' ')
                .slice(0, 240),
            },
          ]),
        ),
      })
      unmountAll()
    }
  }
  // Registry commands: palette rendering, keyboard routing and the viewer effect the dispatcher reaches.
  const viewer = await viewerCommandEffects()
  for (const definition of COMMAND_REGISTRY) {
    const steps: Record<string, MatrixCell> = {}
    if (definition.palette) {
      const executed: string[] = [],
        root = new Node('root')
      const app = renderer.createApp({
        setup: () => () =>
          h(CommandPalette, {
            open: true,
            commands: [{ id: definition.id, label: definition.labelKey }],
            onExecute: (id: string) => executed.push(id),
            onClose: () => {},
          }),
      })
      app.mount(root)
      await nextTick()
      const all = (n: Node): Node[] => [n, ...n.children.flatMap(all)]
      all(root)
        .find(n => n.props.role === 'option')
        ?.props.onClick()
      app.unmount()
      steps.palette =
        executed[0] === definition.id ? { status: 'pass' } : { status: 'fail', note: 'option did not execute' }
    } else steps.palette = { status: 'skip', note: 'keyboard-only command' }
    const bindings =
      (
        definition as {
          bindings?: readonly {
            key?: string
            code?: string
            primary?: boolean
            ctrl?: boolean
            meta?: boolean
            alt?: boolean
            shift?: boolean
            scope: 'global' | 'editor' | 'viewport'
          }[]
        }
      ).bindings ?? []
    if (bindings.length) {
      const misses = bindings.filter(
        b =>
          resolveKeyboardCommand(
            {
              key: b.key ?? '',
              code: b.code,
              ctrlKey: !!(b.primary || b.ctrl),
              metaKey: !!b.meta,
              altKey: !!b.alt,
              shiftKey: !!b.shift,
              target: null,
            },
            b.scope,
            { isEnabled: id => id === definition.id || !['cancel-measure'].includes(id) },
          ) !== definition.id,
      )
      steps.shortcut = misses.length
        ? { status: 'fail', note: `unresolved: ${misses.map(b => b.key ?? b.code).join(', ')}` }
        : { status: 'pass', note: `${bindings.length} binding(s)` }
    } else steps.shortcut = { status: 'skip', note: 'no shortcut assigned' }
    const effects = viewer.run(definition.id).filter(effect => effect !== 'paletteOpen=false')
    steps.apply = effects.length
      ? { status: 'pass', note: `effect ${effects.join('; ')}` }
      : { status: 'fail', note: 'the dispatcher reached no viewer effect' }
    for (const step of MATRIX_STEPS)
      if (!steps[step])
        steps[step] = { status: 'skip', note: 'viewer command: view or file state, no Solid document or preview' }
    rows.push({
      source: 'registry',
      id: definition.id,
      label: definition.labelKey,
      kind: 'viewer',
      fixture: '-',
      steps,
    })
  }
  const counts = Object.fromEntries(MATRIX_STEPS.map(step => [step, { pass: 0, skip: 0, fail: 0 }]))
  for (const row of rows) for (const step of MATRIX_STEPS) counts[step][row.steps[step].status]++
  const failures = rows.flatMap(row =>
    MATRIX_STEPS.filter(step => row.steps[step].status === 'fail').map(step => `${row.id}:${step}`),
  )
  mkdirSync('tmp', { recursive: true })
  writeFileSync(
    'tmp/command-matrix.json',
    JSON.stringify({ generated: new Date().toISOString(), steps: MATRIX_STEPS, counts, failures, rows }, null, 1),
  )
  const mark = { pass: 'pass', skip: 'skip', fail: 'FAIL' }
  writeFileSync(
    'tmp/command-matrix.md',
    [
      `| source | command | kind | fixture | ${MATRIX_STEPS.join(' | ')} |`,
      `|${'---|'.repeat(MATRIX_STEPS.length + 4)}`,
      ...rows.map(
        row =>
          `| ${row.source} | ${row.id} | ${row.kind} | ${row.fixture} | ${MATRIX_STEPS.map(step => mark[row.steps[step].status]).join(' | ')} |`,
      ),
      '',
      ...rows.flatMap(row =>
        MATRIX_STEPS.filter(step => row.steps[step].status !== 'pass' && row.steps[step].note).map(
          step => `- ${row.id} ${step}: ${row.steps[step].status}: ${row.steps[step].note}`,
        ),
      ),
    ].join('\n') + '\n',
  )
  expect(rows.filter(row => row.source === 'solid').length).toBeGreaterThan(80)
  expect(failures.filter(failure => !MATRIX_KNOWN_FAILURES.has(failure))).toEqual([])
}, 1800000)

it.each([
  ['nurbs-rebuild', 'straight cubic NURBS curve'],
  ['nurbs-reduce', 'straight cubic NURBS curve'],
  ['nurbs-surface-rebuild', 'planar biquadratic NURBS surface'],
  ['nurbs-surface-reduce', 'planar biquadratic NURBS surface'],
  ['nurbs-offset', 'NURBS curve'],
  ['nurbs-runout', 'runout source, planar end and spatial curve'],
  ['profile-intersection', 'overlapping closed profiles'],
  ['profile-prepare', 'open profile chain'],
  ['loft', 'two polygon sections'],
  ['brep-difference', 'two B-rep bodies'],
  ['brep-xor', 'two B-rep bodies'],
])(
  'C2 apply fixture: %s applies on %s with one Undo step',
  async (id, name) => {
    const row = await runSolidRow(
      id,
      MATRIX_FIXTURES.find(fixture => fixture.name === name)!,
    )
    expect(row.steps.apply, JSON.stringify(row.steps)).toMatchObject({ status: 'pass' })
    expect(row.steps.undoRedo).toEqual({ status: 'pass', note: 'one Undo step' })
    expect(row.steps.workerError.status).toBe('pass')
  },
  120000,
)

it('N4 Full Round: the palette command applies on a B-rep body with one app Undo step and a localized worker error', async () => {
  const row = await runSolidRow(
    'full-round',
    MATRIX_FIXTURES.find(fixture => fixture.name === 'B-rep body')!,
  )
  expect(row.kind).toBe('modal')
  expect(row.steps.apply, JSON.stringify(row.steps)).toMatchObject({ status: 'pass' })
  expect(row.steps.undoRedo).toEqual({ status: 'pass', note: 'one Undo step' })
  expect(row.steps.escape.status).toBe('pass')
  expect(row.steps.workerError).toMatchObject({ status: 'pass', note: 'fullRound' })
}, 180000)

it.each(['en', 'ru'])(
  'N4 Full Round: %s panel keeps the native history in the document and app Undo restores the B-rep',
  async locale => {
    resetWorkers()
    const ui = await mount({ locale })
    await ui.click(locale === 'ru' ? 'Куб' : 'Box')
    await settle()
    const before = ui.doc(),
      id = before.bodies.at(-1).id
    expect(before.bodies.at(-1).brep).toBeTruthy()
    const command = ui.commands().find(c => c.id === 'full-round')!
    expect(command.label).toBe(locale === 'ru' ? 'Полное скругление' : 'Full Round')
    expect(command.enabled).not.toBe(false)
    await ui.click(command.label)
    await settle(250)
    expect(ui.text(ui.all()[0])).toContain(locale === 'ru' ? 'Сегменты отображения' : 'Display segments')
    expect((await awaitApply(ui)).enabled).toBe(true)
    await commandKey(ui, 'Enter')
    await settle()
    const body = ui.doc().bodies.find((b: { id: string }) => b.id === id)
    expect(body.brep).toBeUndefined()
    expect(body.exactFullRound.history.format).toBe('exact-full-round-history/1')
    expect(body.exactFullRound.segments).toBe(4)
    // Saved form: the history survives the document round trip.
    expect(parseDirectDocument(stringifyMeshJson(ui.doc())).bodies.find(b => b.id === id)!.exactFullRound).toEqual(
      body.exactFullRound,
    )
    // Even a one-revision body can be edited. Undo and redo themselves
    // stay unavailable until there is another native revision.
    const edit = ui.commands().find(c => c.id === 'full-round')!
    expect(edit.enabled).not.toBe(false)
    await ui.click(edit.label)
    await settle()
    const text = ui.text(ui.all()[0])
    expect(text).toContain(locale === 'ru' ? 'Изменить грани' : 'Reselect faces')
    expect(text).toContain(locale === 'ru' ? 'Изменить источник' : 'Rebase source')
    await ui.click(locale === 'ru' ? 'Изменить источник' : 'Rebase source')
    await settle()
    expect(ui.text(ui.all()[0])).toContain(locale === 'ru' ? 'Масштаб высоты по Z' : 'Height scale along Z')
    await commandKey(ui, 'Escape')
    expect(ui.doc().bodies.find((b: { id: string }) => b.id === id).exactFullRound).toEqual(body.exactFullRound)
    await ui.click('↶')
    expect(ui.doc().bodies.find((b: { id: string }) => b.id === id).brep).toBeTruthy()
    expect(ui.doc().bodies.find((b: { id: string }) => b.id === id).exactFullRound).toBeUndefined()
    await ui.click('↷')
    expect(ui.doc().bodies.find((b: { id: string }) => b.id === id).exactFullRound).toEqual(body.exactFullRound)
    unmountAll()
  },
  120000,
)

it('C2 viewer commands: camera, display, panel and file commands reach their viewer effect', async () => {
  const { COMMAND_REGISTRY } = await import('../src/app/commandRegistry')
  const viewer = await viewerCommandEffects()
  const effect = (id: string) => viewer.run(id).filter(entry => entry !== 'paletteOpen=false')
  // Camera
  expect(effect('top')).toEqual(['viewport.setStandardView(top)'])
  expect(effect('iso')).toEqual(['viewport.setStandardView(iso)'])
  expect(effect('fit')).toEqual(['viewport.fitView()'])
  expect(effect('reset')).toEqual(['viewport.resetView()'])
  expect(effect('previous-view')).toEqual(['viewport.previousView()'])
  expect(effect('projection')).toEqual(['viewport.toggleProjection()'])
  // Display
  expect(effect('xray')).toEqual(['viewport.setDisplayMode(xray)'])
  expect(effect('shading-pbr')).toEqual(['viewport.setShadingModel(pbr)'])
  expect(effect('render-theme-light')).toEqual(['viewport.setRenderTheme(light)'])
  expect(effect('grid')).toEqual(['viewport.toggleGrid()'])
  expect(effect('cycle-selection-mode')).toEqual(['viewport.setSelectionMode(edge)'])
  expect(effect('hide-selected')).toEqual(['viewport.setSceneMeshVisibility(0,false)'])
  expect(effect('section')).toEqual(['section.scanPanelOpen=true', 'section.setSectionEnabled(true)'])
  expect(effect('sidebar')).toEqual(['dockOpen=false'])
  expect(effect('dock-pair')).toEqual(['panel.dockPair()'])
  // Files
  expect(effect('open')).toEqual(['file.triggerOpen()'])
  expect(effect('save')).toEqual(['file.saveSource()'])
  expect(effect('export-stl')).toEqual(['file.exportStl()'])
  expect(effect('export-obj')).toEqual(['file.exportObj()'])
  expect(effect('export-glb')).toEqual(['file.exportGlb()'])
  expect(effect('convert-mesh')).toEqual(['file.triggerConvert()'])
  expect(effect('share')).toEqual(['file.shareSource()'])
  // Every registry command reaches some effect; none is a silent no-op.
  expect(COMMAND_REGISTRY.filter(definition => !effect(definition.id).length).map(d => d.id)).toEqual([])
})

async function mountP10(component: unknown, props: Record<string, unknown>) {
  const root = new Node('root')
  const app = renderer.createApp({ setup: () => () => h(component as never, props) })
  app.mount(root)
  mounts.push(() => app.unmount())
  await nextTick()
  const all = (n: Node): Node[] => [n, ...n.children.flatMap(all)]
  const textOf = (n: Node): string => n.text + n.children.map(textOf).join('')
  return { root, all: () => all(root), textOf }
}

it('P10 ViewCube: edge and corner hotspots orient the recording renderer by click and keyboard', async () => {
  const ViewCube = (await import('../src/components/ViewCube.svt')).default
  const { RecordingRenderer } = await import('../src/render/recordingRenderer')
  const { VIEW_CUBE_TARGETS, viewCubeTargetActive } = await import('../src/render/viewportModel')
  const renderer3d = new RecordingRenderer()
  const oriented: string[] = []
  const ui = await mountP10(ViewCube, {
    activeView: 'iso',
    onOrient: (target: { id: string; yaw: number; pitch: number }) => {
      oriented.push(target.id)
      renderer3d.setOrbitAngles(target.yaw, target.pitch)
    },
  })
  const hotspots = ui.all().filter(n => n.props['data-view-cube-target'])
  expect(hotspots.filter(n => n.props['data-view-cube-kind'] === 'edge')).toHaveLength(9)
  expect(hotspots.filter(n => n.props['data-view-cube-kind'] === 'corner')).toHaveLength(6)
  for (const hotspot of hotspots) {
    expect(hotspot.props.role).toBe('button')
    expect(hotspot.props.tabindex).toBe('0')
    expect(hotspot.props['aria-label']).toMatch(/ \/ (Ребро|Угол): /)
  }
  const edge = hotspots.find(n => n.props['data-view-cube-target'] === 'top-back')!
  edge.props.onClick()
  let camera = renderer3d.getCameraState()
  expect(
    viewCubeTargetActive(
      VIEW_CUBE_TARGETS.find(t => t.id === 'top-back')!,
      camera.yaw,
      camera.pitch,
    ),
  ).toBe(true)
  const corner = hotspots.find(n => n.props['data-view-cube-target'] === 'bottom-front-left')!
  for (const handler of [corner.props.onKeydown].flat())
    handler({ key: 'Enter', preventDefault() {}, stopPropagation() {} })
  camera = renderer3d.getCameraState()
  expect(oriented).toEqual(['top-back', 'bottom-front-left'])
  expect(camera.pitch).toBeLessThan(0)
  expect(renderer3d.callCounts.get('setOrbitAngles')).toBe(2)
})

it('P10 ViewCube: the hotspot matching the camera is pressed', async () => {
  const ViewCube = (await import('../src/components/ViewCube.svt')).default
  const { VIEW_CUBE_TARGETS } = await import('../src/render/viewportModel')
  const target = VIEW_CUBE_TARGETS.find(t => t.id === 'front-right')!
  const ui = await mountP10(ViewCube, { activeView: 'custom', yaw: target.yaw, pitch: target.pitch })
  const pressed = ui.all().filter(n => n.props['aria-pressed'] === true)
  expect(pressed.map(n => n.props['data-view-cube-target'])).toEqual(['front-right'])
})

it('P10 ViewCube: every edge and corner is one or two presses away', async () => {
  const ViewCube = (await import('../src/components/ViewCube.svt')).default
  const { VIEW_CUBE_TARGETS, viewCubeOpposite } = await import('../src/render/viewportModel')
  const reached = new Set<string>()
  const press = async (view: string, from: (typeof VIEW_CUBE_TARGETS)[number]) => {
    const ui = await mountP10(ViewCube, {
      activeView: view,
      yaw: from.yaw,
      pitch: from.pitch,
      onOrient: (target: { id: string }) => reached.add(target.id),
    })
    for (const button of ui.all().filter(n => n.props['aria-pressed'] === true)) button.props.onClick()
    return ui
  }
  for (const target of VIEW_CUBE_TARGETS.filter(t => t.kind !== 'face')) {
    const ui = await press(target.id === 'top-front-right' ? 'iso' : 'custom', target)
    const pressed = ui.all().filter(n => n.props['aria-pressed'] === true)
    expect(pressed).toHaveLength(1)
    // The middle button shows ISO and takes over the corners behind the cube.
    const name = String(pressed[0]!.props['aria-label']).replace(/^ISO · /, '')
    if (target.id !== 'top-front-right') expect(name).toBe(target.label)
    expect(reached.has(viewCubeOpposite(target).id) || target.id === 'bottom-back-left', target.id).toBe(true)
  }
  for (const id of ['back-left', 'bottom-back', 'bottom-left', 'bottom-back-left']) expect(reached).toContain(id)
})

it.each(['en', 'ru'] as const)('P10 Inspect panel shows the selected body properties in %s', async locale => {
  const InspectPanel = (await import('../src/components/InspectPanel.svt')).default
  const ui = await mountP10(InspectPanel, {
    locale,
    selection: {
      meshId: 0,
      meshName: 'Body 1',
      triangleCount: 12,
      vertexCount: 8,
      edgeCount: 18,
      faceCount: 6,
      closed: true,
      surfaceArea: 52,
      volume: 24,
      centroid: [1, 1.5, -0.0001],
      bounds: { min: [0, 0, 0], max: [2, 3, 4] },
    },
  })
  const row = (name: string) => ui.textOf(ui.all().find(n => n.props['data-inspect-property'] === name)!)
  const labels =
    locale === 'ru'
      ? {
          vertices: 'Вершины',
          edges: 'Рёбра',
          faces: 'Грани',
          closure: 'Замкнутое тело',
          area: 'Площадь',
          volume: 'Объём',
          centroid: 'Центр масс',
        }
      : {
          vertices: 'Vertices',
          edges: 'Edges',
          faces: 'Faces',
          closure: 'Closed solid',
          area: 'Surface',
          volume: 'Volume',
          centroid: 'Centroid',
        }
  expect(row('vertices')).toContain(labels.vertices)
  expect(row('vertices')).toContain('8')
  expect(row('edges')).toContain(labels.edges)
  expect(row('edges')).toContain('18')
  expect(row('faces')).toContain(labels.faces)
  expect(row('faces')).toContain('6')
  expect(row('closure')).toContain(labels.closure)
  expect(row('area')).toContain(labels.area)
  expect(row('area')).toContain('52')
  expect(row('volume')).toContain(labels.volume)
  expect(row('volume')).toContain('24')
  expect(row('centroid')).toContain(labels.centroid)
  // A coordinate that rounds to nothing has no sign.
  expect(row('centroid')).toMatch(/1[.,]5\s+·\s+0$/)
  expect(ui.textOf(ui.root)).toContain(locale === 'ru' ? 'Границы' : 'Bounds')
})

it('P10 Inspect panel marks an open surface and omits volume', async () => {
  const InspectPanel = (await import('../src/components/InspectPanel.svt')).default
  const ui = await mountP10(InspectPanel, {
    locale: 'en',
    selection: { meshId: 0, meshName: 'Body 1', closed: false, surfaceArea: 5, vertexCount: 8 },
  })
  expect(ui.all().some(n => n.props['data-inspect-property'] === 'volume')).toBe(false)
  expect(ui.textOf(ui.all().find(n => n.props['data-inspect-property'] === 'closure')!)).toContain('Open surface')
})

it('P10 GLB export: the palette command downloads a valid binary glTF of visible bodies only', async () => {
  const { useWorkspaceFileActions } = await import('../src/composables/useWorkspaceFileActions')
  const { validateGlb } = await import('../src/exchange/glbExport')
  const { computed, ref, shallowRef } = await import('svet')
  const quad = (z: number, color: [number, number, number, number]) => ({
    vertices: new Float32Array([0, 0, z, 0, 0, 1, 1, 0, z, 0, 0, 1, 0, 1, z, 0, 0, 1]),
    indices: new Uint32Array([0, 1, 2]),
    transform: new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
    color,
  })
  const meshes = [quad(0, [1, 0, 0, 1]), quad(1, [0, 1, 0, 1])] as never[]
  const blobs: Array<{ blob: Blob; name: string }> = []
  vi.stubGlobal(
    'URL',
    Object.assign(class extends URL {}, {
      createObjectURL: (blob: Blob) => {
        blobs.push({ blob, name: '' })
        return 'blob:x'
      },
      revokeObjectURL: () => {},
    }),
  )
  vi.stubGlobal('document', {
    createElement: () => {
      const link = { href: '', download: '', click: () => (blobs[blobs.length - 1]!.name = link.download) }
      return link
    },
  })
  const actions = useWorkspaceFileActions({
    code: ref('cube(1);'),
    fileName: ref('part.scad'),
    error: ref(''),
    canExport: computed(() => true),
    sceneMeshes: computed(() => meshes),
    visibleMeshes: () => [meshes[1]!],
    buildCounters: shallowRef({ builds: 0, superseded: 0, workerStarts: 0, hardRestarts: 0 }),
    performanceSamples: shallowRef([]),
    markFitNextRender: () => {},
    showNotice: () => {},
    translate: key => key,
  })
  await actions.exportGlb()
  expect(blobs).toHaveLength(1)
  expect(blobs[0]!.name).toBe('part.glb')
  expect(blobs[0]!.blob.type).toBe('model/gltf-binary')
  const result = validateGlb(new Uint8Array(await blobs[0]!.blob.arrayBuffer()))
  expect(result.errors).toEqual([])
  expect(result.json!.meshes).toHaveLength(1)
  expect(result.json!.materials[0].pbrMetallicRoughness.baseColorFactor).toEqual([0, 1, 0, 1])
})

it.each([
  ['en', 'Sphere', 'The calculation stopped unexpectedly (CAD_CRASH). The model is unchanged.'],
  ['ru', 'Сфера', 'Вычисление прервано из-за сбоя (CAD_CRASH). Модель не изменена.'],
])('localizes a primitive worker crash in %s and keeps the document', async (locale, name, message) => {
  primitiveWorkerRun.mockImplementation(() =>
    Promise.reject(Object.assign(Error('internal crash detail'), { code: 'CAD_CRASH' })),
  )
  const ui = await mount({ locale }),
    before = ui.doc()
  await ui.click(name)
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain(message)
  if (locale === 'ru') expect(ui.text(ui.all()[0])).not.toContain('internal crash detail')
})

// Tab order: native focusables in document order, minus tabindex=-1, disabled and hidden-by-ancestor nodes.
function tabStops(ui: MatrixUi, root: Node) {
  const focusable = (n: Node) =>
    !n.props.disabled &&
    n.props.tabindex !== -1 &&
    n.props.tabindex !== '-1' &&
    (['button', 'select', 'textarea', 'summary'].includes(n.tag) ||
      (n.tag === 'input' && n.props.type !== 'hidden') ||
      (n.tag === 'a' && n.props.href !== undefined) ||
      n.props.tabindex === 0 ||
      n.props.tabindex === '0')
  const hidden = (n: Node | null): boolean =>
    !!n &&
    ((n.props.inert !== undefined && n.props.inert !== false) ||
      n.props['aria-hidden'] === true ||
      n.props['aria-hidden'] === 'true' ||
      hidden(n.parent))
  return ui
    .all(root)
    .filter(n => focusable(n) && !hidden(n))
    .map(n => `${n.tag}:${n.props['aria-label'] ?? ui.text(n).trim().slice(0, 40)}`)
}
it('C2 tab order: one stop for the extrusion result mode, arrows switch it, and the palette keeps a single stop', async () => {
  const ui = await mount()
  await ui.click('Profile')
  await ui.click('Extrude')
  await settle(250)
  const card = () => applyButton(ui)!.parent!.parent!
  // Before C2 the three result-mode buttons were three stops (9 in total for this panel).
  expect(tabStops(ui, card())).toEqual([
    'button:New',
    'input:',
    'input:',
    'input:Height, mm',
    tabStops(ui, card())[4]!,
    tabStops(ui, card())[5]!,
    'button:Pick face in viewport',
    tabStops(ui, card())[7]!,
    'input:Plane offset, mm',
    'button:Apply · Enter',
    'button:Cancel · Esc',
  ])
  expect(
    tabStops(ui, card())
      .slice(4, 6)
      .map(s => s.split(':')[0]),
  ).toEqual(['select', 'select'])
  const group = ui.all(card()).find(n => n.props.role === 'radiogroup')!
  expect(group.props['aria-label']).toBe('Result mode')
  const key = async (name: string) => {
    const prevented = vi.fn()
    group.props.onKeydown({ key: name, currentTarget: group, preventDefault: prevented, stopPropagation() {} })
    await flushClearance()
    return prevented
  }
  expect(await key('ArrowRight')).toHaveBeenCalled()
  expect(ui.button('Add').props['aria-checked']).toBe(true)
  expect(tabStops(ui, card())[0]).toBe('button:Add')
  await key('ArrowRight')
  await key('ArrowRight')
  expect(ui.button('Intersect').props['aria-checked']).toBe(true)
  await key('ArrowRight')
  expect(ui.button('New').props['aria-checked']).toBe(true)
  await key('ArrowLeft')
  expect(ui.button('Intersect').props['aria-checked']).toBe(true)
  expect(ui.button('New').props.tabindex).toBe(-1)
  expect(await key('Tab')).not.toHaveBeenCalled()
  const before = ui.doc()
  await commandKey(ui, 'Escape')
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'k', undefined, { ctrlKey: true })
  await nextTick()
  const dialog = ui.all().find(n => n.props.role === 'dialog' && String(n.props.class).includes('palette'))!
  expect(tabStops(ui, dialog)).toEqual(['input:Search commands / Поиск команд'])
})

it('C2 tab order: sketch tools and gizmo modes take one Tab stop each and arrows move between them', async () => {
  const ui = await mount()
  const stops = tabStops(ui, ui.all()[0])
  const sketchTools = ['Select · V', 'Rectangle · R', 'Circle · C', 'Arc', 'Slot', 'Trim', 'Polyline · L'],
    gizmo = ['Gizmo: move', 'Gizmo: rotate', 'Gizmo: scale']
  const row = (names: string[]) =>
    ui
      .all()
      .filter(n => n.tag === 'button' && n.props['data-roving'] !== undefined && names.includes(n.props['aria-label']))
  expect(row(sketchTools)).toHaveLength(7)
  expect(row(gizmo)).toHaveLength(3)
  expect(
    row(sketchTools)
      .filter(n => n.props.tabindex === 0)
      .map(n => n.props['aria-label']),
  ).toEqual(['Select · V'])
  expect(
    row(gizmo)
      .filter(n => n.props.tabindex === 0)
      .map(n => n.props['aria-label']),
  ).toEqual(['Gizmo: move'])
  const key = async (name: string, keyName: string) => {
    const node = row([...sketchTools, ...gizmo]).find(n => n.props['aria-label'] === name)!,
      prevented = vi.fn()
    node.props.onKeydown({ key: keyName, currentTarget: node, preventDefault: prevented, stopPropagation() {} })
    await flushClearance()
    return prevented
  }
  expect(await key('Select · V', 'ArrowRight')).toHaveBeenCalled()
  const at = (name: string) => row([...sketchTools, ...gizmo]).find(n => n.props['aria-label'] === name)!
  expect(at('Rectangle · R').props.tabindex).toBe(0)
  expect(at('Select · V').props.tabindex).toBe(-1)
  expect(at('Select · V').props['aria-pressed']).toBe(true)
  await key('Rectangle · R', 'ArrowLeft')
  await key('Select · V', 'ArrowLeft')
  expect(at('Polyline · L').props.tabindex).toBe(0)
  expect(await key('Polyline · L', 'Tab')).not.toHaveBeenCalled()
  await key('Gizmo: move', 'ArrowRight')
  expect(at('Gizmo: rotate').props['aria-pressed']).toBe(true)
  expect(at('Gizmo: rotate').props.tabindex).toBe(0)
  // Before the roving stops the workspace exposed 8 more stops (7 sketch tools and 3 gizmo modes as separate stops).
  expect(tabStops(ui, ui.all()[0]).length).toBe(stops.length)
})

it('C2 tab order: pick modes and scene rows take one Tab stop each; arrows reach the other buttons', async () => {
  const ui = await mount()
  const stops = () => tabStops(ui, ui.all()[0])
  const modes = ['Bodies', 'Faces', 'Vertices', 'Edges']
  expect(stops().filter(stop => modes.some(mode => stop === 'button:' + mode))).toEqual(['button:Bodies'])
  const mode = (name: string) =>
    ui.all().find(n => n.tag === 'button' && n.props['data-roving'] !== undefined && n.props['aria-label'] === name)!
  const prevented = vi.fn()
  mode('Bodies').props.onKeydown({
    key: 'ArrowRight',
    currentTarget: mode('Bodies'),
    preventDefault: prevented,
    stopPropagation() {},
  })
  await flushClearance()
  expect(prevented).toHaveBeenCalled()
  expect(mode('Faces').props['aria-pressed']).toBe(true)
  expect(mode('Faces').props.tabindex).toBe(0)
  expect(mode('Bodies').props.tabindex).toBe(-1)
  // Scene rows: the object name is the stop; isolate/hide/lock leave the Tab order and stay reachable by arrows.
  expect(stops().filter(stop => /^button:(Hide|Lock): /.test(stop))).toEqual([])
  expect(stops()).toContain('button:Cube')
  const row = ui.all().find(n => n.tag === 'li' && ui.all(n).some(c => c.props['aria-label'] === 'Hide: Cube'))!
  const buttons = ui.all(row).filter(n => n.tag === 'button' && !n.props.disabled)
  expect(buttons.map(n => n.props['aria-label'])).toEqual(['Cube', 'Hide: Cube', 'Lock: Cube'])
  // The handler queries the row's enabled buttons and moves focus from the event target.
  const elements = buttons.map(() => ({ focus: vi.fn() })),
    focus = elements.map(element => element.focus)
  const arrow = (key: string, from: number) => {
    const event = {
      key,
      currentTarget: { querySelectorAll: () => elements },
      target: elements[from],
      preventDefault: vi.fn(),
    }
    row.props.onKeydown(event)
    return event.preventDefault
  }
  expect(arrow('ArrowRight', 0)).toHaveBeenCalled()
  expect(focus[1]).toHaveBeenCalled()
  arrow('ArrowLeft', 0)
  expect(focus[2]).toHaveBeenCalled()
  expect(arrow('ArrowDown', 0)).not.toHaveBeenCalled()
  // A locked object cannot be picked by name, so its visibility toggle keeps the row's single stop.
  await ui.click('Lock: Cube')
  const locked = stops()
  expect(locked).not.toContain('button:Cube')
  expect(locked).toContain('button:Hide: Cube')
  expect(locked.filter(stop => stop.startsWith('button:Unlock: '))).toEqual([])
})

it('C2 context switch: active group, model and panel changes during a command keep the document and history consistent', async () => {
  // Group: switching the active group while Extrude is open retargets the result without touching the document.
  let ui = await mount()
  await ui.click('New empty group')
  await settle()
  const groupSelect = () => ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Active group')!
  groupSelect().props['onUpdate:modelValue']('')
  await settle()
  await ui.click('Profile')
  await ui.click('Extrude')
  await settle(250)
  let before = ui.doc()
  groupSelect().props['onUpdate:modelValue']('Group 1')
  await settle(250)
  expect(ui.doc()).toEqual(before)
  expect(applyButton(ui)).toBeTruthy()
  expect((await awaitApply(ui)).enabled).toBe(true)
  await commandKey(ui, 'Enter')
  await settle()
  const added = ui.doc().bodies.filter(body => !before.bodies.some(old => old.id === body.id))
  expect(added).toHaveLength(1)
  expect(added[0].group).toBe('Group 1')
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  unmountAll()
  // Model: a new seed document replaces the model, cancels the command and stays one Undo step.
  ui = await mount()
  await ui.click('Profile')
  await ui.click('Extrude')
  await settle(250)
  before = ui.doc()
  await ui.setProps({ seedDocument: cylinderSeed() })
  await settle(250)
  expect(applyButton(ui)).toBeUndefined()
  expect(ui.doc().bodies.map(body => body.id)).toEqual(['imported-cylinder'])
  await commandKey(ui, 'Enter')
  await settle()
  expect(ui.doc().bodies.map(body => body.id)).toEqual(['imported-cylinder'])
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  unmountAll()
  // Panel: closing and reopening the workspace during a command leaves no active command and no edit.
  ui = await mount()
  await ui.click('Profile')
  await ui.click('Extrude')
  await settle(250)
  before = ui.doc()
  await ui.setProps({ open: false })
  await settle()
  await ui.setProps({ open: true })
  await settle(250)
  expect(applyButton(ui)).toBeUndefined()
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'Enter')
  await settle()
  expect(ui.doc()).toEqual(before)
}, 60_000)

it('evaluates unit expressions in the CV panel and flags invalid input with a localized message', async () => {
  const requests: Array<{ options: { point: number[] } }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'pointEdit' ? new Promise(() => requests.push(job)) : undefined,
  )
  const ui = await mount()
  await ui.click('+ NURBS surface')
  const field = () => ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'CV X')!
  field().props['onUpdate:modelValue']('10mm+1in')
  await flushClearance()
  await ui.click('Apply CV')
  await flushClearance()
  expect(requests[0].options.point[0]).toBeCloseTo(35.4, 9)
  field().props['onUpdate:modelValue']('2*x')
  await flushClearance()
  expect(field().props['aria-invalid']).toBe(false)
  field().props['onUpdate:modelValue']('5 deg')
  await flushClearance()
  expect(field().props['aria-invalid']).toBe(true)
  expect(ui.all().some(n => n.props.role === 'alert' && ui.text(n).includes('Allowed units'))).toBe(true)
  await ui.click('Apply CV')
  expect(requests).toHaveLength(1)
})
it('accepts unit expressions in the grid cell field and rejects invalid ones', async () => {
  const ui = await mount(),
    settings = useModelingGrid()
  ui.all()
    .find(n => n.tag === 'select' && n.props['aria-label'] === 'Cell units')!
    .props.onChange({ target: { value: 'mm' } })
  await nextTick()
  const size = () => ui.all().find(n => n.tag === 'input' && n.props['aria-label'] === 'Cell size')!
  size().props.onChange({ target: { value: '1in+4.6mm' } })
  await nextTick()
  expect(settings.step.value).toBeCloseTo(30, 9)
  size().props.onChange({ target: { value: 'abc' } })
  await nextTick()
  expect(size().props['aria-invalid']).toBe('true')
  expect(ui.all().some(n => n.props.role === 'alert' && ui.text(n) === 'Enter a number or expression')).toBe(true)
  expect(settings.step.value).toBeCloseTo(30, 9)
})
it('nests isolation levels, steps out one level with Escape and migrates a flat saved list', async () => {
  const ui = await mount()
  await ui.click('Box')
  const boxBody = ui.doc().bodies.at(-1)!,
    box = boxBody.id,
    cube = ui.doc().bodies.find(b => b.name === 'Cube')!.id
  await ui.click('Cube')
  await ui.click(boxBody.name, true)
  await ui.click('Isolate bodies')
  await ui.click('Cube')
  await ui.click('Isolate within')
  expect(ui.text(ui.all()[0])).toContain('Isolation level: 2')
  expect(ui.all(ui.svg()).some(n => n.props['data-body'] === box)).toBe(false)
  await commandKey(ui, 'Escape')
  expect(ui.all(ui.svg()).some(n => n.props['data-body'] === box)).toBe(true)
  expect(ui.button('Exit isolation').props['aria-pressed']).toBe(true)
  await commandKey(ui, 'Escape')
  expect(ui.button('Isolate bodies').props['aria-pressed']).toBe(false)
  const restored = await mount({}, ui.serialized(), {
    ...ui.preferences,
    'scad-solid-workspace-v1': JSON.stringify({ version: 1, hidden: [], locked: [], isolated: [cube] }),
  })
  expect(restored.button('Exit isolation').props['aria-pressed']).toBe(true)
  expect(restored.all(restored.svg()).some(n => n.props['data-body'] === box)).toBe(false)
})
it('lists overlapping objects on right-click with names and selection cues, and selects the chosen one', async () => {
  const ui = await mount()
  await ui.click('Box')
  const box = ui.doc().bodies.at(-1)!
  await ui.click('Cube')
  const svg = ui.svg()
  svg.props.onContextmenu({ ...ui.event(svg, 0, 0), offsetX: 5, offsetY: 5 })
  await nextTick()
  const menu = () => ui.all().find(n => n.props.role === 'menu' && String(n.props.class).includes('pick-candidates'))
  const items = ui
    .all(menu()!)
    .filter(n => n.props.role === 'menuitem')
    .map(n => ui.text(n))
  expect(items.some(t => t.includes('Cube') && t.includes('Selected'))).toBe(true)
  const boxItem = items.find(t => t.includes(box.name))!
  expect(boxItem).toBeDefined()
  await ui.click(boxItem)
  expect(ui.button(box.name).props['aria-pressed']).toBe(true)
  expect(menu()).toBeUndefined()
})
it('cycles overlapping objects by depth with Alt+click in the SVG view without GPU', async () => {
  const ui = await mount()
  await ui.click('Box')
  const box = ui.doc().bodies.at(-1)!
  await ui.click('Cube')
  const cube = ui.doc().bodies.find(b => b.name === 'Cube')!
  const selected = () => [box, cube].filter(b => ui.button(b.name).props['aria-pressed'] === true).map(b => b.id)
  const svg = ui.svg(),
    polygon = () => ui.all().find(n => n.tag === 'polygon' && n.props['data-body'] === cube.id)!
  svg.props.onPointerup?.(ui.event(svg, 0, 0))
  const seen = new Set<string>()
  for (let i = 0; i < 2; i++) {
    polygon().props.onPointerdown({ ...ui.event(polygon(), 0, 0), altKey: true })
    svg.props.onPointerup({ ...ui.event(svg, 0, 0), altKey: true })
    await flushClearance()
    expect(selected()).toHaveLength(1)
    seen.add(selected()[0])
  }
  expect([...seen].sort()).toEqual([box.id, cube.id].sort())
})
it('saves a pivot in the document and switches coordinate systems from the panel and keyboard', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Properties')
  await ui.click('Pivot: origin')
  const cube = ui.doc().bodies.find(b => b.name === 'Cube')!
  expect(ui.doc().pivots).toEqual([{ key: cube.id, point: [0, 0, 0], snap: 'origin' }])
  await ui.click('↶')
  expect('pivots' in ui.doc()).toBe(false)
  await ui.click('↷')
  const system = () => ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Coordinate system')!
  expect(system().props.value).toBe('world')
  await commandKey(ui, 'c', undefined, { altKey: true, code: 'KeyC' })
  expect(system().props.value).toBe('cplane')
  expect(ui.text(ui.all()[0])).toContain('No CPlane set')
  await commandKey(ui, 'c', undefined, { altKey: true, code: 'KeyC' })
  expect(system().props.value).toBe('local')
})
it('copies with a base point and pastes at a target point', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Properties')
  const count = ui.doc().bodies.length,
    xs = (id: string) =>
      (ui.doc().bodies.find(b => b.id === id)!.mesh.positions as unknown as number[]).filter((_, i) => i % 3 === 0)
  const cube = ui.doc().bodies.find(b => b.name === 'Cube')!.id
  await ui.click('Pivot: origin')
  await ui.click('Copy with base point')
  await vi.waitFor(() => expect(ui.text(ui.all()[0])).toContain('Copied with base point 0, 0, 0 mm'))
  ui.all()
    .find(n => n.tag === 'input' && n.props['aria-label'] === 'Paste point X')!
    .props['onUpdate:modelValue']('50')
  await flushClearance()
  await ui.click('Paste')
  await vi.waitFor(() => expect(ui.doc().bodies).toHaveLength(count + 1))
  const pasted = ui.doc().bodies.at(-1)!.id
  expect(pasted).not.toBe(cube)
  expect(Math.min(...xs(pasted)) - Math.min(...xs(cube))).toBeCloseTo(50, 6)
})

it('commits native NURBS results in the worker, drops a result superseded by an edit and reports a failed commit', async () => {
  const ui = await mount()
  await ui.click('+ NURBS curve')
  const withBox = ui.doc()
  const commits: Array<{
    job: { text: string }
    resolve: (value: DirectDocument) => void
    reject: (error: Error) => void
  }> = []
  const hold = () =>
    previewWorkerRun.mockImplementation(job =>
      job.kind === 'restoreDocument'
        ? new Promise((resolve, reject) => commits.push({ job: job as { text: string }, resolve, reject }))
        : undefined,
    )
  const pickCurve = async () => {
    ui.all()
      .find(n => n.tag === 'button' && ui.text(n) === 'NURBS curve')!
      .props.onClick({ shiftKey: false })
    await flushClearance()
  }
  hold()
  await ui.click('Insert knot')
  await flushClearance()
  expect(commits).toHaveLength(1)
  expect(ui.doc()).toEqual(withBox)
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('Box')
  await flushClearance()
  const undone = ui.doc()
  commits[0].resolve(parseDirectDocument(commits[0].job.text))
  await flushClearance()
  expect(ui.doc()).toEqual(undone)
  hold()
  await pickCurve()
  await ui.click('Insert knot')
  await flushClearance()
  expect(commits).toHaveLength(2)
  commits[1].reject(Error('commit validation failed'))
  await flushClearance()
  expect(ui.doc()).toEqual(undone)
  expect(ui.text(ui.all()[0])).toContain('commit validation failed')
  await ui.click('Insert knot')
  await flushClearance()
  commits[2].resolve(parseDirectDocument(commits[2].job.text))
  await flushClearance()
  expect(ui.doc().curves![0].curve.knots.length).toBeGreaterThan(undone.curves![0].curve.knots.length)
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('↶')
  await flushClearance()
  expect(ui.doc()).toEqual(undone)
})

it('commits a retessellated B-rep mesh in the worker and keeps the scene when that commit fails', async () => {
  const ui = await mount({ seedDocument: cylinderSeed() })
  await ui.click('Imported cylinder')
  await ui.click('B-rep detail')
  const before = ui.doc()
  const commits: Array<{
    job: { text: string }
    resolve: (value: DirectDocument) => void
    reject: (error: Error) => void
  }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument'
      ? new Promise((resolve, reject) => commits.push({ job: job as { text: string }, resolve, reject }))
      : undefined,
  )
  const field = ui.all().find(n => n.tag === 'input' && n.parent && ui.text(n.parent).startsWith('B-rep detail'))!
  field.props['onUpdate:modelValue'](8)
  await flushClearance()
  await ui.click('Retessellate')
  await flushClearance()
  expect(commits).toHaveLength(1)
  expect(ui.doc()).toEqual(before)
  commits[0].reject(Error('mesh commit failed'))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('mesh commit failed')
  await ui.click('Retessellate')
  await flushClearance()
  commits[1].resolve(parseDirectDocument(commits[1].job.text))
  await flushClearance()
  expect(ui.doc().bodies[0].mesh.indices.length).toBeGreaterThan(before.bodies[0].mesh.indices.length)
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('↶')
  await flushClearance()
  expect(ui.doc()).toEqual(before)
})

it('commits appended mesh bodies in the worker, selects them after the commit and drops a result superseded by an edit', async () => {
  const ui = await mount()
  const before = ui.doc()
  const commits: Array<{ job: { text: string }; resolve: (value: DirectDocument) => void }> = []
  const hold = () =>
    previewWorkerRun.mockImplementation(job =>
      job.kind === 'restoreDocument'
        ? new Promise(resolve => commits.push({ job: job as { text: string }, resolve }))
        : undefined,
    )
  const body = (id: string) => ({
    id,
    name: `Imported ${id}`,
    mesh: { positions: [0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1], indices: [0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3] },
  })
  hold()
  await ui.setProps({ appendBodies: { bodies: [body('m1')], group: { name: 'Mesh', source: 'a.stl' } } })
  await flushClearance()
  expect(commits).toHaveLength(1)
  expect(ui.button('Download JSON project').props.disabled).toBe(true)
  expect(ui.doc()).toEqual(before)
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('Box')
  await flushClearance()
  const edited = ui.doc()
  commits[0].resolve(parseDirectDocument(commits[0].job.text))
  await flushClearance()
  expect(ui.doc()).toEqual(edited)
  hold()
  await ui.setProps({ appendBodies: { bodies: [body('m2')], group: { name: 'Mesh', source: 'b.stl' } } })
  await flushClearance()
  commits[1].resolve(parseDirectDocument(commits[1].job.text))
  await flushClearance()
  expect(ui.button('Download JSON project').props.disabled).toBe(false)
  expect(ui.doc().bodies.map(b => b.id)).toContain('m2')
  expect(ui.doc().groups?.map(g => g.name)).toContain('Mesh')
  expect(ui.text(ui.all()[0])).toContain('Imported m2')
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('↶')
  await flushClearance()
  expect(ui.doc()).toEqual(edited)
})

it('commits NURBS surface segment fields through the worker', async () => {
  const ui = await mount()
  await ui.click('+ NURBS surface')
  const before = ui.doc()
  const commits: Array<{ job: { text: string }; resolve: (value: DirectDocument) => void }> = []
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'restoreDocument'
      ? new Promise(resolve => commits.push({ job: job as { text: string }, resolve }))
      : undefined,
  )
  const input = ui
    .all()
    .find(n => n.tag === 'label' && ui.text(n).startsWith('U segments'))!
    .children.find(n => n.tag === 'input')!
  const published = ui.doc()
  input.props.onChange({ target: { value: '12', valueAsNumber: 12 } })
  await flushClearance()
  expect(commits).toHaveLength(1)
  expect(commits[0].job.text).toContain('"segmentsU":12')
  // The published document stays as it was until the worker accepts the value.
  expect(ui.doc()).toEqual(published)
  commits[0].resolve(parseDirectDocument(commits[0].job.text))
  await flushClearance()
  expect(ui.doc().surfaces![0].segmentsU).toBe(12)
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('↶')
  await flushClearance()
  expect(ui.doc()).toEqual(before)
})

type WorkerJob = Parameters<typeof previewWorkerRun>[0]
type HeldCommit = { job: { text: string }; resolve: (value: DirectDocument) => void; reject: (error: Error) => void }
function holdWorkerCommits(
  other: (job: WorkerJob, options: Parameters<typeof previewWorkerRun>[1]) => unknown = () => undefined,
) {
  const commits: HeldCommit[] = []
  previewWorkerRun.mockImplementation((job, options) =>
    job.kind === 'restoreDocument'
      ? new Promise((resolve, reject) => commits.push({ job: job as { text: string }, resolve, reject }))
      : other(job, options),
  )
  return commits
}
const landCommit = async (commit: HeldCommit) => {
  commit.resolve(parseDirectDocument(commit.job.text))
  await flushClearance()
}
const applyVisible = (ui: Awaited<ReturnType<typeof mount>>) =>
  ui.all().some(n => n.tag === 'button' && ui.text(n) === 'Apply · Enter')
const waitForCommits = async (commits: HeldCommit[], count: number) => {
  for (let i = 0; i < 20 && commits.length < count; i++) await flushClearance()
}

it('commits the extrusion preview in the worker, closes the command only after it lands and keeps the scene when it fails', async () => {
  const ui = await mount()
  await ui.click('Profile')
  await ui.click('Extrude')
  await settle(250)
  const before = ui.doc()
  const commits = holdWorkerCommits()
  await commandKey(ui, 'Enter')
  expect(commits).toHaveLength(1)
  expect(ui.doc()).toEqual(before)
  expect(applyVisible(ui)).toBe(true)
  commits[0].reject(Error('extrude commit failed'))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('extrude commit failed')
  expect(applyVisible(ui)).toBe(true)
  await commandKey(ui, 'Enter')
  expect(commits).toHaveLength(2)
  await landCommit(commits[1])
  expect(ui.doc().bodies).toHaveLength(before.bodies.length + 1)
  expect(applyVisible(ui)).toBe(false)
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('commits an advanced command in the worker and drops its result when an edit lands first', async () => {
  const ui = await mount()
  await ui.click('Cube')
  const before = ui.doc()
  await ui.click('Split')
  ui.all()
    .find(n => n.props['aria-label'] === 'Dimension at manipulator, mm')!
    .props['onUpdate:modelValue'](5)
  await flushClearance()
  const commits = holdWorkerCommits()
  await commandKey(ui, 'Enter', { closest: () => null } as unknown as Node)
  expect(commits).toHaveLength(1)
  expect(ui.doc()).toEqual(before)
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('Box')
  await flushClearance()
  const edited = ui.doc()
  expect(edited).not.toEqual(before)
  await landCommit(commits[0])
  expect(ui.doc()).toEqual(edited)
  await ui.click('Cube')
  await ui.click('Split')
  ui.all()
    .find(n => n.props['aria-label'] === 'Dimension at manipulator, mm')!
    .props['onUpdate:modelValue'](5)
  await flushClearance()
  const next = holdWorkerCommits()
  await commandKey(ui, 'Enter', { closest: () => null } as unknown as Node)
  expect(next).toHaveLength(1)
  await landCommit(next[0])
  expect(ui.doc().bodies).toHaveLength(edited.bodies.length + 1)
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('↶')
  expect(ui.doc()).toEqual(edited)
})

it('commits an imported mesh in the worker, selects it after the commit and reports a failed commit', async () => {
  const { importMeshFile } = await import('../src/exchange/meshImport')
  const commits = holdWorkerCommits((job, options) =>
    job.kind === 'meshImport' ? importMeshFile(job.fileName, job.input, job.options, options.onProgress) : undefined,
  )
  const ui = await mount(),
    before = ui.doc()
  const bytes = new TextEncoder().encode(
    ['v 0 0 0', 'v 1 0 0', 'v 0 1 0', 'v 0 0 1', 'f 1 3 2', 'f 1 2 4', 'f 2 3 4', 'f 1 4 3'].join('\n'),
  )
  const input = ui.all().find(n => n.tag === 'input' && n.props.type === 'file' && n.props.accept?.includes('.stl'))!
  const importFile = async (name: string) => {
    const target = { files: [{ name, arrayBuffer: async () => bytes.buffer }], value: name },
      count = commits.length,
      done = input.props.onChange({ target })
    await waitForCommits(commits, count + 1)
    return { target, done }
  }
  const first = await importFile('fail.obj')
  expect(commits).toHaveLength(1)
  expect(ui.doc()).toEqual(before)
  commits[0].reject(Error('mesh import commit failed'))
  await first.done
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('mesh import commit failed')
  expect(first.target.value).toBe('')
  const second = await importFile('tetra.obj')
  expect(commits).toHaveLength(2)
  expect(ui.doc()).toEqual(before)
  await landCommit(commits[1])
  await second.done
  expect(ui.doc().bodies.at(-1)?.name).toBe('tetra')
  expect(ui.button('tetra').props['aria-pressed']).toBe(true)
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('commits STEP bodies in the worker and keeps the import busy until that commit lands', async () => {
  const client = await import('../src/kernel/retainedCadClient')
  const prepare = vi.spyOn(client, 'importStepInWorker').mockImplementation(async (_text, current) => {
    const body = {
      ...extrudeDirectSketch(
        {
          id: 'p',
          name: 'P',
          closed: true,
          points: [
            [0, 0],
            [5, 0],
            [5, 5],
            [0, 5],
          ],
        },
        5,
        'step-body',
      ),
      name: 'STEP body',
    }
    return {
      document: { ...current, bodies: [...current.bodies, body] },
      selected: body.id,
      report: { retained: false, occurrenceIdentities: [] },
    } as unknown as Awaited<ReturnType<typeof client.importStepInWorker>>
  })
  try {
    const ui = await mount(),
      before = ui.doc()
    const commits = holdWorkerCommits()
    const input = ui
      .all()
      .find(n => n.tag === 'input' && n.props['data-testid'] === 'solid-step-input' && n.props.accept === '.step,.stp')!
    const target = { files: [{ size: 8, text: async () => 'ISO-10303-21;' }], value: 'a.step' }
    const done = input.props.onChange({ target })
    await waitForCommits(commits, 1)
    expect(commits).toHaveLength(1)
    expect(ui.doc()).toEqual(before)
    expect(ui.button('Import STEP').props.disabled).toBe(true)
    await landCommit(commits[0])
    await done
    await flushClearance()
    expect(ui.doc().bodies.at(-1)?.name).toBe('STEP body')
    expect(ui.text(ui.all()[0])).toContain('STEP: mesh imported.')
    expect(ui.button('Import STEP').props.disabled).toBe(false)
    expect(target.value).toBe('')
    previewWorkerRun.mockImplementation(() => undefined)
    await ui.click('↶')
    expect(ui.doc()).toEqual(before)
  } finally {
    prepare.mockRestore()
  }
})

it.each(['in its panel', 'beside the percents'])('cancels a STEP import %s while the worker reads', async place => {
  const client = await import('../src/kernel/retainedCadClient')
  const { cadCancel } = await import('../src/app/cadProgress')
  const reading = vi
    .spyOn(client, 'importStepInWorker')
    .mockImplementation(
      (_text, _document, { signal } = {}) =>
        new Promise((_, reject) => signal!.addEventListener('abort', () => reject(signal!.reason))),
    )
  try {
    const ui = await mount(),
      before = ui.doc()
    const commits = holdWorkerCommits()
    const input = ui.all().find(n => n.tag === 'input' && n.props['data-testid'] === 'solid-step-input')!
    const target = { files: [{ size: 8, text: async () => 'ISO-10303-21;' }], value: 'a.step' }
    const done = input.props.onChange({ target })
    await vi.waitFor(() => expect(reading).toHaveBeenCalledOnce())
    expect(reading.mock.calls[0]![2]!.documentDelta).toBeTypeOf('function')
    await flushClearance()
    if (place === 'in its panel') await ui.click('Cancel import')
    else cadCancel.value!()
    await done
    await flushClearance()
    expect(cadCancel.value).toBeNull()
    expect(commits).toHaveLength(0)
    expect(ui.doc()).toEqual(before)
    expect(ui.button('Import STEP').props.disabled).toBe(false)
    expect(ui.text(ui.all()[0])).not.toContain('abort')
    expect(target.value).toBe('')
  } finally {
    reading.mockRestore()
  }
})

it('commits SVG profiles in the worker, selects them after the commit and reports a failed commit', async () => {
  const ui = await mount(),
    before = ui.doc()
  svgWorkerRun.mockResolvedValue({
    contours: [
      [
        [0, 0],
        [10, 0],
        [0, 10],
      ],
    ],
    warnings: [],
  })
  const commits = holdWorkerCommits()
  const input = ui.all().find(n => n.tag === 'input' && n.props.accept === '.svg,image/svg+xml')!
  const importFile = async (name: string) => {
    const target = { files: [{ name, size: 100, text: async () => '<svg/>' }], value: name },
      count = commits.length,
      done = input.props.onChange({ target })
    await waitForCommits(commits, count + 1)
    return { target, done }
  }
  const first = await importFile('fail.svg')
  expect(commits).toHaveLength(1)
  expect(ui.doc()).toEqual(before)
  commits[0].reject(Error('svg commit failed'))
  await first.done
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('svg commit failed')
  expect(first.target.value).toBe('')
  const second = await importFile('shape.svg')
  expect(commits).toHaveLength(2)
  expect(ui.doc()).toEqual(before)
  await landCommit(commits[1])
  await second.done
  await flushClearance()
  const added = ui.doc().sketches.at(-1)!
  expect(added.name).toContain('shape.svg')
  expect(ui.button(added.name).props['aria-pressed']).toBe(true)
  expect(ui.text(ui.all()[0])).toContain('SVG imported.')
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('commits new NURBS objects in the worker and selects them only after the commit lands', async () => {
  const ui = await mount(),
    before = ui.doc()
  const commits = holdWorkerCommits()
  await ui.click('+ NURBS curve')
  expect(commits).toHaveLength(1)
  expect(ui.doc()).toEqual(before)
  commits[0].reject(Error('nurbs commit failed'))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('nurbs commit failed')
  await ui.click('+ NURBS curve')
  expect(commits).toHaveLength(2)
  await landCommit(commits[1])
  expect(ui.doc().curves).toHaveLength((before.curves?.length ?? 0) + 1)
  expect(ui.text(ui.all()[0])).toContain('NURBS curve · CV')
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('commits a sketch dimension in the worker', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Faces')
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polygon')!)
  await ui.click('Sketch on face')
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  svg.props.onPointerdown({ ...ui.event(svg, 1, -1), altKey: true })
  svg.props.onPointermove({ ...ui.event(svg, 3, -3), altKey: true })
  svg.props.onPointerup({ ...ui.event(svg, 3, -3), altKey: true })
  await flushClearance()
  await ui.click('Sketch dimensions')
  await vi.waitFor(() => expect(ui.all().some(n => n.tag === 'button' && ui.text(n) === 'Add dimension')).toBe(true))
  await ui.click('Add dimension')
  const before = ui.doc()
  ui.all()
    .find(n => n.tag === 'input' && n.props['aria-label'] === 'Dimension 0')!
    .props['onUpdate:modelValue']('3')
  await nextTick()
  const commits = holdWorkerCommits()
  await ui.click('Apply dimension 0')
  expect(commits).toHaveLength(1)
  expect(ui.doc()).toEqual(before)
  await landCommit(commits[0])
  const resized = ui.doc()
  expect(resized.sketches.at(-1)!.points[1][0] - resized.sketches.at(-1)!.points[0][0]).toBeCloseTo(3)
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('deletes a group in the worker, keeps the scene when that commit fails and restores it with Undo', async () => {
  const body = {
    ...extrudeDirectSketch(
      {
        id: 'p',
        name: 'P',
        closed: true,
        points: [
          [0, 0],
          [10, 0],
          [10, 10],
          [0, 10],
        ],
      },
      10,
      'grouped',
    ),
    name: 'Grouped',
    group: 'G',
  }
  const ui = await mount(
      {},
      stringifyMeshJson({ version: 1, sketches: [], bodies: [body], groups: [{ name: 'G', source: '' }] }),
    ),
    before = ui.doc()
  const commits = holdWorkerCommits()
  await ui.click('Delete group G')
  expect(commits).toHaveLength(1)
  expect(ui.doc()).toEqual(before)
  commits[0].reject(Error('group commit failed'))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('group commit failed')
  await ui.click('Delete group G')
  expect(commits).toHaveLength(2)
  await landCommit(commits[1])
  expect(ui.doc().bodies).toEqual([])
  expect(ui.doc().groups).toBeUndefined()
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('commits a released CV drag in the worker and reports a failed commit through the drag error', async () => {
  const { applySolidPointEdit } = await import('../src/kernel/solidPointEdit')
  const ui = await mount()
  await ui.click('+ NURBS surface')
  const before = ui.doc(),
    svg = ui.svg()
  const commits = holdWorkerCommits(job =>
    job.kind === 'pointEdit' ? Promise.resolve(applySolidPointEdit(job.document, job.options)) : undefined,
  )
  const drag = async (x: number) => {
    const count = commits.length
    await ui.pointer(
      ui.all(svg).find(n => n.tag === 'circle' && n.props.onPointerdown)!,
      0,
      0,
    )
    svg.props.onPointermove({ ...ui.event(svg, x, 5), altKey: true })
    svg.props.onPointerup({ ...ui.event(svg, x, 5), altKey: true })
    svg.props.onLostpointercapture(ui.event(svg, x, 5))
    await waitForCommits(commits, count + 1)
  }
  await drag(10)
  expect(commits).toHaveLength(1)
  expect(ui.doc()).toEqual(before)
  commits[0].reject(Error('cv commit failed'))
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.text(ui.all()[0])).toContain('cv commit failed')
  await drag(12)
  expect(commits).toHaveLength(2)
  await landCommit(commits[1])
  expect(ui.doc().surfaces).not.toEqual(before.surfaces)
  previewWorkerRun.mockImplementation(() => undefined)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

// C4: advanced commands point a refusal at their inspector field and at the scene objects.
const invalidRows = (ui: Awaited<ReturnType<typeof mount>>) =>
  ui
    .all()
    .filter(n => n.tag === 'li' && n.props['data-sel-state'] === 'invalid')
    .map(n => ui.text(n))
it('marks the chamfer size field and the body when the exact chamfer is refused', async () => {
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'bodyEdit'
      ? Promise.reject(
          Object.assign(Error('Chamfer distance too large for edge'), {
            code: 'BREP_EXACT_CHAMFER_REFUSED',
            targetIds: [],
          }),
        )
      : undefined,
  )
  const ui = await mount()
  await ui.click('Cube')
  const cube = ui.doc().bodies[0]
  await ui.click('Edges')
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polyline' && n.props.onPointerdown)!)
  await ui.click('Chamfer 3D')
  await flushClearance()
  const field = ui
    .all(ui.all().find(n => n.tag === 'label' && ui.text(n).startsWith('Radius / size, mm'))!)
    .find(n => n.tag === 'input')!
  expect(field.props['aria-invalid']).toBe(true)
  expect(String(field.props['aria-describedby'])).toContain('advanced-command-error')
  expect(ui.all().find(n => n.props.id === 'advanced-command-error')).toBeTruthy()
  expect(invalidRows(ui).some(text => text.includes(cube.name))).toBe(true)
  const polygons = ui.all(ui.svg()).filter(n => n.tag === 'polygon' && n.props['data-body'] === cube.id)
  expect(polygons.length).toBeGreaterThan(0)
  expect(polygons.every(n => n.props['data-sel-state'] === 'invalid')).toBe(true)
  await commandKey(ui, 'Escape')
  await flushClearance()
  expect(invalidRows(ui)).toEqual([])
})
it('C4 localizes a geometry worker failure instead of showing its raw English text', async () => {
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'bodyEdit'
      ? Promise.reject(Object.assign(Error('Malformed kernel job step'), { code: 'GEOMETRY_PROTOCOL' }))
      : undefined,
  )
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Edges')
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polyline' && n.props.onPointerdown)!)
  await ui.click('Chamfer 3D')
  await flushClearance()
  const alert = ui.all().find(n => n.props.id === 'advanced-command-error')!
  expect(ui.text(alert)).toContain('A valid result could not be received (GEOMETRY_PROTOCOL).')
  expect(ui.text(alert)).toContain('Retry the calculation.')
  expect(ui.text(alert)).not.toContain('Malformed kernel job step')
})
it('marks the end radius field when a variable fillet is refused across the worker boundary', async () => {
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'bodyEdit'
      ? Promise.reject(
          Object.assign(Error('variable radius refused'), {
            code: 'BREP_VARIABLE_RADIUS_FILLET_REFUSED',
            field: 'endRadius',
            targetIds: [],
          }),
        )
      : undefined,
  )
  const brep = createBrepBox([0, 0, 0], [10, 10, 10]),
    built = tessellateNurbsBrep(brep, 1)
  const ui = await mount(
    {},
    stringifyMeshJson({
      version: 1,
      sketches: [],
      bodies: [{ id: 'box', name: 'Box', brep, mesh: { positions: built.positions, indices: built.indices } }],
    }),
  )
  await ui.click('Box')
  await ui.click('Edges')
  await flushClearance()
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polyline' && n.props.onPointerdown)!)
  await ui.click('Fillet 3D')
  await flushClearance()
  const mode = ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Fillet type')!
  mode.props['onUpdate:modelValue']('variable')
  mode.props.onChange?.({ target: { value: 'variable' } })
  await flushClearance()
  const end = ui.all().find(n => n.tag === 'label' && ui.text(n).startsWith('Radius B, mm'))
  const field = end
    ? ui.all(end).find(n => n.tag === 'input')!
    : ui
        .all(ui.all().find(n => n.tag === 'label' && ui.text(n).startsWith('Radius / size, mm'))!)
        .find(n => n.tag === 'input')!
  expect(end).toBeTruthy()
  expect(field.props['aria-invalid']).toBe(true)
  expect(ui.all().find(n => n.props.id === 'advanced-command-error')).toBeTruthy()
})
it('marks the NURBS loft inputs and the curve overlay when the same curve is chosen twice', async () => {
  const a = createSolidNurbsCurve('a'),
    b = createSolidNurbsCurve('b')
  a.name = 'First curve'
  b.name = 'Second curve'
  b.curve.controlPoints = b.curve.controlPoints.map(([x, y, z]) => [x, y, z + 10])
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'surfaceBuild'
      ? Promise.reject(
          Object.assign(Error('Choose distinct curves.'), {
            name: 'DirectInputError',
            code: 'DIRECT_CURVES_DISTINCT',
            targetIds: ['b'],
          }),
        )
      : undefined,
  )
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves: [a, b] }))
  await ui.click('First curve')
  await ui.click('Second curve', true)
  await ui.click('NURBS loft')
  await flushClearance()
  const alert = ui.all().find(n => n.props.id === 'advanced-command-error')!
  expect(ui.text(alert)).toContain('Choose a distinct curve for each role.')
  const selects = ui.all().filter(n => n.tag === 'select' && String(n.props['aria-label']).startsWith('Section '))
  expect(selects.map(n => n.props['aria-invalid'])).toEqual([undefined, 'true'])
  const curve = ui.all(ui.svg()).find(n => n.tag === 'polyline' && n.props['data-sel-state'] === 'invalid')
  expect(curve).toBeTruthy()
  expect(invalidRows(ui).some(text => text.includes('Second curve'))).toBe(true)
})
it('marks the Boolean operand body and its field when the exact Boolean is refused', async () => {
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'boolean'
      ? Promise.reject(
          Object.assign(Error('refused'), { code: 'BREP_ANALYTIC_BOOLEAN_REFUSED', targetIds: ['Cutter'] }),
        )
      : undefined,
  )
  const brep = createBrepCylinder(3, 5),
    mesh = tessellateNurbsBrep(brep, 4)
  const body = (id: string) => ({
    id,
    name: id,
    brep: structuredClone(brep),
    mesh: { positions: mesh.positions, indices: mesh.indices },
  })
  const ui = await mount({}, stringifyMeshJson({ version: 1, sketches: [], bodies: [body('Stock'), body('Cutter')] }))
  const before = ui.doc()
  await ui.click('Stock')
  await ui.click('Cutter', true)
  await ui.click('B-rep Union')
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('An exact Boolean is unproven for these bodies')
  expect(invalidRows(ui).some(text => text.includes('Cutter'))).toBe(true)
  expect(invalidRows(ui).some(text => text.includes('Stock'))).toBe(false)
  expect(ui.doc()).toEqual(before)
})
it('marks the sweep deviation field when the framed sweep exceeds its budget', async () => {
  const a = createSolidNurbsCurve('a'),
    b = createSolidNurbsCurve('b')
  a.name = 'Profile curve'
  b.name = 'Path curve'
  b.curve.controlPoints = b.curve.controlPoints.map(([x, y, z]) => [z, x, y + 10])
  const report = {
    accepted: false,
    sampledControlDeviation: 2,
    budget: 0.01,
    stations: 8,
    sections: 4,
    continuousBound: false,
    method: 'double-reflection-fourfold-section-refinement',
    closedPath: false,
  }
  previewWorkerRun.mockImplementation(job =>
    job.kind === 'surfaceBuild'
      ? Promise.resolve({
          document: null,
          error: 'Sweep sampled deviation 2 exceeds budget 0.01. Adjust sections or budget.',
          report,
        })
      : undefined,
  )
  const ui = await mount({}, JSON.stringify({ version: 1, sketches: [], bodies: [], curves: [a, b] }))
  await ui.click('Profile curve')
  await ui.click('Path curve', true)
  await ui.click('Sweep')
  await flushClearance()
  const orientation = ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Sweep orientation')!
  orientation.props['onUpdate:modelValue']('framed')
  orientation.props.onChange?.({ target: { value: 'framed' } })
  await flushClearance()
  const field = ui
    .all(ui.all().find(n => n.tag === 'label' && ui.text(n).startsWith('Deviation budget, mm'))!)
    .find(n => n.tag === 'input')!
  expect(field.props['aria-invalid']).toBe(true)
  expect(invalidRows(ui).length).toBe(2)
})

it.each(['en', 'ru'])(
  'C9 region pick: hover, click and keyboard toggle Boolean result regions in the viewport (%s)',
  async locale => {
    await geometryKernel.warmGeometryKernel()
    const plate = {
      id: 'plate',
      name: 'Region plate',
      closed: true,
      points: [
        [0, 0],
        [10, 0],
        [10, 4],
        [0, 4],
      ],
    }
    const cut = {
      id: 'cut',
      name: 'Region cut',
      closed: true,
      points: [
        [4, -1],
        [6, -1],
        [6, 5],
        [4, 5],
      ],
    }
    const ui = await mount(
      { locale },
      JSON.stringify(parseDirectDocument(JSON.stringify({ version: 1, sketches: [plate, cut], bodies: [] }))),
    )
    await ui.click(plate.name)
    await ui.click(cut.name, true)
    await ui.click(locale === 'ru' ? 'Вычесть области профилей' : 'Subtract profile regions')
    await flushClearance()
    // Every visible pane draws the same pickable regions; drive the first pane's copies.
    const regions = () =>
      ui
        .all()
        .filter(n => n.props['data-region-index'] !== undefined)
        .slice(0, 2)
    expect(
      new Set(
        ui
          .all()
          .filter(n => n.props['data-region-index'] !== undefined)
          .map(n => n.props['data-region-index']),
      ),
    ).toEqual(new Set([0, 1]))
    const call = (handler: unknown, event: Record<string, unknown>) => {
      for (const h of [handler].flat())
        (h as (e: unknown) => void)({ stopPropagation() {}, preventDefault() {}, ...event })
    }
    const first = () => regions()[0]!
    expect(first().props.tabindex).toBe('0')
    expect(first().props['aria-label']).toBe(
      locale === 'ru' ? 'Область 1: включена, нажмите чтобы исключить' : 'Region 1: included, press to exclude',
    )
    call(first().props.onPointerenter, {})
    await nextTick()
    expect(first().props['data-region-hover']).toBe('')
    call(first().props.onPointerdown, { button: 0 })
    await flushClearance()
    expect(first().props['aria-checked']).toBe(false)
    expect(first().props['data-region-excluded']).toBe('')
    const box = (i: number) =>
      ui
        .all()
        .find(n => n.tag === 'input' && n.props['aria-label'] === (locale === 'ru' ? 'Область' : 'Region') + ' ' + i)!
    expect(box(1).props.checked).toBe(false)
    // The last included region cannot be excluded.
    call(regions()[1]!.props.onKeydown, { key: 'Enter' })
    await nextTick()
    expect(regions()[1]!.props['aria-checked']).toBe(true)
    call(first().props.onFocus, {})
    call(first().props.onKeydown, { key: ' ' })
    await flushClearance()
    expect(first().props['aria-checked']).toBe(true)
    expect(box(1).props.checked).toBe(true)
    call(first().props.onKeydown, { key: 'Enter' })
    await flushClearance()
    await commandKey(ui, 'Enter')
    const committed = parseDirectDocument(JSON.stringify(ui.doc()))
    expect(committed.sketches).toHaveLength(1)
    expect(committed.sketches[0].retainedProfile!.areaMm2).toBeCloseTo(16, 6)
  },
)

it.each(['en', 'ru'])(
  'C9 profile xor: keeps regions covered by one profile, picks them in the viewport and undoes (%s)',
  async locale => {
    await geometryKernel.warmGeometryKernel()
    const a = {
      id: 'a',
      name: 'Xor left',
      closed: true,
      points: [
        [0, 0],
        [10, 0],
        [10, 4],
        [0, 4],
      ],
    }
    const b = {
      id: 'b',
      name: 'Xor right',
      closed: true,
      points: [
        [6, 0],
        [16, 0],
        [16, 4],
        [6, 4],
      ],
    }
    const ui = await mount(
      { locale },
      JSON.stringify(parseDirectDocument(JSON.stringify({ version: 1, sketches: [a, b], bodies: [] }))),
    )
    const normalized = () => parseDirectDocument(JSON.stringify(ui.doc()))
    await ui.click(a.name)
    await ui.click(b.name, true)
    const before = normalized()
    await ui.click(locale === 'ru' ? 'Исключающее объединение профилей' : 'Exclusive-or profiles')
    await flushClearance()
    expect(ui.text(ui.all()[0])).toContain(locale === 'ru' ? 'ровно одному' : 'exactly one')
    expect(
      new Set(
        ui
          .all()
          .filter(n => n.props['data-region-index'] !== undefined)
          .map(n => n.props['data-region-index']),
      ),
    ).toEqual(new Set([0, 1]))
    const first = ui.all().find(n => n.props['data-region-index'] === 0)!
    for (const h of [first.props.onPointerdown].flat())
      (h as (e: unknown) => void)({ button: 0, stopPropagation() {}, preventDefault() {} })
    await flushClearance()
    expect(ui.all().find(n => n.props['data-region-index'] === 0)!.props['aria-checked']).toBe(false)
    await commandKey(ui, 'Enter')
    const committed = normalized()
    expect(committed.sketches).toHaveLength(1)
    expect(Math.abs(committed.sketches[0].retainedProfile!.areaMm2 - 24)).toBeLessThan(1e-6)
    await ui.click('↶')
    expect(normalized()).toEqual(before)
  },
)

it('C9 profile xor: identical profiles are refused without changing the document', async () => {
  await geometryKernel.warmGeometryKernel()
  const a = {
    id: 'a',
    name: 'Same one',
    closed: true,
    points: [
      [0, 0],
      [4, 0],
      [4, 4],
      [0, 4],
    ],
  }
  const b = {
    id: 'b',
    name: 'Same two',
    closed: true,
    points: [
      [0, 0],
      [4, 0],
      [4, 4],
      [0, 4],
    ],
  }
  const ui = await mount(
    {},
    JSON.stringify(parseDirectDocument(JSON.stringify({ version: 1, sketches: [a, b], bodies: [] }))),
  )
  const normalized = () => parseDirectDocument(JSON.stringify(ui.doc()))
  await ui.click(a.name)
  await ui.click(b.name, true)
  const before = normalized()
  await ui.click('Exclusive-or profiles')
  await flushClearance()
  expect(ui.text(ui.all()[0])).toContain('Empty result')
  await commandKey(ui, 'Enter')
  expect(normalized()).toEqual(before)
})

it('C7 ellipse arc: the arc tool creates it, its handles are drawn and Undo removes it', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount()
  await ui.click('Arc')
  const before = ui.doc()
  const field = (name: string) => ui.all().find(n => n.props['aria-label'] === name)!
  field('Arc radius').props['onUpdate:modelValue'](8)
  field('Ellipse second radius').props['onUpdate:modelValue'](5)
  field('Ellipse rotation').props['onUpdate:modelValue'](30)
  field('Arc start angle').props['onUpdate:modelValue'](20)
  field('Arc sweep').props['onUpdate:modelValue'](130)
  await nextTick()
  await ui.click('Create ellipse arc')
  const analytic = { kind: 'ellipse-arc', center: [0, 0], radiusA: 8, radiusB: 5, rotation: 30, start: 20, sweep: 130 }
  expect(ui.doc().sketches.at(-1)).toMatchObject({ closed: false, analytic })
  await nextTick()
  const handles = ui.all().flatMap(n => n.props['data-curve-handle'] ?? [])
  expect(handles).toEqual(['center', 'radius', 'radiusB', 'start', 'end'])
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('C7 ellipse: equal radii create an exact circle, unequal radii an exact rational profile', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount()
  await commandKey(ui, 'c')
  const before = ui.doc()
  const field = (name: string) => ui.all().find(n => n.props['aria-label'] === name)!
  field('Point coordinate X').props['onUpdate:modelValue'](4)
  field('Point coordinate Y').props['onUpdate:modelValue'](2)
  field('Circle radius').props['onUpdate:modelValue'](6)
  field('Ellipse second radius').props['onUpdate:modelValue'](3)
  field('Ellipse rotation').props['onUpdate:modelValue'](30)
  await nextTick()
  await ui.click('Create ellipse')
  const ellipse = ui.doc().sketches.at(-1)!
  expect([ellipse.closed, ellipse.analytic]).toEqual([true, undefined])
  expect(ellipse.retainedProfile!.areaMm2).toBeCloseTo(18 * Math.PI, 7)
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
  await commandKey(ui, 'c')
  field('Point coordinate X').props['onUpdate:modelValue'](4)
  field('Point coordinate Y').props['onUpdate:modelValue'](2)
  field('Circle radius').props['onUpdate:modelValue'](6)
  field('Ellipse second radius').props['onUpdate:modelValue'](6)
  await nextTick()
  await ui.click('Create ellipse')
  const after = ui.doc()
  expect(after.sketches.at(-1)!.analytic).toEqual({ kind: 'circle', center: [4, 2], radius: 6, start: 0, sweep: 360 })
  await ui.click('↶')
  expect(ui.doc()).toEqual(before)
})

it('C7 slot: the length dimension moves the second center along the center line', async () => {
  const ui = await mount()
  await ui.click('Slot')
  const field = (name: string) => ui.all().find(n => n.props['aria-label'] === name)!
  field('Origin coordinate X').props['onUpdate:modelValue'](0)
  field('Origin coordinate Y').props['onUpdate:modelValue'](0)
  field('End coordinate X').props['onUpdate:modelValue'](10)
  field('End coordinate Y').props['onUpdate:modelValue'](0)
  field('Slot width, mm').props['onUpdate:modelValue'](4)
  await flushClearance()
  field('Slot length, mm').props['onUpdate:modelValue'](24)
  await flushClearance()
  field('Slot length, mm').props['onUpdate:modelValue'](3)
  await flushClearance()
  expect(ui.all().some(n => n.props.role === 'alert' && ui.text(n).includes('Slot length must exceed the width'))).toBe(
    true,
  )
  await ui.click('Create slot')
  const slot = ui.doc().sketches.at(-1)!
  expect(slot.retainedProfile!.areaMm2).toBeCloseTo(80 + 4 * Math.PI, 8)
  expect(Math.max(...slot.points.map(p => p[0]))).toBeCloseTo(22, 6)
  expect(Math.min(...slot.points.map(p => p[0]))).toBeCloseTo(-2, 6)
})

it('C7 tangent arc: continues the selected polyline tangent to its last segment', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount({
    initialDocument: {
      version: 1,
      bodies: [],
      sketches: [
        {
          id: 'path',
          name: 'Path',
          closed: false,
          points: [
            [0, 0],
            [10, 0],
          ],
        },
      ],
    },
    initialSelection: 'path',
  })
  await ui.click('Arc')
  const field = (name: string) => ui.all().find(n => n.props['aria-label'] === name)!
  field('Point coordinate X').props['onUpdate:modelValue'](30)
  field('Point coordinate Y').props['onUpdate:modelValue'](0)
  await nextTick()
  expect(ui.button('Create tangent arc').props.disabled).toBe(true)
  field('Point coordinate X').props['onUpdate:modelValue'](20)
  field('Point coordinate Y').props['onUpdate:modelValue'](10)
  await nextTick()
  await ui.click('Create tangent arc')
  const arc = ui.doc().sketches.at(-1)!.analytic!
  expect(arc.kind).toBe('arc')
  expect(arc.center[0]).toBeCloseTo(10, 9)
  expect(arc.center[1]).toBeCloseTo(10, 9)
  expect(arc.radius).toBeCloseTo(10, 9)
  expect(arc.start).toBeCloseTo(-90, 9)
  expect(arc.sweep).toBeCloseTo(90, 9)
  await ui.click('↶')
  expect(ui.doc().sketches.map(s => s.id)).toEqual(['path'])
})

it('C7 tangent arc: starts from the first point and stores tangency to that segment', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount({
    initialDocument: {
      version: 1,
      bodies: [],
      sketches: [
        {
          id: 'path',
          name: 'Path',
          closed: false,
          points: [
            [0, 0],
            [10, 0],
            [10, 5],
          ],
        },
      ],
    },
    initialSelection: 'path',
  })
  await ui.click('Arc')
  const field = (name: string) => ui.all().find(n => n.props['aria-label'] === name)!
  field('Tangent arc polyline end').props['onUpdate:modelValue']('start')
  await nextTick()
  field('Point coordinate X').props['onUpdate:modelValue'](-10)
  field('Point coordinate Y').props['onUpdate:modelValue'](10)
  await nextTick()
  await ui.click('Create tangent arc')
  const arc = ui.doc().sketches.at(-1)!
  expect(arc.analytic!.center[0]).toBeCloseTo(0, 9)
  expect(arc.analytic!.center[1]).toBeCloseTo(10, 9)
  expect(arc.analytic!.radius).toBeCloseTo(10, 9)
  expect(arc.curveConstraints).toEqual([{ kind: 'tangent_line', ref: 'path', a: 0, b: 1, point: 0 }])
  expect(arc.plane).toBeUndefined()
})

it('C7 coincident vertices: the panel joins two vertices of one polyline and refuses neighbours', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount({
    initialDocument: {
      version: 1,
      bodies: [],
      sketches: [
        {
          id: 'loop',
          name: 'Loop',
          closed: false,
          points: [
            [0, 0],
            [10, 0],
            [10, 10],
            [0.5, 0.4],
          ],
        },
      ],
    },
    initialSelection: 'loop',
  })
  await ui.click('Sketch dimensions')
  await vi.waitFor(() =>
    expect(ui.all().some(n => n.tag === 'select' && n.props['aria-label'] === 'Constraint kind')).toBe(true),
  )
  const select = (name: string) => ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === name)!
  select('Constraint kind').props['onUpdate:modelValue']('coincident')
  await nextTick()
  select('Constraint vertex A').props['onUpdate:modelValue'](0)
  select('Constraint vertex B').props['onUpdate:modelValue'](1)
  await nextTick()
  const before = ui.doc()
  await ui.click('Add constraint')
  expect(ui.doc()).toEqual(before)
  select('Constraint vertex B').props['onUpdate:modelValue'](3)
  await nextTick()
  await ui.click('Add constraint')
  const next = ui.doc().sketches[0]!
  expect(next.constraints).toEqual([{ kind: 'coincident', a: 0, b: 3 }])
  expect(Math.hypot(next.points[3]![0] - next.points[0]![0], next.points[3]![1] - next.points[0]![1])).toBeLessThan(
    1e-6,
  )
  await ui.click('↶')
  expect(ui.doc().sketches[0]!.constraints).toBeUndefined()
})

it('C7 project sketch: the palette command projects the selected sketch onto the active plane', async () => {
  await geometryKernel.warmGeometryKernel()
  const xz = { origin: [0, 0, 0], u: [1, 0, 0], v: [0, 0, 1] }
  const ui = await mount({
    initialDocument: {
      version: 1,
      bodies: [],
      sketches: [
        {
          id: 'base',
          name: 'Base',
          closed: false,
          plane: { origin: [0, 0, 0], u: [1, 0, 0], v: [0, 1, 0] },
          points: [
            [0, 0],
            [1, 1],
          ],
        },
        {
          id: 'side',
          name: 'Side',
          closed: false,
          plane: xz,
          points: [
            [0, 1],
            [4, 3],
          ],
        },
        {
          id: 'ring',
          name: 'Ring',
          closed: true,
          plane: xz,
          analytic: { kind: 'circle', center: [0, 0], radius: 2, start: 0, sweep: 360 },
          points: sampleCurve({ kind: 'circle', center: [0, 0], radius: 2, start: 0, sweep: 360 }),
        },
      ],
    },
    initialSelection: 'side',
  })
  await ui.click('Project sketch')
  const projected = ui.doc().sketches.at(-1)!
  expect(ui.doc().sketches).toHaveLength(4)
  expect(projected.points).toEqual([
    [0, 0],
    [4, 0],
  ])
  expect(projected.closed).toBe(false)
  expect(projected.plane?.v).toEqual([0, 1, 0])
  await ui.click('↶')
  expect(ui.doc().sketches.map(s => s.id)).toEqual(['base', 'side', 'ring'])
  // Shift-selected sketches go onto the plane of the first selected sketch; a circle seen edge-on is refused.
  await ui.click('Base')
  await ui.click('Side', true)
  await ui.click('Project sketch')
  expect(ui.doc().sketches.at(-1)!.points).toEqual([
    [0, 0],
    [4, 0],
  ])
  expect(ui.doc().sketches.at(-1)!.plane).toEqual(ui.doc().sketches[0]!.plane)
  await ui.click('↶')
  await ui.click('Base')
  await ui.click('Ring', true)
  const before = ui.doc()
  await ui.click('Project sketch')
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.children.length === 0 && /edge-on/i.test(n.text))).toBe(true)
})

it('C7 project sketch: projects the edges of the selected body face exactly', async () => {
  const ui = await mount()
  await ui.click('Cube')
  await ui.click('Faces')
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polygon')!)
  await ui.click('Sketch on face')
  await ui.click('Select · V')
  await ui.click('Cube')
  await ui.pointer(ui.all(ui.svg()).find(n => n.tag === 'polygon')!)
  const count = ui.doc().sketches.length
  await ui.click('Project sketch')
  await flushClearance()
  const sketches = ui.doc().sketches
  expect(sketches.length).toBeGreaterThan(count)
  const added = sketches.slice(count)
  expect(added).toHaveLength(1)
  expect(added[0]!.closed).toBe(true)
  expect(added[0]!.points).toHaveLength(4)
  expect(added[0]!.analytic).toBeUndefined()
  await ui.click('↶')
  expect(ui.doc().sketches).toHaveLength(count)
})

it('C7 trim notice: DirectModeler names the dimensions a trim dropped', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount({
    initialDocument: {
      version: 1,
      bodies: [],
      sketches: [
        {
          id: 'line',
          name: 'Line',
          closed: false,
          points: [
            [0, -5],
            [2, -5],
            [8, -5],
          ],
          dimensions: [{ kind: 'length', a: 1, b: 2 }],
        },
        {
          id: 'boundary',
          name: 'Boundary',
          closed: false,
          points: [
            [5, -10],
            [5, 0],
          ],
        },
      ],
    },
    initialSelection: 'line',
  })
  await ui.click('Trim')
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  const path = ui.all(svg).find(n => n.tag === 'path' && String(n.props.d).includes('8,5'))!
  await ui.pointer(path, 7, 5)
  await flushClearance()
  expect(
    ui
      .doc()
      .sketches.find(s => s.id === 'line')!
      .points.at(-1),
  ).toEqual([5, -5])
  expect(ui.all().some(n => ui.text(n).includes('Trim removed sketch dimensions (1): length (2–3).'))).toBe(true)
})

it('C7 slot dimensions: editing length or width later rebuilds the exact slot and undo restores it', async () => {
  const ui = await mount()
  await ui.click('Slot')
  const field = (name: string) => ui.all().find(n => n.props['aria-label'] === name)!
  field('Origin coordinate X').props['onUpdate:modelValue'](0)
  field('Origin coordinate Y').props['onUpdate:modelValue'](0)
  field('End coordinate X').props['onUpdate:modelValue'](10)
  field('End coordinate Y').props['onUpdate:modelValue'](0)
  field('Slot width, mm').props['onUpdate:modelValue'](4)
  await flushClearance()
  await ui.click('Create slot')
  const id = ui.doc().sketches.at(-1)!.id
  const slot = () => ui.doc().sketches.find(s => s.id === id)!
  expect(slot().slot).toEqual({ a: [0, 0], b: [10, 0], width: 4 })
  await ui.click('Sketch dimensions')
  await vi.waitFor(() => expect(field('Selected slot length, mm')).toBeDefined())
  field('Selected slot length, mm').props['onUpdate:modelValue'](30)
  await vi.waitFor(() => expect(slot().slot!.b[0]).toBeCloseTo(26, 9))
  expect(Math.max(...slot().points.map(p => p[0]))).toBeCloseTo(28, 6)
  expect(slot().retainedProfile!.areaMm2).toBeCloseTo(26 * 4 + 4 * Math.PI, 8)
  field('Selected slot width, mm').props['onUpdate:modelValue'](6)
  await vi.waitFor(() => expect(slot().slot!.width).toBe(6))
  expect(slot().slot!.b[0]).toBeCloseTo(24, 9)
  expect(Math.max(...slot().points.map(p => p[0]))).toBeCloseTo(27, 6)
  const before = ui.doc()
  field('Selected slot length, mm').props['onUpdate:modelValue'](5)
  await flushClearance()
  expect(ui.doc()).toEqual(before)
  expect(ui.all().some(n => n.props.role === 'alert' && ui.text(n).includes('Slot length must exceed the width'))).toBe(
    true,
  )
  await ui.click('↶')
  expect(slot().slot).toEqual({ a: [0, 0], b: [26, 0], width: 4 })
  await ui.click('↶')
  expect(slot().slot).toEqual({ a: [0, 0], b: [10, 0], width: 4 })
})

it('C7 tangent arc: stores the start point on the polyline end and keeps it when the polyline is edited', async () => {
  await geometryKernel.warmGeometryKernel()
  const ui = await mount({
    initialDocument: {
      version: 1,
      bodies: [],
      sketches: [
        {
          id: 'path',
          name: 'Path',
          closed: false,
          points: [
            [0, 0],
            [10, 0],
          ],
        },
      ],
    },
    initialSelection: 'path',
  })
  await ui.click('Arc')
  const field = (name: string) => ui.all().find(n => n.props['aria-label'] === name)!
  field('Point coordinate X').props['onUpdate:modelValue'](20)
  field('Point coordinate Y').props['onUpdate:modelValue'](10)
  await nextTick()
  await ui.click('Create tangent arc')
  const arc = ui.doc().sketches.at(-1)!
  expect(arc.curveConstraints).toEqual([{ kind: 'tangent_line', ref: 'path', a: 0, b: 1, point: 1 }])
  const a = arc.analytic!,
    t = (a.start * Math.PI) / 180
  expect(a.center[0] + a.radius * Math.cos(t)).toBeCloseTo(10, 9)
  expect(a.center[1] + a.radius * Math.sin(t)).toBeCloseTo(0, 9)
})

it('N5 units picker stores the document unit, round-trips it and refuses unknown units', async () => {
  const ui = await mount()
  const picker = () => ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Document units')!
  expect(picker().props.value).toBe('mm')
  expect(
    ui
      .all(picker())
      .filter(n => n.tag === 'option')
      .map(n => n.props.value),
  ).toEqual(['mm', 'cm', 'm', 'in'])
  picker().props.onChange({ target: { value: 'in' } })
  await flushClearance()
  expect(ui.doc().units).toBe('in')
  expect(JSON.parse(ui.serialized()).units).toBe('in')
  expect(picker().props.value).toBe('in')
  picker().props.onChange({ target: { value: 'ft' } })
  await flushClearance()
  expect(ui.doc().units).toBe('in')
  expect(ui.all().some(n => n.props.role === 'alert' && ui.text(n).includes('Unknown length unit: ft'))).toBe(true)
  picker().props.onChange({ target: { value: 'mm' } })
  await flushClearance()
  expect('units' in ui.doc()).toBe(false)
})

it('N5 shares document units, validity and keyboard steps between the tool and its overlay', async () => {
  const ui = await mount()
  await ui.click('Cube')
  const changeUnits = async (value: string) => {
    const picker = ui.all().find(n => n.tag === 'select' && n.props['aria-label'] === 'Document units')!
    picker.props.onChange({ target: { value } })
    await flushClearance()
  }
  const bodies = ui.doc().bodies
  await changeUnits('in')
  await ui.click('Split')
  const field = () => quantityField(ui, 'Distance, in')
  const grip = () =>
    ui.all().find(n => n.props.role === 'slider' && n.props['aria-label'] === 'Dimension at manipulator, in')!
  expect(field().props['data-unit']).toBe('in')
  field().props['onUpdate:modelValue']('2*0.1')
  await nextTick()
  expect(grip().props['aria-valuetext']).toBe('0.2 in')
  grip().props.onKeydown({ key: 'ArrowRight', shiftKey: true, preventDefault() {}, stopPropagation() {} })
  await nextTick()
  expect(Number(field().value)).toBeCloseTo(0.3)
  field().props['onUpdate:modelValue']('1 deg')
  await nextTick()
  expect(field().props['aria-invalid']).toBe(true)
  await changeUnits('cm')
  const centimetres = quantityField(ui, 'Distance, cm')
  expect(centimetres.props['aria-invalid']).toBe(false)
  expect(Number(centimetres.value)).toBeCloseTo(0.762)
  expect(ui.doc().bodies).toEqual(bodies)
})

it('N5 STL import and export use the document unit', async () => {
  const { importMeshFile } = await import('../src/exchange/meshImport')
  previewWorkerRun.mockImplementation((job, options) =>
    job.kind === 'meshImport'
      ? importMeshFile(job.fileName, job.input, job.options, options.onProgress)
      : job.kind === 'meshExport'
        ? Promise.resolve({ data: new Uint8Array(1), mimeType: 'model/stl', extension: 'stl' })
        : undefined,
  )
  const ui = await mount({ initialDocument: { ...meshExportSeed(), units: 'in' } })
  const facet = (a: number[], b: number[], c: number[]) =>
    `facet normal 0 0 0\nouter loop\nvertex ${a.join(' ')}\nvertex ${b.join(' ')}\nvertex ${c.join(' ')}\nendloop\nendfacet`
  const o = [0, 0, 0],
    x = [1, 0, 0],
    y = [0, 1, 0],
    z = [0, 0, 1]
  const stl = `solid t\n${[facet(o, y, x), facet(o, x, z), facet(o, z, y), facet(x, y, z)].join('\n')}\nendsolid t\n`
  const bytes = new TextEncoder().encode(stl)
  const input = ui.all().find(n => n.tag === 'input' && n.props.type === 'file' && n.props.accept?.includes('.stl'))!
  await input.props.onChange({
    target: { files: [{ name: 'tet.stl', arrayBuffer: async () => bytes.buffer }], value: 'tet.stl' },
  })
  await flushClearance()
  const tet = ui.doc().bodies.at(-1)!
  expect(tet.name).toBe('tet')
  expect(Math.max(...Array.from(tet.mesh.positions))).toBeCloseTo(25.4, 9)
  await vi.waitFor(() => expect(ui.all().some(n => n.tag === 'button' && n.props['aria-label'] === 'Cube')).toBe(true))
  await ui.click('Cube')
  const cube = ui.doc().bodies.find(b => b.name === 'Cube')!
  await ui.click('Download')
  const job = previewWorkerRun.mock.calls.map(c => c[0]).find(j => j.kind === 'meshExport')!
  expect(job.target).toBe('stl_binary')
  expect(job.options).toEqual({ unit: 'in' })
  const { exportMesh } = await import('../src/exchange/meshConvert')
  const written = await exportMesh(job.mesh, 'stl_binary', job.options)
  const data = new DataView(new Uint8Array(written.data as Uint8Array).buffer)
  const largestX = Math.max(
    ...Array.from({ length: data.getUint32(80, true) }, (_, t) => data.getFloat32(84 + 50 * t + 12, true)),
  )
  const cubeX = Array.from(cube.mesh.positions as Float64Array).filter((_, i) => i % 3 === 0)
  expect(largestX).toBeCloseTo(Math.max(...cubeX) / 25.4, 6)
})

it('N5 sketch dimension labels show the document unit', async () => {
  const ui = await mount({
    initialDocument: {
      version: 1,
      units: 'cm',
      bodies: [],
      sketches: [
        {
          id: 'line',
          name: 'Line',
          closed: false,
          points: [
            [0, 0],
            [25, 0],
          ],
          dimensions: [{ kind: 'length', a: 0, b: 1 }],
        },
      ],
    },
  })
  const svg = ui.all().find(n => n.tag === 'svg' && n.props['aria-label'] === '2D sketch canvas')!
  expect(ui.all(svg).some(n => n.tag === 'text' && ui.text(n) === '2.50 cm')).toBe(true)
})

describe('retained CAD bodies', () => {
  const roof = (name: string, z: number) => ({
    id: name,
    name,
    segmentsU: 4,
    segmentsV: 4,
    surface: {
      degreeU: 1,
      degreeV: 1,
      knotsU: [0, 0, 1, 1],
      knotsV: [0, 0, 1, 1],
      weights: [
        [1, 1],
        [1, 1],
      ],
      controlPoints: [0, 4].map(x => [0, 4].map(y => [x, y, z])),
    },
  })
  const freeStepFile = readFileSync('crates/cad-step/tests/fixtures/nurbs-wire-ap242.step', 'utf8')
  function readLooseStep(ui: Awaited<ReturnType<typeof mount>>, text: string) {
    const input = ui
      .all()
      .find(n => n.tag === 'input' && n.props['data-testid'] === 'solid-step-input' && n.props.accept === '.step,.stp')!
    const target = { files: [{ size: Buffer.byteLength(text), text: async () => text }], value: 'free.step' }
    return input.props.onChange({ target })
  }

  it.each(['curves', 'surfaces'])(
    'N4 candidate imports loose %s and exports the selected STEP geometry as an undoable edit',
    async family => {
      resetWorkers()
      const { exportStepSplines, importStepSplines } = await import('../src/kernel/cadStepSplines')
      const helpers = await import('../src/features/directModeler/helpers')
      const text =
        family === 'curves'
          ? freeStepFile
          : exportStepSplines(
              {
                kind: 'surfaces',
                surfaces: [roof('Original', 2).surface],
              },
              'cm',
            ).text
      const ui = await mount({ locale: 'en' }, JSON.stringify({ version: 1, units: 'in', sketches: [], bodies: [] }))
      await settle()
      const initial = ui.doc()
      await readLooseStep(ui, text)
      await settle()
      const after = ui.doc()
      expect(
        after[family as 'curves' | 'surfaces'],
        ui
          .all()
          .filter(n => n.props.role === 'alert')
          .map(ui.text)
          .join(' '),
      ).toHaveLength(1)
      expect(after.bodies).toHaveLength(0)
      expect(after.units).toBe('in')
      const send = vi.spyOn(helpers, 'download').mockImplementation(() => {})
      try {
        const control = ui.button('Export selected NURBS ' + family + ' to STEP')
        expect(control.props.disabled).toBeFalsy()
        await control.props.onClick({})
        await vi.waitFor(() => expect(send).toHaveBeenCalledTimes(1), { timeout: 15000 })
        const [contents, name] = send.mock.calls[0]!
        expect(name).toBe('nurbs-' + family + '.step')
        const read = importStepSplines(contents)
        expect(read.report).toMatchObject({ kind: family, mmPerUnit: 25.4, solid: false })
        expect(read.geometry).toEqual(importStepSplines(text).geometry)
        expect(ui.doc()).toEqual(after)
      } finally {
        send.mockRestore()
      }
      await ui.click('↶')
      await settle()
      expect(ui.doc()).toEqual(initial)
      await ui.click('↷')
      await settle()
      expect(ui.doc()).toEqual(after)
    },
  )

  it('N4 candidate aborts a loose STEP import and accepts a fresh request', async () => {
    resetWorkers()
    const client = await import('../src/kernel/retainedCadClient')
    const ui = await mount({ locale: 'en' }, JSON.stringify({ version: 1, sketches: [], bodies: [] }))
    await settle()
    const initial = ui.doc()
    let signal: AbortSignal | undefined
    const spy = vi.spyOn(client, 'importStepInWorker').mockImplementationOnce((_text, _document, options) => {
      const s = (signal = options!.signal!)
      return new Promise((_, reject) => s.addEventListener('abort', () => reject(s.reason), { once: true }))
    })
    try {
      const importing = readLooseStep(ui, freeStepFile)
      await vi.waitFor(
        () =>
          expect(
            signal?.aborted,
            ui
              .all()
              .filter(n => n.props.role === 'alert')
              .map(ui.text)
              .join(' '),
          ).toBe(false),
        { timeout: 10000 },
      )
      await ui.click('Cancel import')
      await importing
      await settle()
      expect(signal!.aborted).toBe(true)
      expect(ui.doc()).toEqual(initial)
      expect(ui.button('Import STEP').props.disabled).toBeFalsy()
    } finally {
      spy.mockRestore()
    }
    await readLooseStep(ui, freeStepFile)
    await settle()
    expect(ui.doc().curves).toHaveLength(1)
  })
  it.each([true, false])('N4 candidate adds a retained surface body with app undo (two inputs %s)', async pair => {
    await import('../src/components/SurfaceBodyPanel.svt')
    resetWorkers()
    const surfaces = [roof('Roof A', 3), roof('Roof B', 2)]
    const ui = await mount({ locale: 'en' }, JSON.stringify({ version: 1, sketches: [], bodies: [], surfaces }))
    await ui.click('Roof A')
    if (pair) await ui.click('Roof B', true)
    await settle()
    const initial = ui.doc()
    const press = async (name: string) => {
      const control = ui.all().find(n => n.props['data-testid'] === 'surface-body-' + name)
      if (!control) throw Error('Missing surface body ' + name + ' in ' + ui.text(ui.all()[0]).slice(-1500))
      expect(control.props.disabled).toBeFalsy()
      control.props.onClick({})
      await settle()
    }
    await press('open')
    await press('preview')
    const wire = () => ui.all().find(n => n.props['data-diagnostic'] === 'surface-body-preview')
    const waitForPreview = () =>
      vi.waitFor(
        () => {
          expect(wire(), ui.text(ui.all()[0]).slice(-1500)).toBeDefined()
          expect(ui.text(ui.all()[0])).not.toContain('Checking geometry…')
        },
        { timeout: 10000 },
      )
    await waitForPreview()
    expect(ui.doc()).toEqual(initial)
    await press('open')
    expect(wire()).toBeUndefined()
    expect(ui.doc()).toEqual(initial)
    await press('open')
    await press('preview')
    await waitForPreview()
    await press('apply')
    await vi.waitFor(() => expect(ui.doc().bodies).toHaveLength(1), { timeout: 10000 })
    const current = ui.doc()
    expect(current.bodies).toHaveLength(1)
    expect(current.bodies[0]?.brep?.shells[0]?.closed).toBe(true)
    expect(current.bodies[0]?.brep?.faces).toHaveLength(6)
    expect(current.surfaces).toEqual(initial.surfaces)
    expect(wire()).toBeUndefined()
    await ui.click('↶')
    await settle()
    expect(ui.doc()).toEqual(initial)
    await ui.click('↷')
    await settle()
    expect(ui.doc()).toEqual(current)
  })
  it('N4 candidate shell edits the chosen B-rep without leaking a cancelled preview', async () => {
    await import('../src/components/ShellOpeningControls.svt')
    resetWorkers()
    const ui = await mount({ locale: 'en' })
    await ui.click('Box')
    await settle()
    const original = ui.doc().bodies.at(-1)!
    const shell = ui.commands().find(c => c.id === 'shell')!
    expect(shell.enabled).not.toBe(false)
    await ui.click(shell.label)
    await settle()
    expect(ui.text(ui.all()[0])).toContain('Closed cavity')
    await ui.click('Outward')
    await ui.click('Open')
    await settle()
    expect(ui.text(ui.all()[0])).toContain('Close all')
    await commandKey(ui, 'Escape')
    expect(ui.doc().bodies.find(b => b.id === original.id)).toEqual(original)
    await ui.click(shell.label)
    await settle()
    expect(ui.text(ui.all()[0])).toContain('Closed cavity')
    expect(ui.button('Inward').props['aria-pressed']).toBeTruthy()
    await ui.click('Open')
    await settle()
    expect(ui.button('Apply · Enter').props.disabled).toBeFalsy()
    await ui.click('Apply · Enter')
    await settle()
    const hollow = ui.doc().bodies.find(b => b.id === original.id)!
    expect(hollow.brep!.faces.length).toBeGreaterThan(original.brep!.faces.length)
    expect(hollow.brep!.shells).toHaveLength(1)
    expect(hollow.brep!.shells[0]!.closed).toBe(true)
    await ui.click('↶')
    expect(ui.doc().bodies.find(b => b.id === original.id)).toEqual(original)
    await ui.click('↷')
    expect(ui.doc().bodies.find(b => b.id === original.id)).toEqual(hollow)
  })
})

describe('retained CAD bodies', () => {
  it('N4 candidate previews and resets an annotated AP242 copy without changing the active bodies', async () => {
    await import('../src/components/StepPmiPanel.svt')
    resetWorkers()
    const ui = await mount({ locale: 'en' }, JSON.stringify({ version: 1, sketches: [], bodies: [] }))
    const before = ui.doc(),
      text = readFileSync('crates/cad-step/tests/fixtures/curved-bracket-ap242.step', 'utf8')
    const find = (id: string) => ui.all().find(n => n.props['data-testid'] === 'pmi-' + id)
    const state = () => ui.text(ui.all()[0]).slice(0, 1800)
    const wait = (id: string) => vi.waitFor(() => expect(!!find(id), state()).toBe(true), { timeout: 20000 })
    const press = async (id: string) => {
      const button = find(id)!
      expect(button.props.disabled, state()).toBeFalsy()
      await button.props.onClick({})
      await settle()
    }
    await wait('input')
    const target = {
      value: 'external.step',
      files: [{ name: 'external.step', size: text.length, text: async () => text }],
    }
    find('input')!.props.onChange({ target })
    await wait('projection')
    expect(target.value).toBe('')
    const face = ui.all().find(t => t.tag === 'path' && Number(t.props['data-face']) === 8)
    expect(!!face, state()).toBe(true)
    await face!.props.onClick({})
    await settle()
    await press('annotate')
    await wait('save')
    await press('propose')
    await wait('draw')
    await press('draw')
    await vi.waitFor(
      () =>
        expect(
          ui.all(find('projection')!).some(n => n.tag === 'polyline'),
          state(),
        ).toBe(true),
      { timeout: 20000 },
    )
    expect(ui.doc()).toEqual(before)
    await press('reset')
    expect(!!find('save')).toBe(false)
    expect(ui.all(find('projection')!).some(n => n.tag === 'polyline')).toBe(false)
    expect(ui.doc()).toEqual(before)
  }, 90000)
})

describe('retained CAD bodies', () => {
  it('N4 candidate reopens a blend revision, blocks stale previews and commits a single undo step', async () => {
    await import('../src/components/RetainedFeaturePanel.svt')
    resetWorkers()
    const ui = await mount({ locale: 'en' }, JSON.stringify({ version: 1, sketches: [], bodies: [], units: 'cm' }))
    const item = (key: string) => ui.all().find(n => n.props['data-testid'] === 'feature-' + key)
    const press = async (key: string) => {
      const b = item(key)
      if (!b) throw Error('Missing feature ' + key + ' in ' + ui.text(ui.all()[0]).slice(0, 1600))
      expect(b.props.disabled).toBeFalsy()
      b.props.onClick({})
      await settle()
    }
    const waitFor = async (key: string) =>
      vi.waitFor(() => expect(item(key), ui.text(ui.all()[0]).slice(0, 1600)).toBeDefined(), { timeout: 60000 })
    const wire = () => ui.all().find(n => n.props['data-diagnostic'] === 'retained-feature-preview')
    const change = async (value: string) => {
      item('radius-0')!.props['onUpdate:modelValue'](value)
      await settle()
    }
    await waitFor('open')
    await press('open')
    await press('preview')
    await waitFor('report')
    expect(wire()).toBeDefined()
    expect(ui.doc().bodies).toHaveLength(0)
    await change('10deg')
    expect(item('apply')).toBeUndefined()
    expect(item('preview')!.props.disabled).toBe(true)
    expect(wire()).toBeUndefined()
    await change('0.7cm')
    await press('preview')
    await waitFor('report')
    expect(ui.text(item('report')!)).toContain('48')
    await press('apply')
    await vi.waitFor(() => expect(ui.doc().bodies).toHaveLength(1), { timeout: 60000 })
    const first = ui.doc().bodies[0]!
    expect(first.brep?.faces).toHaveLength(48)
    expect(first.featureHistory?.cursor).toBe(0)
    expect(wire()).toBeUndefined()
    await waitFor('mode')
    expect(item('mode')!.props.value).toBe('edit')
    await change('2mm')
    await press('preview')
    await waitFor('report')
    await press('cancel')
    expect(wire()).toBeUndefined()
    expect(ui.doc().bodies[0]!.featureHistory?.cursor).toBe(0)
    await press('preview')
    await waitFor('report')
    await press('apply')
    await vi.waitFor(() => expect(ui.doc().bodies[0]!.featureHistory?.cursor).toBe(1), { timeout: 60000 })
    expect(ui.doc().bodies).toHaveLength(1)
    expect(ui.doc().bodies[0]!.id).toBe(first.id)
    const h = ui.doc().bodies[0]!.featureHistory!
    expect(h.kind === 'ridge' && h.revisions[1]!.radiiMm[0]).toBe(2)
    await ui.click('↶')
    await settle()
    expect(ui.doc().bodies[0]!.featureHistory).toEqual(first.featureHistory)
    await ui.click('↷')
    await settle()
    expect(ui.doc().bodies[0]!.featureHistory).toEqual(h)
    await press('prev')
    expect(item('next')!.props.disabled).toBeFalsy()
    expect(item('apply')).toBeUndefined()
  }, 240000)
})

describe('retained CAD bodies', () => {
  it('N4 candidate cancels a pending bore and revises the two mouths independently', async () => {
    await import('../src/components/RetainedFeaturePanel.svt')
    const client = await import('../src/kernel/retainedCadClient')
    resetWorkers()
    const ui = await mount({ locale: 'en' }, JSON.stringify({ version: 1, sketches: [], bodies: [], units: 'in' }))
    const item = (key: string) => ui.all().find(n => n.props['data-testid'] === 'feature-' + key)
    const waitFor = async (key: string) =>
      vi.waitFor(() => expect(item(key), ui.text(ui.all()[0]).slice(0, 1600)).toBeDefined(), { timeout: 60000 })
    const press = async (key: string) => {
      const b = item(key)!
      expect(b.props.disabled).toBeFalsy()
      b.props.onClick({})
      await settle()
    }
    const select = async (key: string, value: string) => {
      item(key)!.props.onChange({ target: { value } })
      await settle()
    }
    await waitFor('open')
    await press('open')
    await select('mode', 'sleeve')
    let signal: AbortSignal | undefined
    const spy = vi.spyOn(client, 'retainedFeatureInWorker').mockImplementationOnce((_r, s) => {
      signal = s
      return new Promise((_, reject) => s!.addEventListener('abort', () => reject(s!.reason), { once: true }))
    })
    try {
      await press('preview')
      await waitFor('cancel')
      expect(signal?.aborted).toBe(false)
      await press('cancel')
      expect(signal?.aborted).toBe(true)
      expect(item('apply')).toBeUndefined()
      expect(ui.doc().bodies).toHaveLength(0)
    } finally {
      spy.mockRestore()
    }
    await select('end-1', 'counterbore')
    item('end-radius-1')!.props['onUpdate:modelValue']('0.25in')
    item('channel')!.props.onChange({ target: { checked: true } })
    await settle()
    await press('preview')
    await waitFor('report')
    await press('apply')
    await vi.waitFor(() => expect(ui.doc().bodies).toHaveLength(1), { timeout: 30000 })
    const first = ui.doc().bodies[0]!
    expect(first.brep!.shells).toHaveLength(2)
    const h = first.featureHistory!
    expect(h.kind === 'bore' && h.revisions[0]!.ends).toMatchObject([
      { kind: 'round', radiusMm: 0.75 },
      { kind: 'counterbore', radiusMm: 6.35 },
    ])
    expect(item('mode')!.props.value).toBe('edit')
    await select('end-0', 'sharp')
    await press('preview')
    await waitFor('report')
    await press('apply')
    await vi.waitFor(() => expect(ui.doc().bodies[0]!.featureHistory?.cursor).toBe(1), { timeout: 30000 })
    const next = ui.doc().bodies[0]!.featureHistory!
    expect(next.kind === 'bore' && next.revisions[1]!.ends).toMatchObject([
      { kind: 'sharp' },
      { kind: 'counterbore', radiusMm: 6.35 },
    ])
    expect(ui.doc().bodies[0]!.id).toBe(first.id)
  }, 240000)
})

describe('retained CAD bodies', () => {
  async function directPanel() {
    await import('../src/components/DirectEditPanel.svt')
    resetWorkers()
    const ui = await mount({ locale: 'en' }, JSON.stringify({ version: 1, sketches: [], bodies: [], units: 'cm' }))
    const item = (k: string) => ui.all().find(n => n.props['data-testid'] === 'direct-' + k)
    const wait = async (k: string) =>
      vi.waitFor(() => expect(item(k), item('error') ? ui.text(item('error')!) : 'Missing ' + k).toBeDefined(), {
        timeout: 45000,
      })
    const press = async (k: string) => {
      const button = item(k)
      if (!button) throw Error('Missing ' + k + ' in ' + ui.text(ui.all()[0]).slice(0, 1200))
      expect(button.props.disabled, k).toBeFalsy()
      button.props.onClick({})
      await settle()
    }
    const choose = async (k: string, value: string) => {
      item(k)!.props.onChange({ target: { value } })
      await settle()
    }
    const enter = async (k: string, value: string) => {
      item(k)!.props['onUpdate:modelValue'](value)
      await settle()
    }
    const current = () => ui.doc().bodies[0]?.directJournal
    const apply = async (index: number) => {
      await wait('apply')
      await press('apply')
      await vi.waitFor(() => expect(current()?.cursor).toBe(index), { timeout: 45000 })
      await settle()
    }
    await wait('open')
    await press('open')
    return { ui, item, press, choose, enter, wait, apply, current }
  }

  it('N4 candidate edits inner and outer sleeve radii and restores both application and operation history', async () => {
    const { ui, item, press, choose, enter, wait, apply, current } = await directPanel()
    const wire = () => ui.all().find(n => n.props['data-diagnostic'] === 'direct-edit-preview')
    await choose('mode', 'tube')
    await press('preview')
    await apply(0)
    expect(item('mode')!.props.value).toBe('selected')
    const id = ui.doc().bodies[0]!.id
    await choose('kind', 'replace')
    await press('highlight')
    await vi.waitFor(() => expect(wire()).toBeDefined(), { timeout: 45000 })
    expect(item('apply')).toBeUndefined()
    await enter('outer', '2.1cm')
    await enter('inner', '0.8cm')
    await press('preview')
    await wait('apply')
    expect(current()?.cursor).toBe(0)
    await enter('inner', '25deg')
    expect(item('preview')!.props.disabled).toBe(true)
    expect(wire()).toBeUndefined()
    await enter('inner', '8mm')
    await press('preview')
    await apply(1)
    expect(ui.doc().bodies).toHaveLength(1)
    expect(ui.doc().bodies[0]!.id).toBe(id)
    expect(current()!.events[0]!.change).toMatchObject({
      type: 'append',
      edit: { kind: 'replace', target: { kind: 'tube', innerMm: 8, outerMm: 21 } },
    })
    await press('revise-0')
    await enter('outer', '17mm')
    await press('preview')
    await apply(2)
    expect(current()!.events[1]!.change).toMatchObject({ type: 'revise', edit: { target: { outerMm: 17 } } })
    await press('undo')
    await wait('apply')
    await press('cancel')
    expect(current()!.cursor).toBe(2)
    await press('undo')
    await apply(1)
    expect(current()!.events.length).toBe(2)
    await press('redo')
    await apply(2)
    await press('suppress-0')
    await apply(3)
    expect(current()!.events[2]!.change).toMatchObject({ type: 'suppress', suppressed: true })
    await ui.click('↶')
    await vi.waitFor(() => expect(current()!.cursor).toBe(2))
    await ui.click('↷')
    await vi.waitFor(() => expect(current()!.cursor).toBe(3))
  }, 300000)

  it('N4 candidate shows cylinder diameter, edits it through a signed half-offset and drives undo/redo', async () => {
    const { ui, item, press, choose, wait, apply, current } = await directPanel()
    await choose('mode', 'tube')
    await press('preview')
    await apply(0)
    const inner = () => ui.doc().bodies[0]!.brep!.faces.findIndex(face => cylindricalDiameter(face.surface) === 12)
    const seen = () => ui.doc().bodies[0]!.brep!.faces.map(face => cylindricalDiameter(face.surface))
    expect(inner()).toBeGreaterThanOrEqual(0)
    await choose('kind', 'offset')
    item('selection')!.props.onInput({ target: { value: String(inner() + 1) } })
    await settle()
    const diameter = () => item('diameter')
    expect(diameter()).toBeDefined()
    diameter()!.props['onUpdate:modelValue']('1.4cm')
    await settle()
    await press('preview')
    await wait('apply')
    expect(ui.all().find(n => n.props['data-testid'] === 'direct-driven')).toBeDefined()
    await apply(1)
    expect(current()!.events[0]!.change).toMatchObject({ type: 'append', edit: { kind: 'offset', distanceMm: 1 } })
    const count = (target: number) =>
      seen().filter(value => value !== undefined && Math.abs(value - target) < 1e-6).length
    expect(count(14)).toBe(4)
    expect(count(22)).toBe(4)
    await press('undo')
    await apply(0)
    expect(count(12)).toBe(4)
    expect(count(20)).toBe(4)
    await press('redo')
    await apply(1)
    expect(count(14)).toBe(4)
  }, 240000)

  it('N4 candidate removes a recognized fillet after preview and protects the producer in the tree', async () => {
    const { ui, item, press, choose, wait, apply, current } = await directPanel()
    await press('preview')
    await apply(0)
    await choose('kind', 'fillet')
    await press('preview')
    await apply(1)
    expect(ui.doc().bodies[0]!.brep!.faces.length).toBe(7)
    await press('recognize')
    await wait('erase-0')
    expect(item('apply')).toBeUndefined()
    await press('erase-0')
    await apply(2)
    expect(current()!.events[1]!.change).toMatchObject({
      dependsOn: ['op1'],
      edit: { kind: 'remove', feature: 'fillet' },
    })
    expect(ui.doc().bodies[0]!.brep!.faces.length).toBe(6)
    expect(item('remove-0')!.props.disabled).toBe(true)
    expect(item('up-1')!.props.disabled).toBe(true)
    await press('suppress-0')
    await apply(3)
    expect(ui.text(item('tree')!)).toContain('Skipped dependency')
  }, 240000)
  it('N4 candidate moves a sun gear pole in document units, revises the flank and recovers the original', async () => {
    const { ui, item, press, choose, enter, wait, apply, current } = await directPanel()
    await choose('mode', 'gear')
    await press('preview')
    await apply(0)
    const sun = ui.doc().bodies[0]!
    expect(sun.brep!.faces.length).toBe(418)
    await choose('kind', 'tooth')
    await enter('tooth-X', '2deg')
    expect(item('preview')!.props.disabled).toBe(true)
    await enter('tooth-X', '0.0001cm')
    await enter('tooth-Y', '-0.0005mm')
    await press('preview')
    await wait('tooth-position')
    expect(current()?.cursor).toBe(0)
    await apply(1)
    const updated = ui.doc().bodies[0]!
    expect(updated.id).toBe(sun.id)
    expect(updated.brep!.topologyIds).toEqual(sun.brep!.topologyIds)
    expect(current()!.events[0]!.change).toMatchObject({
      type: 'append',
      edit: {
        kind: 'tooth',
        flank: 0,
        pole: 2,
        offsetMm: [0.001, -0.0005],
        preserveTangents: true,
        gear: { teeth: 32, bore: 44 },
      },
    })
    expect(updated.brep!.edges[1]).not.toEqual(sun.brep!.edges[1])
    expect(updated.brep!.edges[7]).toEqual(sun.brep!.edges[7])
    await press('revise-0')
    await enter('tooth-X', '0.002mm')
    await press('preview')
    await apply(2)
    expect(current()!.events[1]!.change).toMatchObject({ type: 'revise', edit: { offsetMm: [0.002, -0.0005] } })
    await press('undo')
    await apply(1)
    expect(ui.doc().bodies[0]!.brep!.edges[1]).toEqual(updated.brep!.edges[1])
    await press('undo')
    await apply(0)
    expect(ui.doc().bodies[0]!.brep!.edges[1]).toEqual(sun.brep!.edges[1])
  }, 600000)
  it('N4 candidate cuts a blind grid, edits its two skins, then restores the original pockets', async () => {
    const { ui, item, press, choose, enter, wait, apply, current } = await directPanel()
    await choose('mode', 'block')
    await press('preview')
    await apply(0)
    await choose('kind', 'lighten')
    await enter('cell-ribMm', '-1mm')
    expect(item('preview')!.props.disabled).toBe(true)
    await enter('cell-ribMm', '1.5mm')
    await enter('cell-cellMm', '2cm')
    await enter('cell-bottomMm', '2mm')
    await press('preview')
    await wait('cuts')
    expect(ui.doc().bodies[0]!.brep!.faces.length).toBe(6)
    await apply(1)
    expect(ui.doc().bodies[0]!.brep!.faces.length).toBe(26)
    expect(current()!.events[0]!.change).toMatchObject({ edit: { kind: 'lighten', cellMm: 20, bottomMm: 2, topMm: 0 } })
    await press('revise-0')
    await enter('cell-topMm', '0.3cm')
    await press('preview')
    await apply(2)
    expect(ui.doc().bodies[0]!.brep!.bodies[0]!.innerShells.length).toBe(4)
    await press('undo')
    await apply(1)
    expect(ui.doc().bodies[0]!.brep!.bodies[0]!.innerShells.length).toBe(0)
  }, 240000)
  it('N4 candidate drills a hole, moves the face below it and then changes the hole itself', async () => {
    const { ui, item, press, choose, enter, apply, current } = await directPanel()
    const box = () => ui.doc().bodies[0]!.brep!
    await choose('mode', 'block')
    await press('preview')
    await apply(0)
    const top = box().faces.findIndex(f => f.surface.controlPoints.flat().every(p => p[2] === 20))
    await choose('kind', 'offset')
    item('selection')!.props.onInput({ target: { value: String(top + 1) } })
    await settle()
    await enter('distance', '5mm')
    await press('preview')
    await apply(1)
    await choose('kind', 'hole')
    const raised = box().faces.findIndex(f => f.surface.controlPoints.flat().every(p => p[2] === 25))
    item('selection')!.props.onInput({ target: { value: String(raised + 1) } })
    await settle()
    await enter('hole-diameterMm', '-1mm')
    expect(item('preview')!.props.disabled).toBe(true)
    await enter('hole-diameterMm', '0.8cm')
    await enter('hole-head', 'countersink')
    await enter('hole-headDiameterMm', '14mm')
    await press('preview')
    await apply(2)
    expect(current()!.events[1]!.change).toMatchObject({
      edit: {
        kind: 'hole',
        through: true,
        head: 'countersink',
        diameterMm: 8,
        headDiameterMm: 14,
        centerMm: [20, 15, 25],
      },
    })
    const faces = box().faces.length
    await press('revise-0')
    await enter('distance', '10mm')
    await press('preview')
    await apply(3)
    expect(box().faces.length).toBe(faces)
    expect(Math.max(...box().vertices.map(v => v.point[2]))).toBeCloseTo(30, 9)
    expect(current()!.events[2]!.change).toMatchObject({ type: 'revise', dependents: [{ id: 'op2' }] })
    await press('revise-1')
    await enter('hole-head', 'none')
    await press('preview')
    await apply(4)
    expect(box().faces.length).toBeLessThan(faces)
    await press('undo')
    await apply(3)
    expect(box().faces.length).toBe(faces)
  }, 240000)
  it('N4 candidate threads a hole as a designation, then models its turns and follows a thicker base', async () => {
    const { ui, item, press, choose, enter, apply, current } = await directPanel()
    const box = () => ui.doc().bodies[0]!.brep!
    const pick = async (z: number) => {
      const face = box().faces.findIndex(f => f.surface.controlPoints.flat().every(p => p[2] === z))
      item('selection')!.props.onInput({ target: { value: String(face + 1) } })
      await settle()
    }
    await choose('mode', 'block')
    await press('preview')
    await apply(0)
    await choose('kind', 'offset')
    await pick(20)
    await enter('distance', '-10mm')
    await press('preview')
    await apply(1)
    await choose('kind', 'hole')
    await pick(10)
    await enter('hole-diameterMm', '7mm')
    await choose('thread-form', 'designation')
    item('thread-full')!.props.onChange({ target: { checked: false } })
    await settle()
    // The thread is longer than the plate: refused without a change of the body.
    await enter('thread-depth', '12mm')
    await press('preview')
    await vi.waitFor(() => expect(item('error')).toBeDefined(), { timeout: 45000 })
    await enter('thread-depth', '5mm')
    await press('preview')
    await vi.waitFor(() => expect(ui.text(item('thread')!)).toContain('M8×1.25 · Turns · 4 · Length · 0.5 cm'), {
      timeout: 45000,
    })
    await apply(2)
    const plain = box().faces.length
    expect(current()!.events[1]!.change).toMatchObject({
      edit: { diameterMm: 6.75, thread: { form: 'designation', diameterMm: 8, pitchMm: 1.25, depthMm: 5 } },
    })
    await press('revise-1')
    await choose('thread-form', 'modeled')
    item('thread-full')!.props.onChange({ target: { checked: true } })
    await settle()
    expect(
      ui
        .all(item('hole-head')!)
        .filter(x => x.tag === 'option')
        .map(x => x.props.value),
    ).toEqual(['none', 'counterbore', 'countersink'])
    await press('preview')
    await apply(3)
    const turns = box().faces.length
    expect(turns).toBeGreaterThan(plain + 100)
    await press('revise-0')
    await enter('distance', '-5mm')
    await press('preview')
    await apply(4)
    expect(box().faces.length).toBeGreaterThan(turns + 50)
    await press('undo')
    await apply(3)
    expect(box().faces.length).toBe(turns)
    await press('revise-1')
    await choose('thread-starts', '2')
    await press('preview')
    await vi.waitFor(() => expect(ui.text(item('thread')!)).toContain('M8×Ph2.5P1.25 · Turns · 4'), { timeout: 45000 })
    await choose('thread-starts', '1')
    await press('preview')
    await vi.waitFor(() => expect(ui.text(item('thread')!)).toContain('M8×1.25 · Turns · 8'), { timeout: 45000 })
  }, 240000)
  it('N4 candidate edits simultaneous Bernstein edge laws in document units and revises their common step', async () => {
    const { ui, item, press, choose, enter, wait, apply, current } = await directPanel()
    await choose('mode', 'block')
    await press('preview')
    await apply(0)
    await choose('kind', 'blend')
    await enter('blend-size-0-0-0', '0.1cm')
    await enter('blend-size-0-0-1', '2mm')
    await press('blend-more-0-0')
    await enter('blend-size-0-0-2', '0.15cm')
    await press('blend-add')
    await choose('blend-kind-1', 'g3')
    expect(item('blend-face-1')).toBeDefined()
    await enter('blend-size-1-1-0', '-1mm')
    expect(item('preview')!.props.disabled).toBe(true)
    await enter('blend-size-1-1-0', '1.5mm')
    await press('preview')
    await wait('blend-volume')
    expect(ui.doc().bodies[0]!.brep!.faces.length).toBe(6)
    await apply(1)
    expect(ui.doc().bodies[0]!.brep!.faces.length).toBe(8)
    expect(current()!.events[0]!.change).toMatchObject({
      edit: {
        kind: 'blend',
        edges: [
          { kind: 'round', edge: expect.stringMatching(/^e:/), radiiMm: [1, 2, 1.5] },
          { kind: 'g3', edge: expect.stringMatching(/^e:/), face: expect.stringMatching(/^f:/), otherMm: [1.5, 1] },
        ],
      },
    })
    await press('revise-0')
    expect(item('blend-add')).toBeUndefined()
    await enter('blend-size-0-0-1', '0.25cm')
    await press('preview')
    await apply(2)
    await press('undo')
    await apply(1)
    expect(current()!.events[1]!.change).toMatchObject({
      type: 'revise',
      edit: { kind: 'blend', edges: [{ radiiMm: [1, 2.5, 1.5] }, { kind: 'g3' }] },
    })
  }, 240000)
  it('N4 candidate validates the displayed face numbers and restores the cylinder after merging a complete grid', async () => {
    const { ui, item, press, choose, wait, apply, current } = await directPanel()
    const faces = async (value: string) => {
      item('grid-faces')!.props.onInput({ target: { value } })
      await settle()
    }
    await choose('mode', 'cylinder')
    await press('preview')
    await apply(0)
    const initial = ui.doc().bodies[0]!.brep!
    expect(initial.faces.length).toBe(6)
    await choose('kind', 'merge-grid')
    for (const bad of ['0,1', '1-4,2', '3-1', '1-99', '1']) {
      await faces(bad)
      expect(item('preview')!.props.disabled).toBe(true)
    }
    await faces('1–3, 4')
    await press('highlight')
    await vi.waitFor(
      () => expect(ui.all().some(n => n.props['data-diagnostic'] === 'direct-edit-preview')).toBe(true),
      { timeout: 45000 },
    )
    expect(item('apply')).toBeUndefined()
    await press('preview')
    await wait('apply')
    expect(ui.doc().bodies[0]!.brep!.faces.length).toBe(6)
    await apply(1)
    expect(ui.doc().bodies[0]!.brep!.faces.length).toBe(3)
    expect(current()!.events[0]!.change).toMatchObject({
      edit: { kind: 'merge-grid', faceIds: initial.topologyIds!.faces.slice(0, 4) },
    })
    await press('undo')
    await apply(0)
    expect(ui.doc().bodies[0]!.brep!.faces.length).toBe(6)
    await press('redo')
    await apply(1)
    expect(ui.doc().bodies[0]!.brep!.faces.length).toBe(3)
  }, 240000)

  it('N4 candidate splits a face with explicit vertices and rejoins both child faces in the editor', async () => {
    const { ui, item, press, choose, wait, apply, current } = await directPanel()
    await choose('mode', 'block')
    await press('preview')
    await apply(0)
    await choose('kind', 'split-face')
    expect(item('vertex-0')!.props.value).not.toBe(item('vertex-1')!.props.value)
    await press('preview')
    await wait('apply')
    expect(ui.doc().bodies[0]!.brep!.faces.length).toBe(6)
    await apply(1)
    expect(ui.doc().bodies[0]!.brep!.faces.length).toBe(7)
    expect(current()!.events[0]!.change).toMatchObject({
      edit: { kind: 'split-face', vertices: [expect.stringMatching(/^v:/), expect.stringMatching(/^v:/)] },
    })
    await choose('kind', 'join-faces')
    await press('preview')
    await apply(2)
    expect(ui.doc().bodies[0]!.brep!.faces.length).toBe(6)
    expect(current()!.events[1]!.change).toMatchObject({ dependsOn: ['op1'] })
    await choose('kind', 'split-edge')
    expect(item('parameter')).toBeDefined()
    await press('preview')
    await apply(3)
    expect(ui.doc().bodies[0]!.brep!.edges.length).toBe(13)
    await choose('kind', 'join-edges')
    await press('preview')
    await apply(4)
    expect(ui.doc().bodies[0]!.brep!.edges.length).toBe(12)
    await press('undo')
    await apply(3)
    expect(ui.doc().bodies[0]!.brep!.edges.length).toBe(13)
  }, 240000)

  it('N4 candidate warns before a geometry-copy export of the shared M5 definition and cancel keeps the file', async () => {
    const { ui } = await directPanel()
    vi.stubGlobal('indexedDB', new IDBFactory())
    const text = readFileSync(resolve('tests/fixtures/m5-shared-assembly-ap214.step'), 'utf8')
    const input = ui
      .all()
      .find(n => n.tag === 'input' && n.props['data-testid'] === 'solid-step-input' && n.props.accept === '.step,.stp')!
    expect(input).toBeDefined()
    await input.props.onChange({
      target: { files: [{ size: Buffer.byteLength(text), text: async () => text }], value: 'm5.step' },
    })
    await vi.waitFor(() => expect(ui.doc().bodies).toHaveLength(2), { timeout: 60000 })
    expect(ui.doc().bodies[1]!.instance?.sourceId).toBe(ui.doc().bodies[0]!.id)
    const before = JSON.stringify(ui.doc())
    const exportButton = () => ui.all().find(n => n.props['data-testid'] === 'step-export-assembly')!
    expect(exportButton()).toBeDefined()

    const blobs: Blob[] = []
    let clicks = 0
    const anchor = { href: '', download: '', click: () => clicks++ }
    vi.stubGlobal('window', { document: { createElement: () => anchor } })
    vi.spyOn(URL, 'createObjectURL').mockImplementation(blob => {
      blobs.push(blob as Blob)
      return 'blob:step-export'
    })
    vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {})
    try {
      exportButton().props.onClick({})
      await vi.waitFor(() => expect(ui.all().some(n => n.props['data-step-loss'] === 'source-metadata')).toBe(true), {
        timeout: 45000,
      })
      const warning = ui.all().find(n => n.props['data-step-loss'] === 'source-metadata')!
      expect(ui.text(warning)).toContain('was not read from the source file')
      expect(ui.text(warning)).not.toContain('shared part')
      expect(clicks).toBe(0)
      ui.all()
        .find(n => n.props['data-testid'] === 'step-loss-cancel')!
        .props.onClick({})
      await nextTick()
      expect(ui.all().some(n => n.props['data-step-loss'] === 'source-metadata')).toBe(false)
      expect(clicks).toBe(0)
      expect(JSON.stringify(ui.doc())).toBe(before)

      exportButton().props.onClick({})
      await vi.waitFor(() => expect(ui.all().some(n => n.props['data-step-loss'] === 'source-metadata')).toBe(true), {
        timeout: 45000,
      })
      ui.all()
        .find(n => n.props['data-testid'] === 'step-loss-save')!
        .props.onClick({})
      await vi.waitFor(() => expect(clicks).toBe(1), { timeout: 60000 })
      expect(anchor.download).toBe('edited-scene.step')
      const exported = await blobs[0]!.text()
      expect((exported.match(/=MANIFOLD_SOLID_BREP\(/g) ?? []).length).toBe(1)
      expect((exported.match(/=NEXT_ASSEMBLY_USAGE_OCCURRENCE\(/g) ?? []).length).toBe(2)
      expect(JSON.stringify(ui.doc())).toBe(before)
    } finally {
      vi.restoreAllMocks()
      vi.unstubAllGlobals()
    }
  }, 240000)
})
