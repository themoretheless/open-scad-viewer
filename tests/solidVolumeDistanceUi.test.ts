import { createRenderer, h, nextTick, shallowReactive } from 'svet'
import { it, expect, vi } from 'vitest'
import { readFileSync } from 'node:fs'
const mock = vi.hoisted(() => ({ run: vi.fn(), cancel: vi.fn(), dispose: vi.fn() }))
vi.mock('../src/kernel/solidPreviewWorker', () => ({ createSolidPreviewWorker: () => mock }))
import Panel from '../src/components/SolidVolumeDistance.svt'
const cases = JSON.parse(
  readFileSync('docs/qualification/cad-roadmap-2026-09-28/solid-distance-2026-09-30/contract-fixtures.json', 'utf8'),
).cases
/** Props patched onto fake nodes; event handlers are invoked directly by the tests. */
type Handler = (...args: unknown[]) => unknown
type NodeProps = { [key: string]: unknown } & { [key: `on${string}`]: Handler | undefined }
class Node {
  parent: Node | null = null
  children: Node[] = []
  props: NodeProps = {}
  text = ''
  value: unknown
  checked = false
  constructor(public tag: string) {}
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
function mount() {
  const props = shallowReactive({
    active: true,
    ru: true,
    a: cases[0].request.a,
    b: cases[0].request.b,
    same: false,
    names: ['A', 'B'] as [string, string],
  })
  const states: Array<[boolean, Array<[number, number, number]> | null]> = []
  const root = new Node('root'),
    app = renderer.createApp({
      render: () =>
        h(Panel, {
          ...props,
          onState: (active: boolean, point: Array<[number, number, number]> | null) => states.push([active, point]),
        }),
    })
  app.mount(root)
  const all = (n: Node = root): Node[] => [n, ...n.children.flatMap(all)],
    text = (n: Node = root): string => n.text + n.children.map(text).join('')
  const click = async (s: string) => {
    all().find(n => n.tag === 'button' && text(n).includes(s))!.props.onClick!()
    await flush()
  }
  return { props, root, app, all, text, click, states }
}
it('cancels on close/context change and ignores late results', async () => {
  mock.run.mockReset()
  const replies: Array<(v: unknown) => void> = []
  mock.run.mockImplementation(() => new Promise(r => replies.push(r)))
  const ui = mount(),
    before = JSON.stringify([ui.props.a, ui.props.b])
  try {
    await ui.click('Расстояние между объёмами')
    expect(mock.run).toHaveBeenCalledTimes(1)
    expect(ui.text()).toContain('Проверяю объёмы')
    await ui.click('Закрыть')
    replies[0](cases[0].result)
    await flush()
    expect(ui.all().some(n => n.props['data-solid-distance'] !== undefined)).toBe(false)
    await ui.click('Расстояние между объёмами')
    ui.props.active = false
    await flush()
    replies[1](cases[0].result)
    await flush()
    expect(ui.text()).not.toContain('Общие точки тел подтверждены')
    expect(mock.cancel).toHaveBeenCalled()
    expect(JSON.stringify([ui.props.a, ui.props.b])).toBe(before)
  } finally {
    ui.app.unmount()
  }
})
it('reports unresolved input by body and allows retry after failure', async () => {
  mock.run.mockReset()
  mock.run
    .mockRejectedValueOnce(Error('worker'))
    .mockResolvedValueOnce(cases[1].result)
    .mockResolvedValueOnce(cases[0].result)
  const ui = mount()
  try {
    await ui.click('Расстояние между объёмами')
    await flush()
    expect(ui.text()).toContain('Расчёт не выполнен')
    await ui.click('Повторить')
    await flush()
    expect(ui.text()).toContain('B: ориентация оболочек не подтверждена')
    await ui.click('Повторить')
    await flush()
    expect(ui.text()).toContain('Расстояние — 0 мм')
    ui.props.same = true
    await flush()
    expect(ui.text()).toContain('Выберите два разных тела')
    expect(ui.text()).not.toContain('Расстояние — 0 мм')
  } finally {
    ui.app.unmount()
  }
})

it('publishes only current contact markers and clears them on source changes and close', async () => {
  mock.run.mockReset()
  mock.run.mockResolvedValueOnce(cases[2].result).mockImplementationOnce(() => new Promise(() => {}))
  const ui = mount()
  try {
    await ui.click('Расстояние между объёмами')
    await flush()
    expect(ui.states.at(-1)).toEqual([
      true,
      [cases[2].result.contact.pointIntervalMm.map(([lo, hi]: [number, number]) => lo / 2 + hi / 2)],
    ])
    ui.props.b = cases[2].request.b
    await flush()
    expect(ui.states.at(-1)).toEqual([true, null])
    await ui.click('Закрыть')
    expect(ui.states.at(-1)).toEqual([false, null])
  } finally {
    ui.app.unmount()
  }
  expect(ui.states.at(-1)).toEqual([false, null])
})

it('publishes the separated authored-surface pair and clears it on close', async () => {
  mock.run.mockReset()
  mock.run.mockResolvedValueOnce(cases[3].result)
  const ui = mount()
  try {
    await ui.click('Расстояние между объёмами')
    await flush()
    expect(ui.states.at(-1)).toEqual([true, cases[3].result.separationWitness.points])
    expect(ui.text()).toContain('Точки на гранях A / B:')
    expect(ui.all().filter(n => n.props['data-solid-witness'] !== undefined)).toHaveLength(2)
    await ui.click('Закрыть')
    expect(ui.states.at(-1)).toEqual([false, null])
  } finally {
    ui.app.unmount()
  }
})

it('tells whether imported bodies share material and shows the point inside', async () => {
  mock.run.mockReset()
  const { result } = cases[1]
  const reachMm = [0.04, 0.04]
  const answers = [
    {
      distanceIntervalMm: [0, 0.3],
      reachMm,
      overlap: true,
      inner: { side: 1 as const, face: 0, point: [1, 2, 3] as [number, number, number] },
    },
    { distanceIntervalMm: [2, 2.001], reachMm, overlap: false, inner: null },
  ]
  for (const sewn of answers) mock.run.mockResolvedValueOnce({ ...result, sewn })
  const ui = mount()
  try {
    await ui.click('Расстояние между объёмами')
    expect(ui.text()).toContain('Тела занимают общее место.')
    expect(ui.text()).toContain('щелей до 0.04 мм')
    expect(ui.states.at(-1)).toEqual([true, [[1, 2, 3]]])
    expect(ui.text()).not.toContain('Повторить')
    await ui.click('Закрыть')
    await ui.click('Расстояние между объёмами')
    expect(ui.text()).toContain('Общего материала нет.')
    expect(ui.text()).toContain('2 … 2.001 mm')
  } finally {
    ui.app.unmount()
  }
})
