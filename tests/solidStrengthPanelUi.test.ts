import { createRenderer, h, nextTick, shallowReactive } from 'svet'
import { expect, it, vi } from 'vitest'
const mock = vi.hoisted(() => ({ run: vi.fn(), cancel: vi.fn(), dispose: vi.fn() }))
const save = vi.hoisted(() => ({ build: vi.fn(), download: vi.fn() }))
vi.mock('../src/exchange/slicerPackage', () => ({ exportForSlicer: save.build }))
vi.mock('../src/exchange/downloadArtifact', () => ({ downloadBytes: save.download }))
vi.mock('../src/kernel/solidPreviewWorker', () => ({ createSolidPreviewWorker: () => mock }))
import { solidTopology } from '../src/app/directSolidTools'
import Panel from '../src/components/SolidStrengthPanel.svt'
import type { SolidStrengthResult } from '../src/kernel/solidStrength'

/** Props captured by the fake renderer; event handlers are invoked directly. */
type NodeProps = {
  [key: string]: unknown
  onClick?: (...args: unknown[]) => unknown
  'onUpdate:modelValue'?: (...args: unknown[]) => unknown
}
class Node {
  style: Record<string, string> = {}
  get options() {
    return this.children.filter(n => n.tag === 'option')
  }
  parent: Node | null = null
  children: Node[] = []
  props: NodeProps = {}
  text = ''
  value: unknown
  checked = false
  constructor(public tag: string) {}
  painted = 0
  getContext() {
    const skip = () => {}
    const fill = () => {
      this.painted++
    }
    return { scale: skip, beginPath: skip, lineTo: skip, moveTo: skip, closePath: skip, stroke: skip, fill }
  }
  addEventListener() {}
  removeEventListener() {}
  get tagName() {
    return this.tag.toUpperCase()
  }
}
const renderer = createRenderer<Node, Node>({
  createElement: t => new Node(t),
  createText: t => {
    const n = new Node('#text')
    n.text = t
    return n
  },
  createComment: () => new Node('#comment'),
  setText: (n, t) => {
    n.text = t
  },
  setElementText: (n, t) => {
    n.children = []
    n.text = t
  },
  parentNode: n => n.parent,
  nextSibling: n => n.parent?.children[n.parent.children.indexOf(n) + 1] ?? null,
  patchProp: (n, k, _o, v) => {
    n.props[k] = v
    if (k === 'value') n.value = v
  },
  insert: (n, p, a) => {
    if (n.parent) n.parent.children = n.parent.children.filter(c => c !== n)
    n.parent = p
    const i = a ? p.children.indexOf(a) : -1
    if (i < 0) p.children.push(n)
    else p.children.splice(i, 0, n)
  },
  remove: n => {
    if (n.parent) n.parent.children = n.parent.children.filter(c => c !== n)
  },
  setScopeId: () => {},
  insertStaticContent: () => {
    throw Error('Unexpected static content')
  },
})
const flush = async () => {
  await nextTick()
  await Promise.resolve()
  await nextTick()
}

const positions = [0, 0, 0, 10, 0, 0, 10, 10, 0, 0, 10, 0, 0, 0, 10, 10, 0, 10, 10, 10, 10, 0, 10, 10]
const indices = [
  0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7,
]
const mesh = { positions, indices }
const faces = solidTopology(mesh).faces
const bottom = faces.findIndex(f => f.normal[2] < -0.9),
  top = faces.findIndex(f => f.normal[2] > 0.9)

function answer(maxUse: number, change: Partial<SolidStrengthResult> = {}): SolidStrengthResult {
  const level = {
    cellMm: 1,
    elements: 1,
    nodes: 10,
    maxDisplacementMm: 0.0123,
    maxUse,
    maxVonMisesMpa: 5,
    mode: 'layer-tension' as const,
    criticalMm: [1, 2, 3] as [number, number, number],
    criticalInside: false,
    meshVolumeMm3: 1000,
    plasticVolumeMm3: 400,
    balanceError: 0,
  }
  return {
    levels: [level, level],
    bodyVolumeMm3: 1000,
    displacementChange: 0.01,
    useChange: 0.02,
    settled: true,
    bodyResolved: true,
    buckling: { factor: null, settled: true },
    field: { positions, indices, displacements: positions.map(() => 0), use: Array(8).fill(maxUse) },
    ...change,
  }
}

function mount() {
  mock.run.mockReset()
  const props = shallowReactive({
    ru: true,
    body: { id: 'a', name: 'a', mesh },
    faces,
    picked: [bottom],
  })
  const root = new Node('root'),
    app = renderer.createApp({ render: () => h(Panel, props) })
  app.mount(root)
  const all = (n: Node = root): Node[] => [n, ...n.children.flatMap(all)],
    text = (n: Node = root): string => n.text + n.children.map(text).join('')
  const button = (s: string) => all().find(n => n.tag === 'button' && text(n).includes(s))
  const click = async (s: string) => {
    button(s)!.props.onClick!()
    await flush()
  }
  const assign = async () => {
    await click('Закрепить')
    props.picked = [top]
    await flush()
    await click('Нагрузить')
  }
  return { props, app, all, text, button, click, assign }
}

