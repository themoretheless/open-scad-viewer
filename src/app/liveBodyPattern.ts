import { DirectInputError } from '../i18n/kernelErrors'
import type { DirectBody, DirectDocument } from './directModeling'
import { callGeometryRust } from '../kernel/geometry/kernel'
import {
  cross,
  len,
  polylineArcLength,
  rotationAboutPoint,
  samplePolylinePlacements,
  sub,
  translation,
  unit,
  type Vec3,
} from '../kernel/pathPlacementMath'

export type LivePatternPath =
  | {
      kind: 'circle'
      center: Vec3
      normal: Vec3
      radius: number
      startAngleRad?: number
    }
  | {
      kind: 'polyline'
      points: Vec3[]
      closed?: boolean
    }

export type LiveBodyPattern =
  | { kind: 'grid'; rows: number; columns: number; spacing: [number, number] }
  | { kind: 'radial'; count: number; axis: 'x' | 'y' | 'z'; center: Vec3 }
  | { kind: 'mirror'; axis: 'x' | 'y' | 'z'; center: Vec3 }
  | {
      kind: 'path'
      path: LivePatternPath
      count: number
      orientation?: 'fixed' | 'tangent'
      omittedIndices?: number[]
    }

type PathPattern = Extract<LiveBodyPattern, { kind: 'path' }>

const finitePatternValues = (values: readonly number[]) => values.every(v => Number.isFinite(v) && Math.abs(v) <= 1e6)

