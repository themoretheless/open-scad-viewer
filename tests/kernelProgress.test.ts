import { afterEach, expect, it, vi } from 'vitest'
import { cadPercent, reportCadProgress } from '../src/app/cadProgress'
import { kernelProgress } from '../src/kernel/kernelProgress'

afterEach(() => {
  vi.useRealTimers()
})

it('tells grown percents and no more often than ten times a second', () => {
  vi.useFakeTimers({ toFake: ['performance'] })
  const told: unknown[] = []
  const watch = kernelProgress(progress => told.push(progress))
  const after = (ms: number, phase: string, percent: number) => {
    vi.advanceTimersByTime(ms)
    expect(watch(phase, percent, 0)).toBe(true)
  }
  after(50, 'read', 10) // Too early.
  after(50, 'read', 12)
  after(99, 'read', 30)
  after(5000, 'read', 12) // No news.
  after(0, 'check', 3) // Another stage never takes the way back.
  after(0, 'check', 40)
  expect(told).toEqual([
    { phase: 'read', completed: 12, total: 100 },
    { phase: 'check', completed: 40, total: 100 },
  ])
})

it('shows the request with the longest way to go and nothing once all have settled', () => {
  const first = reportCadProgress(),
    second = reportCadProgress()
  const at = (completed: number, total = 100) => ({ phase: 'read', completed, total })
  expect(cadPercent.value).toBeNull()
  first(null)
  expect(cadPercent.value).toBeNull()
  first(at(40))
  expect(cadPercent.value).toBe(40)
  second(at(1, 3))
  expect(cadPercent.value).toBe(33)
  second(null)
  expect(cadPercent.value).toBe(40)
  first(at(100))
  expect(cadPercent.value).toBe(100)
  first(null)
  expect(cadPercent.value).toBeNull()
})