it('sends the picked faces with a force against the loaded one and shows the reserve', async () => {
  const ui = mount()
  try {
    expect(ui.button('Рассчитать')!.props.disabled).toBe(true)
    await ui.assign()
    expect(ui.button('Рассчитать')!.props.disabled).toBe(false)
    mock.run.mockResolvedValue(answer(0.5))
    await ui.click('Рассчитать')
    const { kind, request } = mock.run.mock.calls[0]![0]
    expect(kind).toBe('solidStrength')
    expect(request.fixed).toEqual(faces[bottom]!.triangles)
    expect(request.loaded).toEqual(faces[top]!.triangles)
    expect(request.forceN[2]).toBeCloseTo(-50, 9)
    expect(ui.text()).toContain('Запас прочности: 2.00')
    expect(ui.text()).not.toContain('нагрузка 1')
    expect(ui.text()).toContain('отрыв слоёв')
    expect(ui.text()).toContain('Типичные значения')
    // The map shows at once, before anybody turns it.
    expect(ui.all().find(n => n.tag === 'canvas')!.painted).toBeGreaterThan(0)
  } finally {
    ui.app.unmount()
  }
})

it('warns about exceeded limits, unsettled results and lost walls', async () => {
  const ui = mount()
  try {
    await ui.assign()
    mock.run.mockResolvedValue(answer(2, { settled: false, useChange: 0.4 }))
    await ui.click('Рассчитать')
    expect(ui.text()).toContain('предел превышен')
    expect(ui.text()).toContain('напряжение на 40 %')
    mock.run.mockResolvedValue(answer(0.5, { buckling: { factor: 0.4, settled: true } }))
    await ui.click('Рассчитать')
    expect(ui.text()).toContain('предел превышен, запас: 0.40')
    expect(ui.text()).toContain('Раньше поломки деталь сложится')
    mock.run.mockResolvedValue(answer(0.5, { buckling: { factor: 5, settled: false } }))
    await ui.click('Рассчитать')
    expect(ui.text()).toContain('Запас прочности: 2.00')
    expect(ui.text()).toContain('устойчивости не сошлась')
    mock.run.mockResolvedValue(answer(0.5, { bodyResolved: false }))
    await ui.click('Рассчитать')
    expect(ui.text()).toContain('расчёту верить нельзя')
  } finally {
    ui.app.unmount()
  }
})

it('drops a late answer after cancel and forgets faces of a changed body', async () => {
  const ui = mount()
  try {
    await ui.assign()
    let reply: (value: unknown) => void = () => {}
    mock.run.mockImplementation(() => new Promise(resolve => (reply = resolve)))
    await ui.click('Рассчитать')
    await ui.click('Отмена')
    reply(answer(0.5))
    await flush()
    expect(ui.text()).not.toContain('Запас прочности')
    ui.props.body = { id: 'a', name: 'a', mesh: { ...mesh } }
    await flush()
    expect(ui.text()).toContain('Закреплены: не выбраны')
  } finally {
    ui.app.unmount()
  }
})

it('solves every load, names the worst one and explains a refusal', async () => {
  const ui = mount()
  try {
    await ui.assign()
    await ui.click('Ещё нагрузка')
    expect(ui.button('Рассчитать')!.props.disabled).toBe(true)
    await ui.click('Нагрузить')
    expect(ui.button('Рассчитать')!.props.disabled).toBe(false)
    mock.run.mockResolvedValueOnce(answer(0.2)).mockResolvedValueOnce(answer(0.8))
    await ui.click('Рассчитать')
    await flush()
    expect(mock.run).toHaveBeenCalledTimes(2)
    expect(ui.text()).toContain('Запас прочности: 1.25')
    expect(ui.text()).toContain('80 % · нагрузка 2')
    await ui.click('Убрать эту')
    expect(ui.text()).not.toContain('Запас прочности')
    mock.run.mockRejectedValueOnce(Object.assign(Error('raw'), { code: 'SOLID_STRENGTH_TOO_DETAILED' }))
    await ui.click('Рассчитать')
    expect(ui.text()).toContain('слишком много мелких граней')
  } finally {
    ui.app.unmount()
  }
})

it('compares print orientations and shows the chosen one without solving again', async () => {
  const ui = mount()
  try {
    await ui.assign()
    mock.run.mockResolvedValueOnce(answer(0.8)).mockResolvedValueOnce(answer(0.25)).mockResolvedValueOnce(answer(0.5))
    await ui.click('Сравнить укладку')
    await flush()
    await flush()
    expect(mock.run.mock.calls.map(([job]) => job.request.buildDir)).toEqual([
      [0, 0, 1],
      [1, 0, 0],
      [0, 1, 0],
    ])
    const rows = ui.all().filter(n => n.tag === 'tr' && ui.all(n).some(c => c.tag === 'button'))
    expect(rows.map(row => ui.text(row))).toEqual([
      expect.stringMatching(/^X · сплошная40 %4\.00/),
      expect.stringMatching(/^Y · сплошная40 %2\.00/),
      expect.stringMatching(/^Z · сплошная40 %1\.25/),
    ])
    expect(ui.text()).toContain('Запас прочности: 1.25')
    await ui.click('X · ')
    expect(ui.text()).toContain('Запас прочности: 4.00')
    expect(mock.run).toHaveBeenCalledTimes(3)
    ui.all().find(n => n.tag === 'input' && n.props.type === 'checkbox')!.props['onUpdate:modelValue']!(true)
    await flush()
    expect(ui.all().some(n => n.tag === 'table')).toBe(false)
  } finally {
    ui.app.unmount()
  }
})

