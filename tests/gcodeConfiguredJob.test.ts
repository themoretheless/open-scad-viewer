import { describe, it, expect } from 'vitest'
import { emitPolygonMeshGcodeJob, inspectGcode } from '../src/kernel/geometry/polygon'
import { checkGcodePreviewJob } from '../src/fabrication/gcodePreviewProtocol'
const positions = Float64Array.from([0, 0, 0, 10, 0, 0, 10, 10, 0, 0, 10, 0, 0, 0, 2, 10, 0, 2, 10, 10, 2, 0, 10, 2])
const indices = Uint32Array.from([
  0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7,
])
describe('configured print jobs with current WASM', () => {
  it('preserves geometry across eight coordinate modes', () => {
    let baseline: number | undefined
    for (const inches of [false, true])
      for (const relativeXyz of [false, true])
        for (const relativeE of [false, true]) {
          const result = emitPolygonMeshGcodeJob({ positions, indices }, 0, 2, {
            inches,
            relativeXyz,
            relativeE,
            zHopMm: 0.5,
            startTemplate: 'G91\nG20\nM83',
          })
          expect(result.gcode).toContain('configured-job 1')
          expect(result.gcode3mfBase64.length).toBeGreaterThan(100)
          if (baseline === undefined) baseline = result.preview.printDistanceMm
          expect(result.preview.printDistanceMm).toBeCloseTo(baseline, 3)
          expect(result.preview.moves.filter(m => m.extruded).every(m => m.z <= 2.00001)).toBe(true)
        }
  })
  it('slices a whole sphere and supports it from the asked angle', () => {
    const [rings, sides, radius] = [32, 64, 20]
    const at = (i: number, j: number) => {
      const [a, b] = [(Math.PI * i) / rings, (2 * Math.PI * j) / sides]
      const across = Math.sin(a) * radius
      return [50 + across * Math.cos(b), 50 + across * Math.sin(b), radius - radius * Math.cos(a)]
    }
    const ring = (i: number) => Array.from({ length: sides }, (_, j) => at(i, j)).flat()
    const ball = {
      positions: Float64Array.from([
        ...at(0, 0),
        ...Array.from({ length: rings - 1 }, (_, i) => ring(i + 1)).flat(),
        ...at(rings, 0),
      ]),
      indices: Uint32Array.from(
        Array.from({ length: rings }, (_, i) =>
          Array.from({ length: sides }, (_, j) => {
            const v = (row: number, k: number) =>
              row === 0 ? 0 : row === rings ? 1 + (rings - 1) * sides : 1 + (row - 1) * sides + (k % sides)
            const [a, b, c, d] = [v(i, j), v(i, j + 1), v(i + 1, j + 1), v(i + 1, j)]
            return [...(i ? [a, b, c] : []), ...(i < rings - 1 ? [a, c, d] : [])]
          }).flat(),
        ).flat(),
      ),
    }
    const settings = { layerHeightMm: 0.2, infillSpacingMm: 5 }
    const plain = emitPolygonMeshGcodeJob(ball, 0, 2 * radius, settings)
    const held = emitPolygonMeshGcodeJob(ball, 0, 2 * radius, { ...settings, supportAngleDeg: 45 })
    expect(plain.layerCount).toBeGreaterThanOrEqual(198)
    expect(plain.supportLayerCount).toBe(0)
    // Faces lean more than 45 degrees below r - r / sqrt(2) = 5.86 mm.
    expect(held.supportLayerCount).toBeGreaterThan(22)
    expect(held.supportLayerCount).toBeLessThan(33)
    expect(held.preview.extrusionMm).toBeGreaterThan(plain.preview.extrusionMm)
  })
  it('transports per-tool targets and explicit unverified lines', () => {
    const result = inspectGcode(
      ';FLAVOR:Marlin\nM104 T1 S210\nT0\nM109 R180\nM207 S0.8\nG10\nG11\nG1 X10 Y0 Z0 E1 F600',
    )
    expect(result.firmware?.tools?.find(t => t.id === 1)?.targetC).toBe(210)
    expect(result.firmware?.tools?.find(t => t.id === 0)?.targetC).toBe(180)
    expect(result.firmware?.events?.some(e => e.wait === 'HeatingOrCooling')).toBe(true)
  })
  it('validates template and coordinate settings before worker dispatch', () => {
    const mesh = {
      vertices: new Float32Array(18),
      indices: Uint32Array.from([0, 1, 2]),
      transform: Float32Array.from([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
    }
    const job = {
      kind: 'job' as const,
      mesh,
      zMin: 0,
      zMax: 2,
      settings: { relativeXyz: true, startTemplate: 'G91', zHopMm: 0.5, chamberTempC: 0 },
    }
    expect(() => checkGcodePreviewJob(job)).not.toThrow()
    expect(() => checkGcodePreviewJob({ ...job, settings: { startTemplate: '\0' } })).toThrow()
    expect(() => checkGcodePreviewJob({ ...job, settings: { zHopMm: 101 } })).toThrow()
    expect(() => checkGcodePreviewJob({ ...job, settings: { chamberTempC: 151 } })).toThrow()
    expect(() => checkGcodePreviewJob({ ...job, settings: { supportAngleDeg: 0 } })).not.toThrow()
    expect(() => checkGcodePreviewJob({ ...job, settings: { supportAngleDeg: 90 } })).toThrow()
  })
})
