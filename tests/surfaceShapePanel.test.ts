import { beforeAll, describe, expect, it, vi } from 'vitest'
import { createRenderer, h, nextTick, ref, shallowRef } from 'svet'
import Panel from '../src/components/SurfaceShapePanel.svt'
import { alignControlPoint, slideControlPoint } from '../src/app/controlPointMoves'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import type { NurbsSurface } from '../src/kernel/nurbsSurface'
import { shapeLines, type ShapeLines } from '../src/kernel/surfaceShape'

/** A sheet over [x, x + 10] × [0, 10] whose middle row stands at `height`. */
const sheet = (x: number, height: number, slope = 0): NurbsSurface => ({
  degreeU: 2,
  degreeV: 1,
  knotsU: [0, 0, 0, 1, 1, 1],
  knotsV: [0, 0, 1, 1],
  controlPoints: [0, 1, 2].map(i => [0, 1].map(j => [x + i * 5, j * 10, (i === 1 ? height : 0) + (x + i * 5) * slope])),
  weights: [0, 1, 2].map(() => [1, 1]),
  periodicU: false,
  periodicV: false,
})
const ask = (surface: NurbsSurface, others: NurbsSurface[] = []) =>
  shapeLines({ surface, others, view: [0, 0, 1], across: [1, 0, 0], stripes: 12, combs: true })

beforeAll(async () => {
  await warmGeometryKernel()
})

describe('shape of a surface under editing', () => {
  it('names the continuity with the neighbour and follows the control point', () => {
    const flat = sheet(0, 0)
    expect(ask(flat, [sheet(10, 0)]).seams).toMatchObject([
      { other: 0, edge: 'u1', otherEdge: 'u0', reverse: false, continuity: 'G2' },
    ])
    const bent = ask(flat, [sheet(10, 2)])
    expect(bent.seams[0]).toMatchObject({ continuity: 'G0' })
    expect(bent.seams[0]!.maxAngleDeg).toBeCloseTo((Math.atan(2 / 5) * 180) / Math.PI, 6)
    expect(ask(flat, [sheet(30, 0)]).seams).toEqual([])
    expect(ask(flat).zebra).toEqual([])
    expect(ask(sheet(0, 3)).zebra.length).toBeGreaterThan(0)
  })

  it('keeps a given comb scale while the curvature grows', () => {
    const { combScale } = ask(sheet(0, 1))
    const longest = (lines: ShapeLines) =>
      Math.max(...lines.teeth.map(([a, b]) => Math.hypot(...a.map((x, k) => x - b[k]!))))
    const at = (height: number) =>
      longest(
        shapeLines({
          surface: sheet(0, height),
          others: [],
          view: [0, 0, 1],
          across: [1, 0, 0],
          stripes: 0,
          combs: true,
          combScale,
        }),
      )
    expect(at(2) / at(1)).toBeGreaterThan(1.5)
  })

  it('slides and aligns a control point along its net', () => {
    const net = sheet(0, 4).controlPoints
    expect(slideControlPoint(net, 1, 0, 'u', 0.5)).toEqual([7.5, 0, 2])
    expect(slideControlPoint(net, 1, 0, 'u', -0.5)).toEqual([2.5, 0, 2])
    expect(slideControlPoint(net, 0, 0, 'u', -0.5)).toBeNull()
    expect(alignControlPoint(net, 1, 0, 'u')).toEqual([5, 0, 0])
    expect(alignControlPoint(net, 1, 0, 'v')).toBeNull()
    // The last point goes to the line of the two before it.
    const [x, , z] = alignControlPoint(net, 2, 0, 'u')!
    expect(z).toBeCloseTo((x * 4) / 5, 12)
  })
})

interface Ui {
  tag: string
  text: string
  props: Record<string, unknown> & Record<`on${string}`, (event?: unknown) => void>
  children: Ui[]
  parent: Ui | null
}
function host() {
  const node = (tag: string): Ui => ({ tag, text: '', props: {}, children: [], parent: null })
  const renderer = createRenderer<Ui, Ui>({
    createElement: node,
    createComment: node,
    createText: text => ({ ...node('#text'), text }),
    setText: (n, text) => {
      n.text = text
    },
    setElementText: (n, text) => {
      n.text = text
    },
    parentNode: n => n.parent,
    nextSibling: () => null,
    insert(n, parent) {
      n.parent = parent
      parent.children.push(n)
    },
    remove(n) {
      if (n.parent) n.parent.children = n.parent.children.filter(x => x !== n)
    },
    patchProp: (n, key, _, value) => {
      n.props[key] = value
    },
  })
  const surface = shallowRef(sheet(0, 0)),
    active = ref(true),
    root = node('root'),
    displays: (ShapeLines | null)[] = [],
    moves: number[][] = []
  const app = renderer.createApp({
    render: () =>
      h(Panel, {
        id: 'own',
        surface: surface.value,
        neighbours: [{ id: 'next', name: 'Hood', surface: sheet(10, 0) }],
        view: [0, 0, 1],
        across: [1, 0, 0],
        control: [1, 0],
        busy: false,
        active: active.value,
        ru: false,
        onDisplay: (lines: ShapeLines | null) => displays.push(lines),
        onMove: (point: number[]) => moves.push(point),
      }),
  })
  app.mount(root)
  const all = (n: Ui = root): Ui[] => [n, ...n.children.flatMap(child => all(child))]
  return { app, surface, active, displays, moves, all, find: (key: string) => all().find(n => key in n.props)! }
}

it('redraws once per frame while the surface changes and clears on closing', async () => {
  const frames: (() => void)[] = []
  vi.stubGlobal('requestAnimationFrame', (run: () => void) => frames.push(run))
  vi.stubGlobal('cancelAnimationFrame', () => {
    frames.length = 0
  })
  const { app, surface, active, displays, moves, all, find } = host()
  const flush = async () => {
    await nextTick()
    const count = frames.length
    frames.splice(0).forEach(run => run())
    await nextTick()
    return count
  }
  try {
    expect(await flush()).toBe(0)
    find('data-shape-open').props.onClick()
    expect(await flush()).toBe(1)
    expect(displays.at(-1)?.seams[0]?.continuity).toBe('G2')
    surface.value = sheet(0, 1)
    await nextTick()
    surface.value = sheet(0, 2)
    expect(await flush()).toBe(1)
    expect(displays.at(-1)?.seams[0]?.continuity).toBe('G0')
    expect(all().some(n => n.text.includes('Hood'))).toBe(true)
    all()
      .find(n => n.props['data-shape-align'] === 'u')!
      .props.onClick()
    expect(moves).toEqual([[5, 0, 0]])
    active.value = false
    await flush()
    expect(displays.at(-1)).toBeNull()
  } finally {
    app.unmount()
    vi.unstubAllGlobals()
  }
})
