import { beforeAll, expect, it } from 'vitest'
import type { DirectBody } from '../src/app/directModeling'
import { solidTopology } from '../src/app/directSolidTools'
import { createBrepBox, tessellateNurbsBrep, type NurbsBrep } from '../src/kernel/geometry/brep'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { mainSolidExpectation, mainSolidResult, type MainSolidJob } from '../src/kernel/mainSolidProtocol'
import { drillSolidHole } from '../src/kernel/solidHole'
import { lightenSolid, type SolidLightenRequest } from '../src/kernel/solidLighten'
import { solveSolidStrength, type SolidStrengthRequest, type StrengthMaterial } from '../src/kernel/solidStrength'
import { lightestInfill, lightestShape, strengthEnvelope, strengthReserve } from '../src/kernel/strengthCases'
import { projectStrengthField, strengthColor } from '../src/render/strengthMapPaint'

beforeAll(() => warmGeometryKernel())

const EVEN: StrengthMaterial = {
  youngMpa: 2000,
  layerYoungMpa: 2000,
  poisson: 0.3,
  tensionMpa: 50,
  compressionMpa: 50,
  layerTensionMpa: 50,
  layerShearMpa: 50,
}
const PRINTED: StrengthMaterial = { ...EVEN, layerYoungMpa: 1500, layerTensionMpa: 20, layerShearMpa: 15 }

function bodyOf(brep: NurbsBrep): DirectBody {
  const { positions, indices } = tessellateNurbsBrep(brep, 12)
  return { id: 'b', name: 'b', brep, mesh: { positions, indices } }
}
/** Triangles of the face that looks along the direction, and its number. */
function facing(body: DirectBody, direction: readonly number[]) {
  const faces = solidTopology(body.mesh).faces
  const score = faces.map(f => f.normal.reduce((s, x, i) => s + x * direction[i]!, 0))
  const face = score.indexOf(Math.max(...score))
  return { face, triangles: faces[face]!.triangles }
}
function shelf(change: Partial<SolidStrengthRequest> = {}, body = bodyOf(createBrepBox([0, 0, 0], [60, 10, 10]))) {
  return {
    mesh: body.mesh,
    fixed: facing(body, [-1, 0, 0]).triangles,
    loaded: facing(body, [1, 0, 0]).triangles,
    forceN: [0, 0, -20],
    buildDir: [0, 0, 1],
    cells: 1500,
    material: EVEN,
    ...change,
  } as SolidStrengthRequest
}

it('bends a shelf as beam theory says and passes the worker guard', () => {
  const request = shelf(),
    result = solveSolidStrength(request)
  const fine = result.levels[1]
  const sag = (20 * 60 ** 3) / ((3 * 2000 * 1e4) / 12) + (20 * 60 * 2.6) / ((5 / 6) * 2000 * 100)
  expect(Math.abs(fine.maxDisplacementMm / sag - 1)).toBeLessThan(0.02)
  expect(fine.balanceError).toBeLessThan(1e-6)
  expect(result.bodyResolved).toBe(true)
  expect(fine.criticalMm[0]).toBeLessThan(5)
  const expected = mainSolidExpectation({ kind: 'solidStrength', request } as MainSolidJob)
  expect(mainSolidResult(expected, result)).toBe(true)
  expect(mainSolidResult(expected, { ...result, levels: [fine] })).toBe(false)
  expect(result.buckling).toEqual({ factor: null, settled: true })
  expect(mainSolidResult(expected, { ...result, buckling: { factor: -1, settled: true } })).toBe(false)
  expect(mainSolidResult(expected, { ...result, field: { ...result.field, use: [] } })).toBe(false)
}, 180000)

