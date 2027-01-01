import { createRenderer, h, nextTick, reactive } from 'svet'
import { afterEach, beforeEach, vi } from 'vitest'
import type { PhotoComparison } from '../../src/app/photogrammetry/measure'
import type { PhotoWorkerEvent } from '../../src/app/photogrammetry/workerProtocol'
import PhotogrammetryPanel from '../../src/features/PhotogrammetryPanel.svt'

/** The photo panel on a page without a browser. Importing this file sets it up for every test. */

/** The view looks along -Z of the reconstruction at the place set here, in units of the view. */
const view = vi.hoisted(() => ({
  at: [0, 0] as [number, number],
  modes: [] as number[],
  /** Tag of the last element that took the keyboard. */
  focused: '',
  decodeError: null as Error | null,
}))
vi.mock('../../src/render/webgpuRenderer', () => ({
  WebGPURenderer: class {
    init = async () => true
    destroy() {}
    fitView() {}
    setGridVisible() {}
    setDefaultShadingModel() {}
    setPerspectiveFieldOfView() {}
    restoreCameraState() {}
    clearSelection() {}
    applyKeyboardCameraStep() {}
    setMeshes(meshes: unknown[]) {
      view.modes.push(meshes.length)
    }
    projectWorldPoint = (point: number[]) => [point[0], point[1]]
    worldRay = () => ({ origin: [...view.at, 900], direction: [0, 0, -1] })
  },
}))
vi.mock('../../src/app/photogrammetry/module', () => ({ compilePhotogrammetryKernel: async () => 'module' }))
vi.mock('../../src/app/photogrammetry/input', async importOriginal => ({
  ...(await importOriginal<object>()),
  decodePhoto: async () => {
    if (view.decodeError) throw view.decodeError
    return { width: 4, height: 4, focal: 5, rgb: new Uint8Array(48) }
  },
}))

type Handler = (...args: unknown[]) => unknown
class Node {
  parent: Node | null = null
  children: Node[] = []
  props: { [key: string]: unknown } = {}
  text = ''
  value: unknown = ''
  checked = false
  options: unknown[] = []
  clientWidth = 100
  clientHeight = 100
  constructor(public tag: string) {}
  get tagName() {
    return this.tag.toUpperCase()
  }
  getRootNode() {
    return { activeElement: null }
  }
  getBoundingClientRect() {
    return { left: 0, top: 0, width: 100, height: 100 }
  }
  focus() {
    view.focused = this.tag
  }
  addEventListener() {}
  removeEventListener() {}
}
const detach = (node: Node) => {
  if (node.parent) node.parent.children = node.parent.children.filter(child => child !== node)
}
const renderer = createRenderer<Node, Node>({
  createElement: tag => new Node(tag),
  createText: text => Object.assign(new Node('#text'), { text }),
  createComment: () => new Node('#comment'),
  setText: (node, text) => {
    node.text = text
  },
  setElementText: (node, text) => {
    node.children = []
    node.text = text
  },
  parentNode: node => node.parent,
  nextSibling: node => node.parent?.children[node.parent.children.indexOf(node) + 1] ?? null,
  patchProp: (node, key, _old, value) => {
    node.props[key] = value
  },
  insert: (node, parent, anchor) => {
    detach(node)
    node.parent = parent
    const index = anchor ? parent.children.indexOf(anchor) : -1
    parent.children.splice(index < 0 ? parent.children.length : index, 0, node)
  },
  remove: detach,
  setScopeId: () => {},
  insertStaticContent: (content, parent, anchor) => {
    const node = Object.assign(new Node('#static'), { text: String(content), parent })
    const index = anchor ? parent.children.indexOf(anchor) : -1
    parent.children.splice(index < 0 ? parent.children.length : index, 0, node)
    return [node, node]
  },
})

export class FakeWorker {
  static all: FakeWorker[] = []
  onmessage: ((event: { data: PhotoWorkerEvent }) => void) | null = null
  onerror: (() => void) | null = null
  request: unknown = null
  ended = false
  constructor() {
    FakeWorker.all.push(this)
  }
  postMessage(request: unknown) {
    this.request = request
  }
  terminate() {
    this.ended = true
  }
  async send(...events: PhotoWorkerEvent[]) {
    for (const data of events) this.onmessage!({ data })
    await settle()
  }
}
export const latest = () => FakeWorker.all.at(-1)!
export async function settle() {
  for (let i = 0; i < 6; i++) {
    await new Promise(resolve => setTimeout(resolve, 0))
    await nextTick()
  }
}

const box = () => ({
  positions: [0, 1].flatMap(z => [0, 0, z, 1, 0, z, 1, 1, z, 0, 1, z]),
  colors: new Array<number>(24).fill(90),
  triangles: [
    0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7,
  ],
})
export const sparse = {
  type: 'sparse',
  result: { ...box(), triangles: [], cameras: [], inputImages: 2, reprojectionRmse: 0.5 },
}
export const surface = { type: 'surface', result: { ...box(), triangles: box().triangles.slice(0, 33) } }
export const solid = {
  type: 'solid',
  result: {
    ...box(),
    filled: Uint8Array.from([1, 1, 1, 1, 0, 0, 0, 0]),
    report: {
      filledShare: 0.3,
      carvedShare: 0.4,
      emptyInsideShare: 0,
      camerasInside: 0,
      bodyVolumes: [1],
      volume: 1,
      base: { normal: [0, 0, 1], offset: 0 },
    },
  },
}
export const texture = { type: 'texture', result: { glb: new Uint8Array(4), report: { charts: 1 } } }
export const done = { type: 'done', timings: { sparseMs: 1, denseMs: 1 } }
export const events = (...list: object[]) => list as PhotoWorkerEvent[]

