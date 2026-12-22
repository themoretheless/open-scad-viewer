import { readdirSync, readFileSync } from 'node:fs'
import { beforeAll, describe, expect, it } from 'vitest'
import { outsideBed, parsePrinterMachine, placeOnBed, PRINTER_MACHINES } from '../src/fabrication/printerProfiles'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { emitPolygonMeshGcodeJob, inspectGcode } from '../src/kernel/geometry/polygon'

beforeAll(() => warmGeometryKernel())

/** A 20 mm cube around the origin, 5 mm above it. */
const corners = [0, 1, 2, 3, 4, 5, 6, 7].map(i => [i & 1 ? 10 : -10, i & 2 ? 10 : -10, i & 4 ? 25 : 5])
const indices = [
  0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5,
]
const bounds = { min: [-10, -10, 5], max: [10, 10, 25] } as const
const identity = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])

it('offers every profile the Rust crate ships', () => {
  const files = readdirSync('crates/gcode-core/profiles').filter(name => name.endsWith('.printer'))
  expect(PRINTER_MACHINES.map(machine => `${machine.id}.printer`).sort()).toEqual(files.sort())
  const embedded = readFileSync('crates/gcode-core/src/printer.rs', 'utf8')
  for (const file of files) expect(embedded).toContain(`../profiles/${file}`)
})

it('refuses an incomplete profile', () => {
  expect(() => parsePrinterMachine('id = x\nname = X\nflavor = other')).toThrow('flavor')
  expect(() => parsePrinterMachine('id = x\nname = X\nflavor = marlin')).toThrow('bed_x_mm')
})

describe.each(PRINTER_MACHINES)('$name', machine => {
  it('prints a centered part on the bed with the temperatures of the profile', () => {
    const placed = placeOnBed(identity, bounds, 5, 25, machine)
    expect(placed).toMatchObject({ zMin: 0, zMax: 20 })
    expect(identity[3]).toBe(0)
    const shift = [placed.transform[3]!, placed.transform[7]!, placed.transform[11]!]
    const positions = corners.flatMap(corner => corner.map((v, axis) => v + shift[axis]!))
    const job = emitPolygonMeshGcodeJob({ positions, indices }, placed.zMin, placed.zMax, {
      ...machine.toolpath,
      ...machine.job,
      homeAxes: true,
      printer: machine.id,
    })
    const { min, max } = job.preview.bounds!
    for (const axis of [0, 1]) {
      expect((min[axis]! + max[axis]!) / 2).toBeCloseTo(machine.bedSizeMm[axis]! / 2, 1)
      expect(min[axis]).toBeGreaterThan(0)
      expect(max[axis]).toBeLessThan(machine.bedSizeMm[axis]!)
    }
    expect(min[2]).toBeCloseTo(machine.toolpath.layerHeightMm, 3)
    expect(job.flavor).toBe(machine.job.flavor)
    // The commands of the machine follow homing and heating and precede the first layer.
    const at = (text: string) => job.gcode.split('\n').findIndex(line => line.startsWith(text))
    expect(at('G28')).toBeGreaterThan(0)
    expect(at(';START_GCODE')).toBeGreaterThan(at('G28'))
    expect(at(';LAYER:0')).toBeGreaterThan(at(';START_GCODE'))
    expect(at(';END_GCODE')).toBeGreaterThan(at(';LAYER:0'))
    // It opens again as a file of this app.
    const { moves } = inspectGcode(job.gcode).preview
    expect(new Set(moves.filter(move => move.extruded).map(move => move.z)).size).toBe(job.layerCount)
    for (const target of [machine.job.nozzleTempC, machine.job.bedTempC])
      expect(job.gcode).toMatch(new RegExp(`(S|TARGET=|MINIMUM=)${target}\\b`))
  })
})

it('names the axis along which a part does not fit', () => {
  const machine = PRINTER_MACHINES.find(item => item.id === 'prusa-mk3s')!
  expect(outsideBed(bounds, 5, 25, machine, true)).toBeNull()
  expect(outsideBed(bounds, 5, 25, machine, false)).toMatchObject({ axis: 'X', sizeMm: 20 })
  expect(outsideBed({ min: [0, 0, 0], max: [240, 215, 5] }, 0, 5, machine, true)).toEqual({
    axis: 'Y',
    sizeMm: 215,
    bedMm: 210,
  })
  expect(outsideBed(bounds, 0, 211, machine, true)).toMatchObject({ axis: 'Z' })
})