it('finds the weak spot of a pulled plate on the rim of its hole', () => {
  const plate = bodyOf(createBrepBox([-30, -10, 0], [30, 10, 5]))
  const drilled = drillSolidHole(plate, facing(plate, [0, 0, 1]).face, {
    holeDiameter: 10,
    holeThrough: true,
    holeKind: 'simple',
  })
  const result = solveSolidStrength(shelf({ forceN: [500, 0, 0], cells: 5000 }, drilled))
  const fine = result.levels[1]
  // Heywood: 2 + (1 - d/W)^3 on the net section, here 10 MPa.
  const peak = (2 + 0.5 ** 3) * 10
  expect(Math.abs((fine.maxUse * 50) / peak - 1)).toBeLessThan(0.15)
  expect(Math.hypot(fine.criticalMm[0], fine.criticalMm[1])).toBeLessThan(6)
  expect(Math.abs(fine.criticalMm[0])).toBeLessThan(2)
}, 120000)

it('names the layers as the weak place of a part printed upright', () => {
  const pull = { forceN: [1000, 0, 0] as [number, number, number], material: PRINTED }
  const flat = solveSolidStrength(shelf({ ...pull, buildDir: [0, 0, 1] })).levels[1]
  const upright = solveSolidStrength(shelf({ ...pull, buildDir: [1, 0, 0] })).levels[1]
  expect(flat.mode).not.toBe('layer-tension')
  expect(upright.mode).toBe('layer-tension')
  expect(upright.maxUse).toBeGreaterThan(2 * flat.maxUse)
}, 180000)

it('finds that a thin rod folds long before its material fails', () => {
  const rod = bodyOf(createBrepBox([0, 0, 0], [100, 3, 3]))
  const result = solveSolidStrength(shelf({ forceN: [-100, 0, 0] }, rod))
  const euler = (Math.PI ** 2 * 2000 * 3 ** 4) / 12 / (4 * 100 ** 2)
  expect(result.levels[1].maxUse).toBeLessThan(0.6)
  expect(Math.abs((result.buckling.factor! * 100) / euler - 1)).toBeLessThan(0.02)
}, 180000)

it('finds the lightest infill of a shelf that keeps the reserve', async () => {
  const solve = async (density: number) => {
    const result = solveSolidStrength(shelf({ forceN: [0, 0, -40], cells: 800, infill: { wallMm: 1.2, density } }))
    return { density, reserve: strengthReserve([result]), plastic: result.levels[1].plasticVolumeMm3 }
  }
  const strong = await solve(0.3)
  const found = await lightestInfill(strong.reserve * 0.999, solve)
  expect(found!.best!.reserve).toBeGreaterThanOrEqual(strong.reserve * 0.999)
  expect(found!.best!.density).toBeLessThanOrEqual(0.3)
  expect(found!.best!.plastic).toBeLessThan(0.65 * 6000)
  expect((await lightestInfill(100, async density => ({ density, reserve: 1 })))!.best).toBeNull()
  expect(await lightestInfill(1, async () => undefined)).toBeUndefined()
}, 180000)

it('refuses a face that is both fixed and loaded, no force and an open body', () => {
  const good = shelf()
  expect(() => solveSolidStrength({ ...good, loaded: good.fixed })).toThrow()
  expect(() => solveSolidStrength({ ...good, loaded: [] })).toThrow()
  expect(() => solveSolidStrength({ ...good, forceN: [0, 0, 0] })).toThrow()
  const indices = Array.from(good.mesh.indices).slice(3)
  expect(() => solveSolidStrength({ ...good, mesh: { positions: good.mesh.positions, indices } })).toThrow()
})

it('paints the field far to near and red only at the limit', () => {
  const { field } = solveSolidStrength(shelf())
  const painted = projectStrengthField(field, -0.6, 0.45, 200)
  expect(painted.length).toBeGreaterThan(50)
  expect(painted.length).toBeLessThan(field.indices.length / 3)
  expect(painted.every((t, i) => !i || painted[i - 1]!.depth >= t.depth)).toBe(true)
  expect(painted.flatMap(t => t.points.flat()).every(x => x >= 0 && x <= 200)).toBe(true)
  expect([strengthColor(0), strengthColor(1), strengthColor(7)]).toEqual([
    'rgb(58,110,200)',
    'rgb(214,48,49)',
    'rgb(214,48,49)',
  ])
}, 180000)

