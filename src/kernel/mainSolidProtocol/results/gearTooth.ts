import type { DirectDocument, DirectOperation, DirectReport } from '../../geometry/brep/directEdit'
import type { NurbsBrep } from '../../geometry/brep/core'

const pair = (v: unknown): v is [number, number] => Array.isArray(v) && v.length === 2 && v.every(Number.isFinite)

/** Bind the result to the requested flank, including on an internal gear
 * with a variable number of rim arcs. Coordinates in the report are local. */
export function toothMatches(
  edit: DirectOperation<string>,
  r: DirectReport,
  source: DirectDocument['source'],
  model?: NurbsBrep,
) {
  const {
    bottomEdgeId: id,
    controlBeforeMm: a,
    controlAfterMm: b,
    tangentControlsPreserved: t,
    nominalInvoluteCertified: nominal,
    radialRangesMm: ranges,
    winding,
    piecesPerSector: width,
    residualBytesBefore: before,
    residualBytesAfter: after,
  } = r
  if (edit.kind !== 'tooth')
    return (
      r.capability !== 'gear-flank-control' &&
      [id, a, b, t, nominal, ranges, winding, width, before, after].every(x => x === undefined)
    )
  const { gear, sector, flank, pole, offsetMm } = edit
  const rings = gear.internal || gear.bore ? 2 : 1
  if (
    r.capability !== 'gear-flank-control' ||
    !id ||
    !/^e:[0-9a-f]{32}$/.test(id) ||
    r.sourceFaces !== r.resultFaces ||
    !pair(a) ||
    !pair(b) ||
    a.every((x, i) => x === b[i]) ||
    a.some((x, i) => x + offsetMm[i]! !== b[i]) ||
    typeof t !== 'boolean' ||
    (edit.preserveTangents && !t) ||
    nominal !== false ||
    (width !== 4 && width !== 6) ||
    ![before, after].every(x => x !== undefined && Number.isSafeInteger(x) && x >= 0) ||
    !Array.isArray(winding) ||
    winding.length !== rings ||
    winding[0] !== 1 ||
    (rings === 2 && winding[1] !== -1) ||
    !Array.isArray(ranges) ||
    ranges.length !== rings ||
    !ranges.every(x => pair(x) && x[0] > 0 && x[1] >= x[0]) ||
    (rings === 2 && ranges[1]![1] >= ranges[0]![0])
  )
    return false
  const layers = gear.herringbone && gear.helixAngle ? 2 : 1
  const count = (r.resultFaces - 2) / layers
  const arcs = count - width * gear.teeth
  if (!Number.isInteger(arcs) || (rings === 1 ? arcs !== 0 : arcs < 4 || arcs > 128)) return false
  if (!model) return true
  const start = (gear.internal ? arcs : 0) + width * sector
  const index = model.topologyIds?.edges.indexOf(id) ?? -1
  const flanks = model.edges
    .slice(start, start + width)
    .map((e, i) => (e.curve.degree > 2 ? i + start : -1))
    .filter(i => i >= 0)
  const c = model.edges[index]?.curve.controlPoints
  const point = c?.[pole]
  if (
    flanks.length !== 2 ||
    flanks[flank] !== index ||
    !c ||
    !point ||
    pole >= c.length - 1 ||
    t !== (pole > 1 && pole < c.length - 2)
  )
    return false
  const m = 'kind' in source && source.kind === 'placed' ? source.matrix : undefined
  return (
    point.length === 3 &&
    point.every((x, i) => {
      const row = m?.[i]
      const value = row ? row[0]! * b[0] + row[1]! * b[1] + row[3]! : (b[i] ?? 0)
      return (
        Number.isFinite(x) &&
        Number.isFinite(value) &&
        Math.abs(x - value) <= 16 * Number.EPSILON * Math.max(1, Math.abs(x), Math.abs(value))
      )
    })
  )
}