export const files: { name: string; bytes: Blob }[] = []
export const appended: string[] = []
let root: Node
let unmount = () => {}
/** The document grows by the text and an empty line. */
function append(source: string) {
  appended.push(source)
  props.remainingSource -= source.length + 2
}
export const props = reactive({ locale: 'en' as 'ru' | 'en', canAppend: true, remainingSource: 250_000 })

export const all = (node: Node = root): Node[] => [node, ...node.children.flatMap(child => all(child))]
export const textOf = (node: Node): string => node.text + node.children.map(textOf).join('')
export const page = () => textOf(root)
export const button = (name: string) =>
  all().find(node => node.tag === 'button' && textOf(node).trim().startsWith(name))
export const call = async (node: Node | undefined, event: string, ...args: unknown[]) => {
  const handler = node!.props[event] as Handler | Handler[]
  for (const one of [handler].flat()) void one(...args)
  await settle()
}
export const click = (name: string) => call(button(name), 'onClick')
export const labelled = (name: string) =>
  all(all().find(node => node.tag === 'label' && textOf(node).trim().startsWith(name))!).find(node =>
    ['input', 'select'].includes(node.tag),
  )!
export const model = (name: string, value: unknown) => call(labelled(name), 'onUpdate:modelValue', value)
export const choose = (accept: string, ...chosen: File[]) =>
  call(
    all().find(node => node.tag === 'input' && String(node.props.accept).startsWith(accept)),
    'onChange',
    { target: { files: chosen, value: '' } },
  )
export const canvas = () => all().find(node => node.tag === 'canvas')!
export async function clickModel(x: number, y: number) {
  view.at = [x, y]
  await call(canvas(), 'onClick', { clientX: 1, clientY: 1 })
}
export async function markPair(text: string) {
  await click('Mark two points')
  await clickModel(-40, 0)
  await clickModel(40, 0)
  const inputs = all().filter(node => node.tag === 'input' && 'onChange' in node.props && node.props.type === 'text')
  await call(inputs.at(-1), 'onChange', { target: { value: text } })
}
export const scaleOf = (scale: number, more: object = {}) =>
  events({
    type: 'scale',
    result: { scale, standardError: null, residuals: [0], rmsResidual: 0, suspect: null, ...more },
  })

/** Photos chosen, closing and texture asked for, and the worker started. */
export async function start(closed = true) {
  await choose('image/jpeg', new File(['a'], 'a.jpg'), new File(['b'], 'b.jpg'))
  if (closed) {
    await model('Closed body', true)
    await model('Texture from photos', true)
  }
  await click('Reconstruct 3D')
  return latest()
}

export { view }

beforeEach(async () => {
  FakeWorker.all = []
  files.length = 0
  appended.length = 0
  Object.assign(view, { modes: [], focused: '', decodeError: null })
  Object.assign(props, { locale: 'en', canAppend: true, remainingSource: 250_000 })
  vi.stubGlobal('Worker', FakeWorker)
  vi.stubGlobal('Document', class {})
  vi.stubGlobal('ShadowRoot', class {})
  const location = { hash: '', href: 'http://localhost/' }
  vi.stubGlobal('location', location)
  vi.stubGlobal('self', { location })
  let blob = new Blob()
  vi.stubGlobal('document', {
    activeElement: null,
    createElement: () => ({
      download: '',
      href: '',
      click() {
        files.push({ name: this.download, bytes: blob })
      },
    }),
  })
  // Only the address of the worker is made here, and it has no base without a page.
  vi.stubGlobal(
    'URL',
    class extends URL {
      static override createObjectURL = (value: Blob | MediaSource) => ((blob = value as Blob), 'blob:test')
      static override revokeObjectURL = () => {}
      constructor(path: string | URL) {
        super(path, location.href)
      }
    },
  )
  root = new Node('root')
  const app = renderer.createApp({
    render: () => h(PhotogrammetryPanel, { ...props, onAppend: append }),
  })
  app.mount(root)
  unmount = () => app.unmount()
  await settle()
})
afterEach(() => {
  unmount()
  vi.unstubAllGlobals()
})

const side = { samples: 200, mean: 0.12, median: 0.1, p95: 0.34, maximum: 1.5, withinTolerance: 180, rms: 0.2, bias: 0 }
export const comparison = (status: string) =>
  events({
    type: 'comparison',
    result: { fit: { status }, surfaceToReference: side, referenceToSurface: { ...side, p95: 0.5 } } as PhotoComparison,
  })
const facet = 'facet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 10 0 0\nvertex 0 10 2\nendloop\nendfacet'
export const referenceFile = () => new File([`solid part\n${facet}\nendsolid part`], 'part.stl')