it('tries infills from light to dense until one keeps the reserve', async () => {
  const ui = mount()
  try {
    await ui.assign()
    // The list shows the current choice only when it is one of its options.
    const infill = ui.all().find(n => n.tag === 'select' && n.options.some(o => ui.text(o) === 'сплошная деталь'))!
    expect(infill.options.map(o => o.value)).toEqual([0, 0.1, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5])
    mock.run.mockResolvedValueOnce(answer(0.9)).mockResolvedValueOnce(answer(0.6)).mockResolvedValueOnce(answer(0.45))
    await ui.click('Подобрать лёгкое')
    for (let i = 0; i < 6; i++) await flush()
    expect(mock.run.mock.calls.map(([job]) => job.request.infill)).toEqual([
      { wallMm: 1.2, density: 0.1 },
      { wallMm: 1.2, density: 0.15 },
      { wallMm: 1.2, density: 0.2 },
    ])
    expect(ui.text()).toContain('Запас прочности: 2.22')
    const pressed = ui.all().filter(n => n.tag === 'button' && n.props['aria-pressed'] === true)
    expect(pressed.map(n => ui.text(n))).toEqual(['Нагрузка 1', 'Z · 20 %'])
    // Solving again uses the infill that was found.
    mock.run.mockResolvedValue(answer(0.45))
    await ui.click('Рассчитать')
    expect(mock.run.mock.calls.at(-1)![0].request.infill).toEqual({ wallMm: 1.2, density: 0.2 })
    mock.run.mockClear()
    mock.run.mockResolvedValue(answer(0.9))
    await ui.click('Подобрать лёгкое')
    for (let i = 0; i < 12; i++) await flush()
    expect(mock.run).toHaveBeenCalledTimes(7)
    expect(ui.text()).toContain('Ни одно заполнение до 50 %')
  } finally {
    ui.app.unmount()
  }
})

it('saves the part for a slicer with the settings that are shown', async () => {
  const ui = mount()
  try {
    const data = new Uint8Array([1])
    save.build.mockResolvedValue({ data, mimeType: 'model/3mf', extension: '3mf' })
    ui.button('для слайсера')!.props.onClick!()
    await vi.waitFor(() => expect(save.download).toHaveBeenCalledWith(data, 'model/3mf', 'a.3mf'))
    expect(save.build).toHaveBeenCalledWith(mesh, { name: 'a', up: 'z', density: 0, wallMm: 1.2 })
    save.build.mockRejectedValue(new Error('Export exceeds 128 MiB.'))
    ui.button('для слайсера')!.props.onClick!()
    await vi.waitFor(() => expect(ui.all().some(n => n.props.role === 'alert')).toBe(true))
  } finally {
    ui.app.unmount()
  }
})

it('lightens the shape while the reserve holds and adds the last one that does', async () => {
  const ui = mount()
  try {
    const add = vi.fn(async () => true)
    Object.assign(ui.props, { add })
    await ui.assign()
    const reserves: Record<number, number> = { 0.5: 4, 0.3: 2.5, 0.2: 1.5 }
    let share = 0
    mock.run.mockImplementation(async ({ kind, request }) => {
      if (kind !== 'solidLighten') return answer(1 / reserves[share]!)
      share = request.share
      const { fixed, loaded } = request
      return { mesh: { ...mesh }, fixed, loaded, bodyVolumeMm3: 1000, volumeMm3: 500 }
    })
    await ui.click('Облегчить форму')
    for (let i = 0; i < 20; i++) await flush()
    const asked = mock.run.mock.calls.map(([job]) => job)
    expect(asked.filter(j => j.kind === 'solidLighten').map(j => j.request.share)).toEqual([0.5, 0.3, 0.2])
    expect(asked[0].request.loaded).toEqual([faces[top]!.triangles])
    expect(asked[0].request.forcesN[0][2]).toBeCloseTo(-50, 9)
    expect(ui.text()).toContain('Запас прочности: 2.50')
    expect(ui.text()).not.toContain('Уже форма')
    await ui.click('Поставить эту форму')
    expect(add).toHaveBeenCalledWith(expect.objectContaining({ positions: mesh.positions }), 'a · 30 %')
    await ui.click('50 %')
    expect(ui.text()).toContain('Запас прочности: 4.00')

    mock.run.mockRejectedValue(Object.assign(Error('raw'), { code: 'SOLID_LAYOUT_TOO_LITTLE' }))
    await ui.click('Облегчить форму')
    for (let i = 0; i < 5; i++) await flush()
    expect(ui.text()).toContain('убирать нечего')
  } finally {
    ui.app.unmount()
  }
})
