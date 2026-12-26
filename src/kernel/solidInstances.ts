import { expandLiveBodyPatterns, refuseLivePatternMember, releaseLivePatternMembers } from '../app/liveBodyPattern'
import type { SolidInstanceBatchCache } from './solidInstanceBatchCache'
import type { DirectDocument, DirectBody } from '../app/directModeling'
import { normalizePolygonMesh } from './geometry/polygon'
import { callGeometryRust } from './geometry/kernel'
import { stringifyMeshJson } from '../exchange/meshJson'
import { sha256Hex } from '../core/sha256'
import { expandPlacements, type SharedPlacements } from './sharedPlacements'
export interface SolidInstanceLink {
  sourceId: string
  matrix: number[][]
  pattern?: boolean
}
/** Relative world-space edit about the current mesh bounds center. */
export function transformSolidInstance(
  document: DirectDocument,
  id: string,
  delta: number[],
  axis: number[],
  angle: number,
  scale: number,
  cache?: SolidInstanceBatchCache,
): DirectDocument {
  const next = resolveSolidInstances(structuredClone(document), cache),
    body = next.bodies.find(body => body.id === id)
  if (!body?.instance) throw Error('Select a linked instance.')
  refuseLivePatternMember(next, [id])
  body.instance.matrix = callGeometryRust('cad_instance_transform', {
    mesh: body.mesh,
    matrix: body.instance.matrix,
    delta,
    axis,
    angle,
    scale,
  })
  return resolveSolidInstances(next, cache)
}
/** References point directly to an independent source; geometry math stays in Rust. */
/** A resolved body's geometry for `resolveSolidInstances` `reuse`, keys in the body's own order
 * so the rebuilt body serializes identically. */
export const resolvedInstanceGeometry = (body: DirectBody): Pick<DirectBody, 'mesh' | 'brep'> =>
  Object.fromEntries(Object.entries(body).filter(([key]) => key === 'mesh' || key === 'brep')) as Pick<
    DirectBody,
    'mesh' | 'brep'
  >
/** `reuse`: resolved geometry already validated for exactly this instance (same placement and
 * source geometry), shared as is instead of being recomputed or copied from `cache`. */
export function resolveSolidInstances(
  document: DirectDocument,
  cache?: SolidInstanceBatchCache,
  reuse?: ReadonlyMap<string, Pick<DirectBody, 'mesh' | 'brep'>>,
): DirectDocument {
  document = expandLiveBodyPatterns(document)
  const bodies = new Map(document.bodies.map(body => [body.id, body]))
  const groups = new Map<string, DirectBody[]>()
  for (const body of document.bodies) {
    if (!body.instance) continue
    const link = body.instance,
      source = bodies.get(link.sourceId)
    if (!source || source === body)
      throw Error(
        'Instance source is missing or refers to itself. Make the instance independent before deleting its source.',
      )
    if (source.instance) throw Error('Instance sources must be independent bodies; reference the original source.')
    const m = link.matrix
    if (
      !Array.isArray(m) ||
      m.length !== 4 ||
      !m.every(row => Array.isArray(row) && row.length === 4 && row.every(Number.isFinite)) ||
      m[3]!.some((x, i) => x !== (i === 3 ? 1 : 0))
    )
      throw Error('Instance placement must be a finite affine 4×4 matrix.')
    const group = groups.get(source.id) ?? []
    group.push(body)
    groups.set(source.id, group)
  }
  const geometry = new Map<string, Pick<DirectBody, 'mesh' | 'brep'>>()
  for (const [sourceId, sourceGroup] of groups) {
    let group = sourceGroup
    const source = bodies.get(sourceId)!
    if (reuse) {
      group = group.filter(body => {
        const known = reuse.get(body.id)
        if (known) geometry.set(body.id, known)
        return !known
      })
      if (!group.length) continue
    }
    const sourceText = stringifyMeshJson({ mesh: source.mesh, brep: source.brep })
    const batchSize = Math.max(1, Math.min(500, Math.floor(8_000_000 / sourceText.length)))
    // Each instance is an independent transform of the source, so results are cached per
    // (source, matrix): editing one placement re-runs only that instance, not its whole batch.
    const sourceKey = cache ? sha256Hex(sourceText) : ''
    const keyOf = (body: DirectBody) => sourceKey + JSON.stringify(body.instance!.matrix)
    const missing = cache ? ([] as DirectBody[]) : group
    if (cache)
      for (const body of group) {
        const hit = cache.get(keyOf(body))?.[0]
        if (hit) {
          normalizePolygonMesh(hit.mesh)
          geometry.set(body.id, hit)
        } else missing.push(body)
      }
    // Bound temporary native Value/transport allocations, not just the final document.
    // The kernel holds 32 bodies at a time and answers with the numbers that differ between them.
    for (let start = 0; start < missing.length; start += batchSize) {
      const batch = missing.slice(start, start + batchSize)
      const input = {
        mesh: source.mesh,
        ...(source.brep ? { brep: source.brep } : {}),
        matrices: batch.map(body => body.instance!.matrix),
        shared: true,
      }
      const result = expandPlacements(
        callGeometryRust<SharedPlacements<Pick<DirectBody, 'mesh' | 'brep'>>>('cad_instances', input),
      )
      if (result.length !== batch.length) throw Error('Instance batch returned an incomplete result.')
      result.forEach((item, i) => {
        if (cache) cache.set(keyOf(batch[i]!), [item])
        normalizePolygonMesh(item.mesh)
        geometry.set(batch[i]!.id, item)
      })
    }
  }
  const resolved = document.bodies.map(body => {
    if (!body.instance) return body
    const { mesh: _mesh, brep: _brep, ...identity } = body
    return { ...identity, ...geometry.get(body.id)! }
  })
  return { ...document, bodies: resolved }
}
export function createSolidInstance(
  document: DirectDocument,
  sourceId: string,
  id: string,
  matrix: number[][],
  cache?: SolidInstanceBatchCache,
): DirectDocument {
  const source = document.bodies.find(body => body.id === sourceId)
  if (!source || source.instance) throw Error('Choose an independent source body.')
  if (
    !id ||
    [...document.bodies, ...document.sketches, ...(document.curves ?? []), ...(document.surfaces ?? [])].some(
      item => item.id === id,
    )
  )
    throw Error('Instance needs a unique object ID.')
  const next = structuredClone(document)
  next.bodies.push({
    ...structuredClone(source),
    id,
    name: source.name.slice(0, 89) + ' · instance',
    instance: { sourceId, matrix: structuredClone(matrix) },
  })
  return resolveSolidInstances(next, cache)
}
export function detachSolidInstances(
  document: DirectDocument,
  ids: readonly string[],
  cache?: SolidInstanceBatchCache,
): DirectDocument {
  const next = resolveSolidInstances(structuredClone(document), cache)
  releaseLivePatternMembers(next, ids)
  for (const body of next.bodies) if (ids.includes(body.id)) delete body.instance
  return next
}
