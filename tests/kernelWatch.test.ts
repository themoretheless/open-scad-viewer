import { afterEach, beforeAll, expect, it, vi } from 'vitest'
import { emptyDirectDocument } from '../src/app/directModeling'
import { createBrepTorus, tessellateNurbsBrep, type NurbsBrep } from '../src/kernel/geometry/brep'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { kernelPart, watchKernel, type KernelWatcher } from '../src/kernel/geometry/kernelWatch'
import { createMainSolidWorkerHandler } from '../src/kernel/mainSolidWorkerRuntime'
import type { MainSolidProgress, MainSolidResponse } from '../src/kernel/mainSolidProtocol'

let part: NurbsBrep
beforeAll(async () => {
  await warmGeometryKernel()
  part = createBrepTorus(20, 5)
})
afterEach(() => {
  vi.restoreAllMocks()
})

const display = () => tessellateNurbsBrep(part, 24)
function watched<T>(watcher: KernelWatcher, work: () => T): T {
  const release = watchKernel(watcher)
  try {
    return work()
  } finally {
    release()
  }
}

it('tells the stages and the percents of a kernel request without changing its answer', () => {
  const told: { stage: string; percent: number; elapsed: number }[] = []
  const mesh = watched((stage, percent, elapsed) => told.push({ stage, percent, elapsed }) > 0, display)
  expect(mesh).toEqual(display())
  const percents = told.filter(({ stage }) => stage === 'display mesh').map(({ percent }) => percent)
  expect(percents.length).toBeGreaterThan(1)
  expect(percents).toEqual([...percents].sort((a, b) => a - b))
  for (const { percent, elapsed } of told) {
    expect(percent).toBeGreaterThanOrEqual(0)
    expect(percent).toBeLessThanOrEqual(100)
    expect(elapsed).toBeGreaterThanOrEqual(0)
  }
})

it('places the percents of a part within the whole way', () => {
  const told: number[] = []
  watched(
    (_stage, percent) => told.push(percent) > 0,
    () => kernelPart(0.5, 1, () => kernelPart(0, 0.5, display)),
  )
  expect(Math.min(...told)).toBe(50)
  expect(Math.max(...told)).toBeLessThanOrEqual(75)
})

it('stops a request, refuses its answer and leaves the kernel ready for the next one', () => {
  const mesh = display()
  let asked = 0
  expect(() => watched(() => ++asked < 3, display)).toThrow(expect.objectContaining({ code: 'NURBS_CANCELLED' }))
  expect(asked).toBe(3)
  const outer = vi.fn(() => true)
  watched(outer, () => {
    expect(() => watched(() => false, display)).toThrow(expect.objectContaining({ code: 'NURBS_CANCELLED' }))
    expect(outer).not.toHaveBeenCalled()
    expect(display()).toEqual(mesh)
    expect(outer).toHaveBeenCalled()
  })
  expect(display()).toEqual(mesh)
})

it('sends the percents of a long job from the worker before its answer', async () => {
  let now = 0
  vi.spyOn(performance, 'now').mockImplementation(() => (now += 60))
  const sent: (MainSolidProgress | MainSolidResponse)[] = []
  const run = createMainSolidWorkerHandler(
    response => sent.push(response),
    ({ version, id, kind, progress }) => {
      expect({ version, id, kind }).toEqual({ version: 1, id: 7, kind: 'brepTool' })
      sent.push(progress)
    },
  )
  const document = emptyDirectDocument()
  document.bodies.push({ id: 'ring', name: 'Ring', brep: part, mesh: display() })
  await run({
    version: 1,
    id: 7,
    job: { kind: 'brepTool', document, options: { kind: 'massBounds', id: 'ring' } },
  })
  expect(sent.pop()).toMatchObject({ id: 7, ok: true })
  const completed = (sent as MainSolidProgress[]).map(progress => progress.completed)
  expect(completed.length).toBeGreaterThan(0)
  expect(completed).toEqual([...new Set(completed)].sort((a, b) => a - b))
  expect(sent.every(progress => 'total' in progress && progress.total === 100)).toBe(true)
})