function circleBasis(normal: Vec3): { n: Vec3; u: Vec3; v: Vec3 } {
  const n = unit(normal)
  if (Math.abs(n[2]) > 0.999999) {
    return { n, u: [1, 0, 0], v: [0, n[2] >= 0 ? 1 : -1, 0] }
  }
  const helper: Vec3 = Math.abs(n[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]
  const u = unit(cross(n, helper))
  return { n, u, v: unit(cross(n, u)) }
}

/** Total arc length of a live path pattern in millimetres. */
export function pathPatternArcLength(path: LivePatternPath): number {
  if (path.kind === 'circle') return 2 * Math.PI * path.radius
  return polylineArcLength(path.points, path.closed === true)
}

/** Arc-length step between adjacent placements (closed loops divide by count, open paths by count - 1). */
export function pathPatternStepMm(pattern: PathPattern): number {
  const closed = pattern.path.kind === 'circle' || pattern.path.closed === true
  return pathPatternArcLength(pattern.path) / (closed ? pattern.count : pattern.count - 1)
}

/** Stable 1-based copy placements for a live path pattern (source occupies index 0). */
export function pathPatternPlacements(pattern: PathPattern): { index: number; matrix: number[][] }[] {
  validateLivePatternInput(pattern, '')
  const omitted = new Set(pattern.omittedIndices ?? [])
  const align = pattern.orientation === 'tangent'

  if (pattern.path.kind === 'circle') {
    const { center, normal, radius, startAngleRad = 0 } = pattern.path
    const { n, u, v } = circleBasis(normal)
    const at = (theta: number): Vec3 => {
      const c = Math.cos(theta),
        s = Math.sin(theta)
      return [
        center[0] + radius * (c * u[0] + s * v[0]),
        center[1] + radius * (c * u[1] + s * v[1]),
        center[2] + radius * (c * u[2] + s * v[2]),
      ]
    }
    const start = at(startAngleRad)
    const out: { index: number; matrix: number[][] }[] = []
    for (let k = 1; k < pattern.count; k++) {
      if (omitted.has(k)) continue
      const delta = (2 * Math.PI * k) / pattern.count
      const matrix = align ? rotationAboutPoint(n, delta, center) : translation(sub(at(startAngleRad + delta), start))
      out.push({ index: k, matrix })
    }
    return out
  }

  return samplePolylinePlacements(pattern.path.points, pattern.count, {
    closed: pattern.path.closed,
    align,
    omitted,
  })
}

/** Metadata and identities stay in the host; non-path placements are calculated natively. */
export function expandLiveBodyPatterns(document: DirectDocument): DirectDocument {
  for (const b of document.bodies)
    if (b.instance?.pattern !== undefined && typeof b.instance.pattern !== 'boolean')
      throw Error('Invalid live pattern membership.')
  const independent = document.bodies.filter(body => !body.instance?.pattern)
  const ids = new Set(
    [...independent, ...document.sketches, ...(document.curves ?? []), ...(document.surfaces ?? [])].map(o => o.id),
  )
  const copies: DirectBody[] = []
  for (const source of independent) {
    if (source.livePattern === undefined) continue
    if (source.instance) throw Error('Live patterns require an independent source body.')
    const placements =
      source.livePattern.kind === 'path'
        ? pathPatternPlacements(source.livePattern)
        : callGeometryRust<number[][][]>('cad_live_pattern', { pattern: source.livePattern }).map((matrix, i) => ({
            index: i + 1,
            matrix,
          }))
    for (const { index, matrix } of placements) {
      const id = `${source.id}:pattern:${index}`
      if (id.length > 200 || ids.has(id))
        throw Error('Live pattern generated an invalid or conflicting object identity.')
      ids.add(id)
      const { livePattern: _pattern, ...body } = source
      copies.push({
        ...body,
        id,
        name: source.name.slice(0, 80) + ` · ${index + 1}`,
        instance: { sourceId: source.id, matrix, pattern: true },
      })
    }
  }
  if (copies.length + independent.filter(b => b.instance).length > 1000)
    throw Error('Live patterns exceed 1000 linked instances.')
  // Orphaned derived placements must fail rather than silently disappear on source deletion.
  for (const body of document.bodies.filter(b => b.instance?.pattern)) {
    if (!independent.some(source => source.id === body.instance!.sourceId && source.livePattern !== undefined))
      throw Error('Remove or detach the live pattern before deleting its source.')
  }
  return { ...document, bodies: [...independent, ...copies] }
}

/** Mirrors the kernel placement limits so a bad grid, radial or path count is refused with a code and its field. */
export function validateLivePatternInput(pattern: LiveBodyPattern, sourceId: string): void {
  const refs = sourceId ? [sourceId] : []
  if (pattern.kind === 'grid') {
    const { rows, columns, spacing } = pattern,
      count = rows * columns
    if (
      !Number.isSafeInteger(rows) ||
      !Number.isSafeInteger(columns) ||
      rows < 1 ||
      columns < 1 ||
      count < 2 ||
      count > 256 ||
      !finitePatternValues(spacing)
    )
      throw new DirectInputError(
        'DIRECT_PATTERN_GRID',
        'Grid needs 2–256 placements and finite spacing.',
        'patternCount',
        refs,
      )
  } else if (pattern.kind === 'radial') {
    if (
      !Number.isSafeInteger(pattern.count) ||
      pattern.count < 2 ||
      pattern.count > 256 ||
      !finitePatternValues(pattern.center)
    )
      throw new DirectInputError(
        'DIRECT_PATTERN_RADIAL',
        'Radial pattern needs 2–256 placements and a finite pivot.',
        'patternCount',
        refs,
      )
  } else if (pattern.kind === 'path') {
    const refuse = (message: string): never => {
      throw new DirectInputError('DIRECT_PATTERN_ARRAY', message, 'patternCount', refs)
    }
    if (!Number.isSafeInteger(pattern.count) || pattern.count < 2 || pattern.count > 256)
      refuse('Path pattern needs 2–256 placements.')
    if (pattern.path.kind === 'circle') {
      const { center, normal, radius, startAngleRad = 0 } = pattern.path
      if (!finitePatternValues([...center, ...normal, radius, startAngleRad]) || !(radius > 0) || len(normal) < 1e-12)
        refuse('Circle path needs a finite positive radius, center and non-zero normal.')
    } else {
      const pts = pattern.path.points
      if (pts.length < 2 || pts.length > 10_000 || !pts.every(p => p.length === 3 && finitePatternValues(p)))
        refuse('Polyline path needs 2–10000 finite 3D points.')
      if (!(pathPatternArcLength(pattern.path) > 1e-9)) refuse('Polyline path needs non-zero arc length.')
    }
    if (pattern.omittedIndices) {
      const seen = new Set<number>()
      for (const idx of pattern.omittedIndices) {
        if (!Number.isSafeInteger(idx) || idx < 1 || idx >= pattern.count || seen.has(idx))
          refuse('Omitted copy indices must be unique integers between 1 and count - 1.')
        seen.add(idx)
      }
    }
  }
}

export function setLiveBodyPattern(
  document: DirectDocument,
  sourceId: string,
  pattern: LiveBodyPattern | null,
): DirectDocument {
  const next = structuredClone(document),
    source = next.bodies.find(b => b.id === sourceId)
  if (!source || source.instance)
    throw new DirectInputError(
      'DIRECT_PATTERN_SOURCE',
      'Select an independent source body.',
      undefined,
      source ? [source.id] : [],
    )
  // Refuse invalid parameters now; otherwise they persist and fail on the next instance resolve.
  if (pattern) {
    validateLivePatternInput(pattern, sourceId)
    if (pattern.kind === 'path') pathPatternPlacements(pattern)
    else callGeometryRust<number[][][]>('cad_live_pattern', { pattern })
  }
  next.bodies = next.bodies.filter(b => !(b.instance?.pattern && b.instance.sourceId === sourceId))
  if (pattern) {
    source.livePattern = structuredClone(pattern)
    renameFormerMembers(next, sourceId)
  } else delete source.livePattern
  return next
}

/** Copies kept from an earlier array hold the identities the new one is about to generate. */
function renameFormerMembers(document: DirectDocument, sourceId: string): void {
  const renamed = new Map<string, string>()
  for (const body of document.bodies)
    if (body.id.startsWith(`${sourceId}:pattern:`) && !body.instance?.pattern) {
      const id = crypto.randomUUID()
      renamed.set(body.id, id)
      body.id = id
    }
  if (!renamed.size) return
  for (const body of document.bodies)
    if (body.instance) body.instance.sourceId = renamed.get(body.instance.sourceId) ?? body.instance.sourceId
}

/** Hide one copy of a live path pattern without renumbering sibling copy IDs. */
export function omitLivePatternCopy(document: DirectDocument, copyId: string): DirectDocument {
  const next = structuredClone(document)
  const copy = next.bodies.find(b => b.id === copyId && b.instance?.pattern)
  if (!copy?.instance)
    throw new DirectInputError('DIRECT_PATTERN_SOURCE', 'Select a live pattern copy.', undefined, [copyId])
  const source = next.bodies.find(b => b.id === copy.instance!.sourceId)
  if (!source || source.livePattern?.kind !== 'path')
    throw new DirectInputError(
      'DIRECT_PATTERN_ARRAY',
      'Only live path patterns support omitting single copies.',
      undefined,
      [copyId],
    )
  const prefix = `${source.id}:pattern:`
  const index = copyId.startsWith(prefix) ? Number(copyId.slice(prefix.length)) : NaN
  if (!Number.isSafeInteger(index) || index < 1 || index >= source.livePattern.count)
    throw new DirectInputError('DIRECT_PATTERN_ARRAY', 'Invalid live pattern copy identity.', undefined, [copyId])
  const omitted = new Set(source.livePattern.omittedIndices ?? [])
  omitted.add(index)
  source.livePattern.omittedIndices = [...omitted].sort((a, b) => a - b)
  return expandLiveBodyPatterns(next)
}

/** Restore a previously omitted copy of a live path pattern at its original ID and placement. */
export function restoreLivePatternCopy(document: DirectDocument, sourceId: string, copyIndex: number): DirectDocument {
  const next = structuredClone(document)
  const source = next.bodies.find(b => b.id === sourceId)
  if (!source || source.livePattern?.kind !== 'path')
    throw new DirectInputError('DIRECT_PATTERN_ARRAY', 'Select a live path pattern source.', undefined, [sourceId])
  const remaining = (source.livePattern.omittedIndices ?? []).filter(i => i !== copyIndex)
  if (remaining.length) source.livePattern.omittedIndices = remaining
  else delete source.livePattern.omittedIndices
  return expandLiveBodyPatterns(next)
}

/** Turns the arrays that own any of `ids` into ordinary linked copies, in place. */
export function releaseLivePatternMembers(document: DirectDocument, ids: readonly string[]): void {
  const sources = new Set(
    document.bodies.flatMap(body => (body.instance?.pattern && ids.includes(body.id) ? [body.instance.sourceId] : [])),
  )
  for (const body of document.bodies) {
    if (sources.has(body.id)) delete body.livePattern
    if (body.instance?.pattern && sources.has(body.instance.sourceId)) delete body.instance.pattern
  }
}

/** An array rebuilds its copies from its parameters, so an edit of a single one would be lost. */
export function refuseLivePatternMember(document: DirectDocument, ids: readonly string[]): void {
  const members = document.bodies.filter(
    body => body.instance?.pattern && ids.includes(body.id) && !ids.includes(body.instance.sourceId),
  )
  if (members.length)
    throw new DirectInputError(
      'DIRECT_PATTERN_MEMBER',
      'Edit the live array parameters or make the copy independent.',
      undefined,
      members.map(body => body.id),
    )
}
