import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { parsePhotoCalibration } from '../src/app/photogrammetry/calibration'
import { chessboardGroup, validChessboard, withCalibrationGroup } from '../src/app/photogrammetry/chessboard'
import { PhotogrammetryKernel } from '../src/app/photogrammetry/kernel'

const lens = { fx: 700, fy: 690, cx: 322, cy: 236 }
const [columns, rows, width, height] = [7, 5, 640, 480]
type V3 = [number, number, number]
const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
const unit = (a: V3): V3 => a.map(v => v / Math.hypot(...a)) as V3

/** A printed board seen from `center`, four rays for every pixel. */
function boardPhoto(center: V3): Uint8Array {
  const z = unit([3 - center[0], 2 - center[1], -center[2]]),
    x = unit(cross([0.1, 1, 0], z)),
    y = cross(z, x)
  const shade = (px: number, py: number) => {
    const a = (px - lens.cx) / lens.fx,
      b = (py - lens.cy) / lens.fy
    const ray = [0, 1, 2].map(k => a * x[k]! + b * y[k]! + z[k]!)
    const t = -center[2] / ray[2]!
    const u = center[0] + t * ray[0]!,
      v = center[1] + t * ray[1]!
    if (u < -1 || v < -1 || u >= columns || v >= rows) return 235
    return (Math.floor(u) + Math.floor(v)) % 2 === 0 ? 25 : 235
  }
  const rgb = new Uint8Array(width * height * 3)
  for (let py = 0, i = 0; py < height; py++)
    for (let px = 0; px < width; px++, i += 3) {
      let sum = 0
      for (const dx of [-0.25, 0.25]) for (const dy of [-0.25, 0.25]) sum += shade(px + dx, py + dy) / 4
      rgb.fill(sum, i, i + 3)
    }
  return rgb
}

it('measures the lens from photos of a chessboard and writes it as a calibration group', () => {
  const kernel = new PhotogrammetryKernel(new WebAssembly.Module(readFileSync('public/wasm/photogrammetry.wasm')))
  try {
    expect(() => kernel.chessboard(columns, rows)).toThrow(/Add photos/)
    for (let i = 0; i < 6; i++) {
      const a = i * 1.1
      const rgb = boardPhoto([3 + 4 * Math.cos(a), 2 + 4 * Math.sin(a), -10])
      kernel.add({ width, height, focal: 500, rgb })
    }
    kernel.add({ width, height, focal: 500, rgb: new Uint8Array(width * height * 3).fill(128) })
    const measured = kernel.chessboard(columns, rows)
    expect(measured.photoRms.map(rms => rms !== null)).toEqual([true, true, true, true, true, true, false])
    expect(measured.rms).toBeLessThan(0.2)
    expect(Math.abs(measured.fx - lens.fx)).toBeLessThan(4)
    expect(Math.abs(measured.fy - lens.fy)).toBeLessThan(4)
    expect(() => kernel.chessboard(columns + 1, rows)).toThrow(/visible in 0 of 7/)
    expect(() => kernel.chessboard(2, rows)).toThrow(/3 to 32/)

    // The file states the lens in pixels of the original, four times larger here.
    const group = chessboardGroup(measured, { width: 2560, height: 1920 }, { columns, rows }, '2026-12-26')
    expect(group.fx).toBeCloseTo(4 * measured.fx, 9)
    expect(group.cx).toBeCloseTo(4 * (measured.cx + 0.5) - 0.5, 9)
    const document = withCalibrationGroup(withCalibrationGroup(null, group), group)
    expect(parsePhotoCalibration(JSON.stringify(document))).toEqual(document)
    expect(document.groups).toHaveLength(1)
  } finally {
    kernel.clear()
  }
})

it('accepts boards of 3 to 32 inner corners', () => {
  expect(validChessboard(8, 6)).toBe(true)
  for (const board of [[2, 6] as const, [8, 33] as const, [8.5, 6] as const, [Number.NaN, 6] as const])
    expect(validChessboard(board[0], board[1])).toBe(false)
})
