import { createRenderer, h, nextTick, ref } from 'svet'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

interface Task {
  resolve: (value: unknown) => void
  reject: (reason: unknown) => void
  job: { kind: string; options: Record<string, unknown> }
}
const state = vi.hoisted(() => ({ tasks: [] as Task[] }))
vi.mock('../src/kernel/solidPreviewWorker', () => ({
  createSolidPreviewWorker: () => ({
    cancel: vi.fn(),
    dispose: vi.fn(),
    run: (job: Task['job']) => new Promise((resolve, reject) => state.tasks.push({ resolve, reject, job })),
  }),
}))
import SurfaceBlendPanel from '../src/components/SurfaceBlendPanel.svt'
import SmoothBodyPanel from '../src/components/SmoothBodyPanel.svt'
import SurfaceDeviationCheck from '../src/components/SurfaceDeviationCheck.svt'

interface FakeNode {
  [extra: string]: unknown
  type: string
  text?: string
  children: FakeNode[]
  props: Record<string, unknown> & { onClick?: () => unknown }
  parent: FakeNode | null
}
const node = (type: string): FakeNode => ({
  type,
  children: [],
  props: {},
  parent: null,
  getRootNode: () => ({}),
  addEventListener() {},
  removeEventListener() {},
  setAttribute() {},
  removeAttribute() {},
  tagName: type.toUpperCase(),
  style: {},
  options: [],
})
const renderer = createRenderer<FakeNode, FakeNode>({
  createElement: node,
  createText: text => ({ ...node('#text'), text }),
  createComment: text => ({ ...node('#comment'), text }),
  setText: (n, t) => void (n.text = t),
  setElementText: (n, t) => void (n.text = t),
  parentNode: n => n.parent,
  nextSibling: n => {
    const all = n.parent?.children ?? []
    return all[all.indexOf(n) + 1] ?? null
  },
  insert(n, p, before) {
    n.parent = p
    const i = before ? p.children.indexOf(before) : -1
    p.children.splice(i < 0 ? p.children.length : i, 0, n)
  },
  remove(n) {
    n.parent?.children.splice(n.parent.children.indexOf(n), 1)
  },
  patchProp: (n, key, _old, value) => void (n.props[key] = value),
})

/** A flat unit square whose lower corner stands at `x`. */
const square = (x: number) => ({
  degreeU: 1,
  degreeV: 1,
  knotsU: [0, 0, 1, 1],
  knotsV: [0, 0, 1, 1],
  controlPoints: [0, 1].map(u => [0, 1].map(v => [x + u, v, 0])),
  weights: [
    [1, 1],
    [1, 1],
  ],
})
const pair = () => ref([square(0), square(3)] as [ReturnType<typeof square>, ReturnType<typeof square>])

function mounted(component: unknown, props: () => Record<string, unknown>) {
  const root = node('root')
  const app = renderer.createApp({ render: () => h(component as never, props()) })
  app.mount(root)
  const all = (n: FakeNode): FakeNode[] => [n, ...n.children.flatMap(all)]
  const text = (n = root) =>
    all(n)
      .map(x => x.text ?? '')
      .join(' ')
  const button = (name: string) => all(root).find(n => n.type === 'button' && text(n).includes(name))
  const press = async (name: string) => {
    void button(name)!.props.onClick!()
    await nextTick()
    await nextTick()
  }
  const settled = async () => {
    await nextTick()
    await nextTick()
  }
  return { app, all: () => all(root), text: () => text(), button, press, settled }
}

beforeEach(() => {
  state.tasks = []
  vi.stubGlobal('Document', class {})
  vi.stubGlobal('ShadowRoot', class {})
  vi.stubGlobal('HTMLInputElement', class {})
  vi.stubGlobal('document', { activeElement: null })
})
afterEach(() => vi.unstubAllGlobals())

