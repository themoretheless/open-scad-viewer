import { describe, expect, it } from 'vitest'
import { readFileSync } from 'node:fs'
import Module from '../src/kernel/geometry/module'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { parseOpenSCAD } from '../src/language/openscadParser'
describe('own Rust CAD qualification v1', () => {
  it('preserves analytic volumes and closed boundaries in overlapping and nested CSG', async () => {
    for (const [source, volume] of [
      ['union(){cube(2);translate([1,0,0])cube(2);}', 12],
      ['intersection(){cube(2);translate([1,0,0])cube(2);}', 4],
      ['difference(){cube(2);translate([1,0,0])cube(2);}', 4],
      ['difference(){cube(4);translate([1,1,1])cube(2);}', 56],
      ['linear_extrude(3)difference(){square(4);translate([1,1])square(2);}', 36],
    ] as const) {
      const result = await parseOpenSCAD(source)
      expect(result.volume, source).toBeCloseTo(volume, 7)
      for (const mesh of result.meshes) {
        expect(mesh.topology.boundary, source).toBe(0)
        expect(mesh.topology.nonManifold, source).toBe(0)
      }
    }
  })
  it('retains concavity in Minkowski sums', async () => {
    const wasm = await Module()
    const profile = new wasm.CrossSection([
      [0, 0],
      [2, 0],
      [2, 1],
      [1, 1],
      [1, 2],
      [0, 2],
    ])
    const left = profile.extrude(1),
      right = wasm.CadSolid.cube(1)
    const sum = left.minkowskiSum(right)
    // Expanded L footprint: 3*3 minus its 1*1 missing corner, height 2.
    expect(sum.volume()).toBeCloseTo(16, 6)
    for (const handle of [profile, left, right, sum]) handle.delete()
  })
  it('supports offset erosion, projection, slicing and plane splitting', async () => {
    const wasm = await Module()
    const profile = new wasm.CrossSection([
      [0, 0],
      [4, 0],
      [4, 4],
      [0, 4],
    ])
    const eroded = profile.offset(-1, 'Miter')
    expect(eroded.area()).toBeCloseTo(4, 8)
    const mesh = profile.extrude(3)
    const projected = mesh.project(),
      sliced = mesh.slice(1)
    expect(projected.area()).toBeCloseTo(16, 8)
    expect(sliced.area()).toBeCloseTo(16, 8)
    const halves = mesh.splitByPlane([1, 0, 0], 2)
    expect(halves.map(m => m.volume())).toEqual([24, 24])
    for (const handle of [profile, eroded, mesh, projected, sliced, ...halves]) handle.delete()
    expect(() => mesh.volume()).toThrow(/deleted/i)
  })
  it('builds the complete SKADIS box without open boundaries', async () => {
    const source = readFileSync(new URL('../examples/skadis-box/skadis-dovetail.r', import.meta.url), 'utf8')
    const result = await parseOpenSCAD(compileRushFrontend(source).source)
    expect(result.meshes).toHaveLength(3)
    // Manufacturing-scale tolerance against the independently recorded box. That record has the corners of
    // offset(delta:) cut across: a square cut leaves d²·(1/sin(θ/2) − 1)²·tan(θ/2) of a corner θ.
    const cut = (d: number, degrees: number) => {
      const half = (degrees * Math.PI) / 360
      return (d * (1 / Math.sin(half) - 1)) ** 2 * Math.tan(half)
    }
    const channels = 2 * 69.75 * (cut(0.25, 45) + cut(0.25, 90))
    const elbows = 2 * 2 * 4.4 * cut(0.7, 90)
    expect(Math.abs(result.volume - (160352.6604181734 - channels - elbows))).toBeLessThan(10)
    for (const mesh of result.meshes) {
      expect(mesh.topology.boundary).toBe(0)
      expect(mesh.topology.nonManifold).toBe(0)
    }
  })
})