it('joins load cases and lists weak spots away from the clamp', () => {
  const body = bodyOf(createBrepBox([0, 0, 0], [60, 10, 10]))
  const down = shelf({}, body),
    side = shelf({ loaded: facing(body, [0, 0, 1]).triangles, forceN: [0, 60, 0] }, body)
  const results = [down, side].map(solveSolidStrength)
  const contact = [...down.fixed, ...down.loaded]
  const envelope = strengthEnvelope(results, body.mesh, contact)
  envelope.field.use.forEach((share, i) =>
    expect(share).toBe(Math.max(results[0]!.field.use[i]!, results[1]!.field.use[i]!)),
  )
  const [worst] = envelope.spots
  // The side load spread over the top bends the shelf by w (L - x)^2 / 2.
  const bending = (60 - worst!.pointMm[0]) ** 2 / 2 / (1000 / 6) / 50
  expect(worst!.loadCase).toBe(1)
  expect(Math.abs(worst!.use / bending - 1)).toBeLessThan(0.05)
  expect(worst!.pointMm[0]).toBeGreaterThan(envelope.zoneMm)
  expect(envelope.contactUse).toBeGreaterThan(worst!.use)
  const other = solveSolidStrength(shelf({ cells: 800 }, body))
  expect(() => strengthEnvelope([results[0]!, other], body.mesh, contact)).toThrow()
}, 180000)

it('takes material out of a wide shelf and keeps its strength', () => {
  const body = bodyOf(createBrepBox([0, 0, 0], [60, 6, 30]))
  const full = shelf({}, body)
  const { fixed, loaded, mesh, buildDir, material, forceN } = full
  const request: SolidLightenRequest = {
    ...{ mesh, fixed, buildDir, material, cells: 3000, share: 0.5 },
    loaded: [loaded],
    forcesN: [forceN],
  }
  const result = lightenSolid(request)
  expect(Math.abs(result.volumeMm3 / 10800 - 0.5)).toBeLessThan(0.04)
  const expected = mainSolidExpectation({ kind: 'solidLighten', request } as MainSolidJob)
  expect(mainSolidResult(expected, result)).toBe(true)
  expect(mainSolidResult(expected, { ...result, loaded: [] })).toBe(false)
  expect(mainSolidResult(expected, { ...result, fixed: [1e9] })).toBe(false)
  const light = solveSolidStrength({ ...full, mesh: result.mesh, fixed: result.fixed, loaded: result.loaded[0]! })
  const sag = (r: typeof light) => r.levels[1].maxDisplacementMm
  expect(light.bodyResolved).toBe(true)
  expect(sag(light)).toBeLessThan(2 * sag(solveSolidStrength(full)))
  expect(() => lightenSolid({ ...request, loaded: [fixed] })).toThrow()
  expect(() => lightenSolid({ ...request, share: 0.06 })).toThrow(
    expect.objectContaining({ code: 'SOLID_LAYOUT_TOO_LITTLE' }),
  )
}, 180000)

it('finds the smallest share of the material that keeps the reserve', async () => {
  const shares: number[] = []
  const solve = (last: number) => async (share: number) => {
    shares.push(share)
    return share < last ? null : { share, reserve: 5 * share }
  }
  expect((await lightestShape(2.9, solve(0)))!.best!.share).toBe(0.6)
  expect(shares).toEqual([0.5, 0.7, 0.6])
  expect((await lightestShape(0.5, solve(0)))!.best!.share).toBe(0.2)
  expect((await lightestShape(1, solve(0.4)))!.best!.share).toBe(0.4)
  expect((await lightestShape(9, solve(0)))!.best).toBeNull()
  expect((await lightestShape(1, solve(1)))!.tried).toEqual([])
  expect(await lightestShape(1, async () => undefined)).toBeUndefined()
})
