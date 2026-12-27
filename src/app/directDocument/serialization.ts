import { stringifyMeshJson } from '../../exchange/meshJson'
import type { DirectDocument } from './model'

/** localStorage holds about 5 MB per origin; bigger documents are kept in memory only. */
export const MAX_DRAFT_CHARACTERS = 4_000_000

/** Persist each independent shape once; linked bodies retain identity and placement. */
export function serializeDirectDocument(document: DirectDocument): string {
  return stringifyMeshJson({
    ...document,
    bodies: document.bodies.map(body => {
      if (!body.instance) return body
      const { mesh: _mesh, brep: _brep, ...linked } = body
      return linked
    }),
  })
}

/** Draft form: the serialization without empty top-level `curves`/`surfaces`. With the full
 * `serialized` text of the same document, derives it without serializing geometry again. */
export function serializeDirectDraft(document: DirectDocument, serialized?: string): string {
  const record = document as unknown as Record<string, unknown>
  const strip = (key: string) =>
    (key === 'curves' || key === 'surfaces') && Array.isArray(record[key]) && !(record[key] as unknown[]).length
  const keys = Object.keys(document),
    first = keys.findIndex(strip)
  if (first < 0) return serialized ?? serializeDirectDocument(document)
  if (serialized !== undefined) {
    // The stripped keys normally sit in a short top-level tail (version, sketches, bodies, curves, surfaces, ...).
    const tailKeys = keys.slice(first)
    const tail = stringifyMeshJson(Object.fromEntries(tailKeys.map(k => [k, record[k]])))
    const kept = stringifyMeshJson(Object.fromEntries(tailKeys.filter(k => !strip(k)).map(k => [k, record[k]])))
    if (tail.length <= serialized.length && serialized.endsWith(tail.slice(1))) {
      const prefix = serialized.slice(0, serialized.length - tail.length + 1)
      if (prefix === '{') return kept
      return kept === '{}' ? prefix.slice(0, -1) + '}' : prefix + kept.slice(1)
    }
  }
  const persisted: Record<string, unknown> = { ...record }
  for (const key of keys) if (strip(key)) delete persisted[key]
  return serializeDirectDocument(persisted as unknown as DirectDocument)
}
