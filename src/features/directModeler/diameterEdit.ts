import type { NurbsSurface } from '../../kernel/nurbsSurface'

/**
 * Diameter of a cylindrical face stored as a rational quadratic circle net:
 * one exact 90° patch with three control points, or the full four-span circle
 * with nine control points, extruded linearly along the other parameter.
 * Stock builders use quarter patches, the STEP importer keeps a full net;
 * other shapes and weights return undefined so callers do not offer a
 * diameter input where the offset is not a radius change.
 */
export function cylindricalDiameter(surface: NurbsSurface): number | undefined {
  const rows = surface.controlPoints.length
  const cols = surface.controlPoints[0]?.length ?? 0
  if (rows < 2 || cols < 2) return undefined
  let rings: number[][][] | undefined
  let weightRings: number[][] | undefined
  if (surface.degreeU === 2 && surface.degreeV === 1 && (rows === 3 || rows === 9) && cols === 2) {
    // rows vary along the circle, columns along the extrusion.
    rings = [0, 1].map(column => surface.controlPoints.map(row => row[column]!))
    weightRings = [0, 1].map(column => surface.weights.map(row => row[column]!))
  } else if (surface.degreeV === 2 && surface.degreeU === 1 && rows === 2 && (cols === 3 || cols === 9)) {
    rings = [0, 1].map(row => surface.controlPoints[row]!.slice())
    weightRings = [0, 1].map(row => surface.weights[row]!.slice())
  } else {
    return undefined
  }
  const distance = (a: number[], b: number[]) => Math.hypot(a[0]! - b[0]!, a[1]! - b[1]!, a[2]! - b[2]!)
  const ringWeightsMatch = (weights: number[], count: number): boolean => {
    if (weights.length !== count || !(weights[0]! > 0) || !Number.isFinite(weights[0])) return false
    const low = weights[0]!
    const high = low * Math.SQRT1_2
    return weights.every((weight, index) => {
      const expected = index % 2 === 0 ? low : high
      return Number.isFinite(weight) && Math.abs(weight - expected) <= 1e-7 * low
    })
  }
  const ringDiameter = (ring: number[][], weights: number[]): number | undefined => {
    if (!ringWeightsMatch(weights, ring.length)) return undefined
    if (ring.length === 3) {
      // One 90° quarter arc: the shoulder P1 is the tangents' intersection,
      // both control legs equal the radius and the chord is r·√2. Rejecting
      // other rational arcs keeps the diameter field honest after a split.
      const legA = distance(ring[0]!, ring[1]!)
      const legB = distance(ring[1]!, ring[2]!)
      const chord = distance(ring[0]!, ring[2]!)
      const scale = Math.max(1, legA, legB, chord)
      if (!(legA > 0) || !Number.isFinite(legA) || Math.abs(legA - legB) > 1e-9 * scale) return undefined
      if (Math.abs(chord - Math.SQRT2 * legA) > 1e-9 * scale) return undefined
      return 2 * legA
    }
    if (ring.length !== 9) return undefined
    // Full four-quadrant circle: even control points sit on the circle and
    // odd shoulders at r·√2. Index 4 is the 180° counterpart of index 0.
    const centre = [0, 1, 2].map(axis => (ring[0]![axis]! + ring[4]![axis]!) * 0.5)
    const across = distance(ring[0]!, ring[4]!)
    if (!(across > 0) || !Number.isFinite(across)) return undefined
    const radius = across * 0.5
    const scale = Math.max(1, radius)
    for (const [index, point] of ring.entries()) {
      const expected = index % 2 === 0 ? radius : radius * Math.SQRT2
      const actual = Math.hypot(point[0]! - centre[0]!, point[1]! - centre[1]!, point[2]! - centre[2]!)
      if (!Number.isFinite(actual) || Math.abs(actual - expected) > 1e-9 * scale) return undefined
    }
    return across
  }
  const diameter = ringDiameter(rings[0]!, weightRings[0]!)
  const other = ringDiameter(rings[1]!, weightRings[1]!)
  if (diameter === undefined || other === undefined) return undefined
  if (Math.abs(diameter - other) > 1e-9 * Math.max(1, diameter)) return undefined
  const shift = (i: number) => {
    const a = rings![0]![i]!,
      b = rings![1]![i]!
    return [b[0]! - a[0]!, b[1]! - a[1]!, b[2]! - a[2]!] as const
  }
  const base = shift(0)
  for (let i = 1; i < rings[0]!.length; i++) {
    const current = shift(i)
    if (
      current.some((value, k) => Math.abs(value - base[k]!) > 1e-9 * Math.max(1, Math.abs(value), Math.abs(base[k]!)))
    )
      return undefined
  }
  return diameter
}

/** A cylinder offset moves its radius by `distanceMm`; diameter changes by twice that. */
export function diameterOffsetMm(baseDiameterMm: number, nextDiameterMm: number): number {
  return (nextDiameterMm - baseDiameterMm) / 2
}
