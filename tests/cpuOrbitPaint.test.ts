import { describe, it, expect } from 'vitest'
import { paintCpuOrbit } from '../src/render/cpuOrbitPaint'
import { CpuOrbitScene, type CameraRows, type CpuOrbitFace } from '../src/render/cpuOrbitScene'
import { TransparentBsp } from '../src/render/transparentBsp'
describe('CPU orbit painter', () => {
  it('clears the previous camera frame and preserves ordered alpha polygons and opaque strokes', () => {
    const events: unknown[][] = []
    const ctx = new Proxy(
      {},
      {
        set(target, key, value) {
          events.push([key, value])
          return Reflect.set(target, key, value)
        },
        get(target, key) {
          return Reflect.get(target, key) ?? ((...args: unknown[]) => events.push([key, ...args]))
        },
      },
    ) as CanvasRenderingContext2D
    const frame = {
      count: 2,
      points: Float64Array.from([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 0, 0, 0, 0, 0, 0]),
      colors: ['red', 'blue', 'stale'],
      opacities: Float32Array.from([1, 0.5, 1]),
      strokes: Uint8Array.from([1, 0, 1]),
    }
    paintCpuOrbit(ctx, frame, 800, 800, 100, -50, -25, 400)
    expect(events.slice(0, 5)).toEqual([
      ['setTransform', 1, 0, 0, 1, 0, 0],
      ['clearRect', 0, 0, 800, 800],
      ['setTransform', 8, 0, 0, 8, 400, 200],
      ['lineWidth', 0.25],
      ['lineJoin', 'round'],
    ])
    expect(events.filter(e => e[0] === 'globalAlpha')).toEqual([
      ['globalAlpha', 1],
      ['globalAlpha', 0.5],
      ['globalAlpha', 1],
    ])
    expect(events.filter(e => ['fill', 'stroke'].includes(String(e[0])))).toEqual([['fill'], ['stroke'], ['fill']])
    expect(events.filter(e => e[0] === 'moveTo')).toEqual([
      ['moveTo', 1, 2],
      ['moveTo', 7, 8],
    ])
  })
  it('clears an empty replacement scene', () => {
    const calls: string[] = []
    const ctx = new Proxy(
      {},
      {
        get:
          (_, key) =>
          (..._args: unknown[]) =>
            calls.push(String(key)),
        set: () => true,
      },
    ) as CanvasRenderingContext2D
    paintCpuOrbit(
      ctx,
      new CpuOrbitScene([], null).frame([
        [1, 0, 0],
        [0, 1, 0],
        [0, 0, 1],
      ]),
      100,
      100,
      10,
      0,
      0,
      100,
    )
    expect(calls).toEqual(['setTransform', 'clearRect', 'setTransform'])
  })
})

describe('CPU orbit scene', () => {
  const front: CameraRows = [
    [1, 0, 0],
    [0, -1, 0],
    [0, 0, 1],
  ]
  const back: CameraRows = [
    [-1, 0, 0],
    [0, -1, 0],
    [0, 0, -1],
  ]
  const face = (z: number, style: string, more: Partial<CpuOrbitFace> = {}): CpuOrbitFace => ({
    vertices: [
      [0, 0, z],
      [1, 0, z],
      [0, 1, z],
    ],
    normal: [0, 0, 1],
    opacity: 1,
    stroke: true,
    cull: false,
    style,
    color: shade => `${style} ${shade}`,
    ...more,
  })
  it('paints from far to near for every camera and shades by the turned normal', () => {
    const scene = new CpuOrbitScene([face(2, 'near'), face(0, 'far'), face(1, 'middle')], null)
    const seen = scene.frame(front)
    expect(seen.colors).toEqual(['far 68', 'middle 68', 'near 68'])
    expect([...seen.points.slice(0, 6)].map(x => x + 0)).toEqual([0, 0, 1, 0, 0, -1])
    expect(scene.frame(back).colors).toEqual(['near 28', 'middle 28', 'far 28'])
  })
  it('leaves out the back of closed opaque bodies only', () => {
    const scene = new CpuOrbitScene([face(0, 'closed', { cull: true }), face(1, 'open')], null)
    expect(scene.frame(front).count).toBe(2)
    const seen = scene.frame(back)
    expect(seen.count).toBe(1)
    expect(seen.colors[0]).toBe('open 28')
  })
  it('follows the transparency order and its cuts', () => {
    const crossing = [
      face(0, 'red', {
        opacity: 0.5,
        vertices: [
          [-1, -1, -0.6],
          [1, -1, 0.6],
          [0, 1, 0],
        ],
      }),
      face(0, 'blue', {
        opacity: 0.5,
        vertices: [
          [-1, -1, 0.6],
          [1, -1, -0.6],
          [0, 1, 0],
        ],
      }),
    ]
    const tree = new TransparentBsp(
      crossing.map(({ style, vertices }) => ({ owner: style, triangle: vertices as never })),
    )
    const scene = new CpuOrbitScene(crossing, tree)
    for (const camera of [front, back]) {
      const seen = scene.frame(camera)
      const eye = camera[2] as [number, number, number]
      expect(seen.count).toBe(3)
      expect(seen.colors.map(color => color.split(' ')[0])).toEqual(tree.ordered(eye).map(f => f.owner))
    }
  })
})
