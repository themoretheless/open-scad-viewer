import { inspectNurbsBrep, type NurbsBrep } from './geometry/brep/core'
import {
  MM_PER_UNIT,
  fromMillimetres,
  isDocumentLengthUnit,
  stepLengthUnitEntities,
  type DocumentLengthUnit,
} from '../app/documentUnits'

const mmRow = '(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))'
const uncertainty = /^(UNCERTAINTY_MEASURE_WITH_UNIT\(LENGTH_MEASURE\()([^)]*)(\),#\d+,.*)$/

function length(mm: number, units: DocumentLengthUnit, toleranceMm = Infinity) {
  const value = fromMillimetres(mm, units)
  if (!Number.isFinite(value) || (mm !== 0 && value === 0))
    throw Error('STEP length cannot be represented in the requested document unit')
  if (Math.abs(value * MM_PER_UNIT[units] - mm) > toleranceMm / 8)
    throw Error('STEP coordinate conversion exceeds the model tolerance')
  return value
}

// The kernel authenticates each topology ID against its Merkle graph. Convert
// spatial coordinates before it signs the records. Never rewrite signed XYZ.
export function stepModelInUnits(model: NurbsBrep, units: DocumentLengthUnit): NurbsBrep {
  if (units === 'mm') return model
  if (!isDocumentLengthUnit(units)) throw Error('Unknown STEP length unit')
  // The older ABI enforces a millimetre tolerance floor, even for data
  // expressed in metres. Authorize the source before any rescaling so the
  // temporary writer input cannot conceal a gap larger than that tolerance.
  inspectNurbsBrep(model)
  const point = (p: number[]) => p.map(x => length(x, units, model.toleranceMm))
  return {
    ...model,
    vertices: model.vertices.map(v => ({ ...v, point: point(v.point) as [number, number, number] })),
    edges: model.edges.map(e => ({ ...e, curve: { ...e.curve, controlPoints: e.curve.controlPoints.map(point) } })),
    faces: model.faces.map(f => ({
      ...f,
      surface: { ...f.surface, controlPoints: f.surface.controlPoints.map(row => row.map(point)) },
    })),
  }
}

export function stepPlacementInUnits(
  transform: readonly (readonly number[])[],
  units: DocumentLengthUnit,
  toleranceMm: number,
) {
  return transform.map((row, i) => row.map((v, j) => (i < 3 && j === 3 ? length(v, units, toleranceMm) : v)))
}

/** Only for the V9 writer's own spline-only, numbered records before assembly
 * labelling. A 2D point belongs to a pcurve. Directions, weights, parameters,
 * transform scale factors and product strings are dimensionless here. */
export function stepExportUnits(text: string, units: DocumentLengthUnit = 'mm') {
  if (units === 'mm') return { text, extraEntities: 0 }
  if (!isDocumentLengthUnit(units)) throw Error('Unknown STEP length unit')
  const lines = text.split('\n')
  const start = lines.indexOf('DATA;') + 1
  const end = lines.indexOf('ENDSEC;', start)
  if (!start || end <= start) throw Error('Expected native STEP data section')
  let unitRow = -1
  let unitId = 0
  for (let i = start; i < end; i++) {
    const line = lines[i]!
    const prefix = '#' + (i - start + 1) + '='
    if (!line.startsWith(prefix) || !line.endsWith(';')) throw Error('Unexpected STEP entity layout')
    const entity = line.slice(prefix.length, -1)
    if (entity === mmRow) {
      if (unitRow >= 0) throw Error('Ambiguous STEP length contexts')
      unitRow = i
      unitId = i - start + 1
    } else if (entity.startsWith('UNCERTAINTY_MEASURE_WITH_UNIT(')) {
      const parts = uncertainty.exec(entity)
      if (!parts) throw Error('Unrecognized STEP length uncertainty')
      lines[i] = prefix + parts[1] + length(Number(parts[2]), units).toExponential(17).toUpperCase() + parts[3] + ';'
    }
  }
  if (unitRow < 0) throw Error('Missing native STEP length context')
  // Keep the original unit ID and all geometry IDs. Inch requires three
  // additional entities. Forward references are legal in Part 21.
  const declarations: string[] = []
  stepLengthUnitEntities(units, entity => {
    declarations.push(entity)
    return '#' + (end - start + declarations.length)
  })
  lines[unitRow] = '#' + unitId + '=' + declarations.pop() + ';'
  lines.splice(end, 0, ...declarations.map((v, i) => '#' + (end - start + 1 + i) + '=' + v + ';'))
  const result = lines.join('\n')
  if (new TextEncoder().encode(result).byteLength > 16 * 1024 * 1024) throw Error('STEP output exceeds 16 MiB')
  return { text: result, extraEntities: declarations.length }
}
