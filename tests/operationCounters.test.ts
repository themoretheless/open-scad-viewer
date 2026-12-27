import { beforeEach, expect, it, vi } from 'vitest'
import { operationCounts, resetOperationCounts } from '../src/dev/operationCounters'
import { buildMeshBvh } from '../src/kernel/meshBvh'
import { writeOverlaySlot } from '../src/render/overlayBuilder'
import type { OverlaySlot } from '../src/render/types'
import { timingTable } from '../scripts/browserSmokeLatency.mjs'

beforeEach(resetOperationCounts)

it('counts built search trees, and an empty mesh builds none', () => {
  buildMeshBvh(new Float32Array(0), new Uint32Array(0))
  expect(operationCounts().bvhBuilds).toBe(0)
  buildMeshBvh(new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]), new Uint32Array([0, 1, 2]), { vertexStride: 3 })
  expect(operationCounts().bvhBuilds).toBe(1)
})

it('counts overlay uploads, not empty ones', () => {
  vi.stubGlobal('GPUBufferUsage', { VERTEX: 1, COPY_DST: 2 })
  const device = {
    limits: { maxBufferSize: 1 << 20 },
    createBuffer: () => ({ destroy: () => {} }),
    queue: { writeBuffer: vi.fn() },
  } as unknown as GPUDevice
  const slot = { buffer: null, capacity: 0, count: 0 } as OverlaySlot
  writeOverlaySlot(device, slot, [])
  writeOverlaySlot(null, slot, [1])
  expect(operationCounts().overlayUploads).toBe(0)
  writeOverlaySlot(device, slot, Array<number>(14).fill(1))
  writeOverlaySlot(device, slot, Array<number>(7).fill(1))
  expect(slot.count).toBe(1)
  expect(operationCounts().overlayUploads).toBe(2)
  vi.unstubAllGlobals()
})

it('writes the timings of a smoke run as a table', () => {
  const row = { p50: 10, p95: 20, max: 30 }
  expect(timingTable({ latencyMs: { undo: row }, frameMs: row })).toContain(
    '| undo | 10 | 20 | 30 |\n| frame while the camera turns | 10 | 20 | 30 |\n',
  )
  expect(timingTable({})).toContain('### Browser timings, ms')
})