it('measures two surfaces both ways, part by part, and drops the result after an edit', async () => {
  const surfaces = pair()
  const before = ref(false)
  const panel = mounted(SurfaceDeviationCheck, () => ({
    surfaces: surfaces.value,
    active: true,
    ru: false,
    before: before.value,
  }))
  try {
    await panel.press('Compare surfaces part by part')
    await panel.press('Measure')
    expect(state.tasks[0]!.job).toMatchObject({ kind: 'surfaceDeviation', options: { parts: 4 } })
    const way = (largest: number) => ({
      largest,
      rms: largest / 2,
      points: 289,
      at: [
        [1, 2, 3],
        [1, 2, 3 + largest],
      ],
      uv: [0, 0],
      regions: [[{ above: largest, below: 0, aside: 2 }]],
    })
    state.tasks[0]!.resolve({ there: way(0.25), back: way(0.5), continuousBound: false })
    await panel.settled()
    expect(panel.text()).toContain('A → B')
    expect(panel.text()).toContain('0.25')
    expect(panel.text()).toContain('0.5')
    before.value = true
    await panel.settled()
    expect(panel.text()).toContain('before → after')
    surfaces.value[1].controlPoints[1]![1]![2] = 1
    await panel.settled()
    expect(panel.text()).not.toContain('before → after')
  } finally {
    panel.app.unmount()
  }
})

it('creates a blend only when both seams are smooth and it does not fold', async () => {
  const surfaces = pair()
  const created = vi.fn()
  const panel = mounted(SurfaceBlendPanel, () => ({
    surfaces: surfaces.value,
    active: true,
    ru: false,
    onCreate: created,
  }))
  const patches = [square(1)]
  const good = { patches, quality: { gap: 0, angle: 0, curvature: 0 }, folds: false, accepted: true }
  try {
    await panel.press('Smooth G2 blend')
    await panel.press('Calculate')
    // The edges that face each other are found without a choice.
    expect(state.tasks[0]!.job).toMatchObject({
      kind: 'surfaceBlend',
      options: { boundaries: ['uMax', 'uMin'], reverse: false, tension: [1, 1] },
    })
    state.tasks[0]!.resolve({ ...good, folds: true, accepted: false })
    await panel.settled()
    expect(panel.text()).toContain('folds over itself')
    expect(panel.button('Create the blend')!.props.disabled).toBe(true)
    await panel.press('Calculate')
    state.tasks[1]!.reject(new Error('SURFACE_BLEND_EDGES'))
    await panel.settled()
    expect(panel.text()).toContain('The chosen edges')
    await panel.press('Calculate')
    state.tasks[2]!.resolve(good)
    await panel.settled()
    await panel.press('Create the blend')
    expect(created).toHaveBeenCalledExactlyOnceWith(patches)
  } finally {
    panel.app.unmount()
  }
})

it('offers a smooth body with its measured accuracy, and explains a refusal', async () => {
  const mesh = { positions: new Float64Array(9), indices: new Uint32Array([0, 1, 2]) }
  const add = vi.fn(async () => true)
  const panel = mounted(SmoothBodyPanel, () => ({ mesh, name: 'Part', active: true, ru: false, add }))
  const accuracy = { levels: 5, replacedCorners: 8, samples: 9, distanceMm: 0.02, normalDegrees: 1, seamDegrees: 3 }
  const brep = { faces: [1, 2, 3] }
  try {
    await panel.press('Smooth body from the mesh')
    await panel.press('Calculate')
    expect(state.tasks[0]!.job).toMatchObject({
      kind: 'smoothBody',
      options: { sharpDegrees: 180, maxDeviationMm: 0.01 },
    })
    state.tasks[0]!.reject(new Error('SMOOTH_BODY_OPEN: the mesh is not closed'))
    await panel.settled()
    expect(panel.text()).toContain('Close its holes first')
    await panel.press('Calculate')
    state.tasks[1]!.resolve({ brep, mesh, sharpEdges: 0, accuracy })
    await panel.settled()
    expect(panel.text()).toContain('Faces: 3')
    expect(panel.text()).toContain('is not reached')
    expect(panel.text()).toContain('more than 1°')
    await panel.press('Create the body')
    expect(add).toHaveBeenCalledWith({ brep, mesh }, 'Part (smooth)')
  } finally {
    panel.app.unmount()
  }
})
