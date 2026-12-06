import { describe, expect, it } from 'vitest'
import { CUP_DEFAULTS, generateCupScad } from '../src/app/cupGenerator'
import { compileOpenSCAD } from '../src/language/openscadCompiler'

const viewerProfile = { languageProfile: 'openscad-viewer-subset@1' as const }

describe('cup generator', () => {
  it('generates a viewer-compatible SCAD document with defaults', () => {
    const source = generateCupScad()
    expect(source).toContain('vase_mode = true;')
    expect(source).toContain(`bottom_diameter = ${CUP_DEFAULTS.bottom_diameter};`)
    expect(source).toContain(`top_diameter = ${CUP_DEFAULTS.top_diameter};`)
    expect(source).toContain('rotate_extrude')
    expect(source).not.toMatch(/^\s*function\s+\w+\s*\(/m)
    expect(() => compileOpenSCAD(source, viewerProfile)).not.toThrow()
  })

  it('applies hollow mode and clamps out-of-range parameters', () => {
    const source = generateCupScad({
      vase_mode: false,
      bottom_diameter: 1,
      top_diameter: 500,
      height: 999,
      bottom_thickness: -1,
      wall_thickness: 99,
      base_chamfer: -3,
      floor_fillet: 99,
      rim_round: 99,
      barrel: -100,
      profile_steps: 999,
      segments: 1,
    })
    expect(source).toContain('vase_mode = false;')
    expect(source).toContain('bottom_diameter = 40;')
    expect(source).toContain('top_diameter = 180;')
    expect(source).toContain('height = 180;')
    expect(source).toContain('bottom_thickness = 0.8;')
    expect(source).toContain('wall_thickness = 5;')
    expect(source).toContain('base_chamfer = 0;')
    expect(source).toContain('floor_fillet = 15;')
    expect(source).toContain('rim_round = 6;')
    expect(source).toContain('barrel = -10;')
    expect(source).toContain('profile_steps = 48;')
    expect(source).toContain('segments = 24;')
    expect(() => compileOpenSCAD(source, viewerProfile)).not.toThrow()
  })

  it('falls back to defaults for non-finite and malformed values', () => {
    const source = generateCupScad({
      bottom_diameter: Number.NaN,
      top_diameter: Number.POSITIVE_INFINITY,
      height: 'bad',
      wall_thickness: null,
      vase_mode: 'not-a-boolean',
    })
    expect(source).toContain(`bottom_diameter = ${CUP_DEFAULTS.bottom_diameter};`)
    expect(source).toContain(`top_diameter = ${CUP_DEFAULTS.top_diameter};`)
    expect(source).toContain(`height = ${CUP_DEFAULTS.height};`)
    expect(source).toContain(`wall_thickness = ${CUP_DEFAULTS.wall_thickness};`)
    expect(source).toContain('vase_mode = true;')
    expect(() => compileOpenSCAD(source, viewerProfile)).not.toThrow()
  })
})
