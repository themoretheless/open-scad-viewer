import type { DirectBody, DirectDocument } from '../app/directModeling'
import { DirectInputError } from '../i18n/kernelErrors'
import { len, polylineArcLength, samplePolylinePlacements, translation, unit, type Vec3 } from './pathPlacementMath'
import type { SolidInstanceBatchCache } from './solidInstanceBatchCache'
import { resolveSolidInstances } from './solidInstances'

/**
 * Linked-instance arrays. `step` repeats at a fixed spacing, `extent` spreads
 * `count` placements over a total span, `path` spaces them by arc length along
 * a polyline (for example a sampled curve), optionally turning each copy with
 * the path tangent. A `closed` path spreads `count` placements evenly around the
 * loop so the last copy does not land on the source. Placements exclude the
 * source itself.
 */
export type SolidInstanceArraySpec =
  | { kind: 'step'; direction: Vec3; step: number; count: number }
  | { kind: 'extent'; direction: Vec3; extent: number; count: number }
  | { kind: 'path'; points: Vec3[]; count: number; align?: boolean; closed?: boolean }

export const MAX_LINKED_INSTANCES = 1000
const MAX_ARRAY_COUNT = 256

const finite = (values: readonly number[]) => values.every(v => Number.isFinite(v) && Math.abs(v) <= 1e6)

function refuse(message: string): never {
  throw new DirectInputError('DIRECT_PATTERN_ARRAY', message, 'patternCount', [])
}

/** Placement matrices for the copies (the source keeps its own placement). */
export function solidInstanceArrayPlacements(spec: SolidInstanceArraySpec): number[][][] {
  if (!Number.isSafeInteger(spec.count) || spec.count < 2 || spec.count > MAX_ARRAY_COUNT)
    refuse(`Array needs 2–${MAX_ARRAY_COUNT} placements.`)
  if (spec.kind === 'step' || spec.kind === 'extent') {
    const length = spec.kind === 'step' ? spec.step : spec.extent
    if (!finite([...spec.direction, length]) || len(spec.direction) < 1e-12 || length === 0)
      refuse('Array needs a finite non-zero direction and spacing.')
    const d = unit(spec.direction),
      step = spec.kind === 'step' ? spec.step : spec.extent / (spec.count - 1)
    return Array.from({ length: spec.count - 1 }, (_, i) =>
      translation([d[0] * step * (i + 1), d[1] * step * (i + 1), d[2] * step * (i + 1)]),
    )
  }
  const points = spec.points
  if (points.length < 2 || points.length > 10_000 || !points.every(p => p.length === 3 && finite(p)))
    refuse('Path array needs 2–10000 finite points.')
  if (!(polylineArcLength(points, spec.closed === true) > 1e-9)) refuse('Path array needs a path of non-zero length.')
  return samplePolylinePlacements(points, spec.count, { closed: spec.closed, align: spec.align }).map(
    item => item.matrix,
  )
}

/**
 * Adds one linked instance of `sourceId` per placement in a single document
 * copy and one resolve. Ids are `${idPrefix}${n}` starting at 1.
 */
export function createSolidInstanceArray(
  document: DirectDocument,
  sourceId: string,
  idPrefix: string,
  placements: readonly number[][][],
  cache?: SolidInstanceBatchCache,
): DirectDocument {
  const source = document.bodies.find(body => body.id === sourceId)
  if (!source || source.instance)
    throw new DirectInputError(
      'DIRECT_PATTERN_SOURCE',
      'Select an independent source body.',
      undefined,
      source ? [source.id] : [],
    )
  const taken = new Set(
    [...document.bodies, ...document.sketches, ...(document.curves ?? []), ...(document.surfaces ?? [])].map(o => o.id),
  )
  const ids = placements.map((_, i) => `${idPrefix}${i + 1}`)
  if (!idPrefix || ids.some(id => id.length > 200 || taken.has(id))) refuse('Array instances need unique object IDs.')
  if (document.bodies.filter(b => b.instance).length + placements.length > MAX_LINKED_INSTANCES)
    refuse(`Arrays exceed ${MAX_LINKED_INSTANCES} linked instances.`)
  const next = structuredClone(document)
  const { livePattern: _pattern, ...template } = next.bodies.find(body => body.id === sourceId)!
  const name = source.name.slice(0, 80)
  next.bodies.push(
    ...placements.map((matrix, i): DirectBody => ({
      ...structuredClone(template),
      id: ids[i]!,
      name: `${name} · ${i + 2}`,
      instance: { sourceId, matrix: structuredClone(matrix) },
    })),
  )
  return resolveSolidInstances(next, cache)
}
