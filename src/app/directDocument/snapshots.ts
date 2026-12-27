import { countOperation } from '../../dev/operationCounters'
import { stringifyMeshJson } from '../../exchange/meshJson'
import { sameMeshJson } from '../../exchange/sameMeshJson'
import { cloneDocumentTree } from '../documentClone'
import { packHistoryText, sweepHistoryTextPool, unpackHistoryText, type HistoryText } from '../historyText'
import type { DirectBody, DirectDocument } from './model'

/** Inactive snapshots retain compact text only; at most one current state owns geometry. */
export type DirectSnapshot = HistoryText

const COLLECTIONS: ReadonlySet<string> = new Set(['sketches', 'bodies', 'curves', 'surfaces', 'sourceBodies'])
const isCollection = (key: string, value: unknown): value is unknown[] => COLLECTIONS.has(key) && Array.isArray(value)
const isObject = (item: unknown): item is object => !!item && typeof item === 'object'
const fieldsOf = (document: DirectDocument) => document as unknown as Record<string, unknown>

/** One collection item exactly as `serializeDirectDocument` writes it. */
const serializeDocumentItem = (key: string, item: unknown): string => {
  if (key === 'bodies' && isObject(item) && (item as DirectBody).instance) {
    const { mesh: _mesh, brep: _brep, ...linked } = item as DirectBody
    return stringifyMeshJson(linked)
  }
  return stringifyMeshJson(item) ?? 'null'
}

export const sameSnapshotText = (a: DirectSnapshot, b: DirectSnapshot): boolean => {
  if (a.characters !== b.characters) return false
  if (a.chunks.length === b.chunks.length && a.chunks.every((chunk, i) => chunk === b.chunks[i])) return true
  return unpackHistoryText(a) === unpackHistoryText(b)
}

/** A copy for the history to own. The geometry of a linked body follows from its source and is not a
 * part of any snapshot, so it stays the geometry of the published document: a large assembly holds
 * a thousand of these, and copying them blocks the page. */
function ownedItem(item: object): object {
  const { instance, mesh, brep } = item as Partial<DirectBody>
  if (!instance || !mesh) return cloneDocumentTree(item)
  const own = cloneDocumentTree({ ...item, mesh: null, ...(brep && { brep: null }) })
  return Object.assign(own, { mesh, ...(brep && { brep }) })
}

interface Fragment {
  text: string
  chunks?: readonly string[]
}

/** Texts and owned copies of the objects that the states of one history share. */
export class SnapshotStore {
  private textPool = new Map<string, string>()
  /** Serialized form of history-owned collection items, by object identity. Owned items never
   * escape (readers get copies), so an unchanged item is serialized and chunked once. */
  private fragments = new WeakMap<object, Fragment>()
  /** Published item (UI document, worker result) -> the copy this history owns. Relies on
   * published documents not being mutated in place, the rule `canonicalText` already relies on. */
  private twins = new WeakMap<object, object>()
  /** Candidate linked body -> the published one whose cached geometry it was just found equal to. */
  private equalGeometry = new WeakMap<object, object>()

  private fragment(key: string, item: unknown): Fragment {
    if (!isObject(item)) return { text: serializeDocumentItem(key, item) }
    let entry = this.fragments.get(item)
    if (!entry) {
      entry = { text: serializeDocumentItem(key, item) }
      this.fragments.set(item, entry)
    }
    return entry
  }

  private pooled(part: string): string {
    let shared = this.textPool.get(part)
    if (shared === undefined) {
      shared = part
      this.textPool.set(part, shared)
    }
    return shared
  }

  /** The snapshot of `serializeDirectDocument(document)`, assembled from per-item fragments.
   * Chunk boundaries depend only on the items, so equal items share chunks across snapshots. */
  pack(document: DirectDocument): DirectSnapshot {
    const chunks: string[] = []
    let characters = 0,
      glue = '{',
      first = true
    const flush = () => {
      if (glue) {
        chunks.push(this.pooled(glue))
        characters += glue.length
        glue = ''
      }
    }
    for (const [key, value] of Object.entries(fieldsOf(document))) {
      if (isCollection(key, value)) {
        glue += (first ? '' : ',') + JSON.stringify(key) + ':['
        for (let i = 0; i < value.length; i++) {
          if (i) glue += ','
          const entry = this.fragment(key, value[i])
          entry.chunks ??= packHistoryText(entry.text, this.textPool).chunks
          flush()
          for (const chunk of entry.chunks) chunks.push(chunk)
          characters += entry.text.length
        }
        glue += ']'
      } else {
        const text = stringifyMeshJson(value)
        if (text === undefined) continue
        glue += (first ? '' : ',') + JSON.stringify(key) + ':' + text
      }
      first = false
    }
    glue += '}'
    flush()
    return { chunks, characters }
  }

  /** `serializeDirectDocument(document)` through the fragment cache (no chunking).
   * A published copy serializes like the owned item it twins, whose text is usually cached. */
  text(document: DirectDocument): string {
    const own = (item: unknown) => (isObject(item) && this.twins.get(item)) || item
    return this.join(document, (key, item) => this.fragment(key, own(item)).text)
  }

  private join(document: DirectDocument, itemText: (key: string, item: unknown) => string): string {
    const parts: string[] = []
    for (const [key, value] of Object.entries(fieldsOf(document))) {
      const text = isCollection(key, value)
        ? `[${value.map(item => itemText(key, item)).join(',')}]`
        : stringifyMeshJson(value)
      if (text !== undefined) parts.push(JSON.stringify(key) + ':' + text)
    }
    return '{' + parts.join(',') + '}'
  }

  /** A history-owned copy of a validated document. Items this history already owns a copy of
   * (same published object, or equal to the current state's item with that id) are reused, so
   * committing a result that shares most objects with the previous state copies only the rest. */
  adopt(loaded: DirectDocument, current: DirectDocument | undefined): DirectDocument {
    countOperation('documentClones')
    const out: Record<string, unknown> = {}
    for (const [key, value] of Object.entries(fieldsOf(loaded))) {
      if (!isCollection(key, value)) {
        out[key] = cloneDocumentTree(value)
        continue
      }
      let known: Map<string, object> | undefined
      out[key] = value.map((item: unknown) => {
        if (!isObject(item)) return cloneDocumentTree(item)
        let own = this.twins.get(item)
        if (own) return own
        if (!known) {
          known = new Map()
          const items = current && fieldsOf(current)[key]
          if (Array.isArray(items))
            for (const old of items as { id: string }[]) if (old && typeof old.id === 'string') known.set(old.id, old)
        }
        const previous = known.get((item as { id: string }).id)
        own = previous && sameMeshJson(previous, item) ? previous : ownedItem(item)
        this.twins.set(item, own)
        return own
      })
    }
    return out as unknown as DirectDocument
  }

  /** Links a fresh copy of the current state to the owned items it was copied from. */
  link(copy: DirectDocument, own: DirectDocument) {
    for (const key of COLLECTIONS) {
      const published = fieldsOf(copy)[key],
        owned = fieldsOf(own)[key]
      if (!Array.isArray(published) || !Array.isArray(owned) || published.length !== owned.length) continue
      for (let i = 0; i < published.length; i++)
        if (isObject(published[i]) && isObject(owned[i])) this.twins.set(published[i], owned[i])
    }
  }

  /** Whether a candidate keeps the geometry of a published linked body. The answer is remembered
   * for `commitText` of the same candidate, which would otherwise compare every body again. */
  keepsGeometry(candidate: DirectBody, published: DirectBody): boolean {
    const same = sameMeshJson(
      { mesh: candidate.mesh, brep: candidate.brep },
      { mesh: published.mesh, brep: published.brep },
    )
    const owned = same ? this.twins.get(published) : undefined
    if (owned) this.equalGeometry.set(candidate, owned)
    return same
  }

  /** `stringifyMeshJson(document)` for the authoritative parser, leaving out the cached geometry
   * of a linked instance when it equals the geometry the current state holds for that instance.
   * The parser rebuilds instance geometry from the source either way; omitting an unchanged
   * cache only skips serializing, parsing and re-checking geometry this history itself resolved.
   * A cache that differs from the current state is still sent and checked, unless `derivedNew`
   * says that the geometry of new linked bodies was derived here as well. */
  commitText(document: DirectDocument, current: DirectDocument | undefined, derivedNew = false): string {
    if (!current) return stringifyMeshJson(document)
    const owned = new Set<unknown>()
    for (const key of COLLECTIONS) {
      const items = fieldsOf(current)[key]
      if (Array.isArray(items)) for (const item of items) owned.add(item)
    }
    const bodies = new Map(current.bodies.map(body => [body.id, body]))
    return this.join(document, (key, item) => {
      if (!isObject(item)) return stringifyMeshJson(item) ?? 'null'
      // A published copy of an owned item (not mutated in place, as `twins` assumes) is unchanged:
      // the snapshot already holds its text, without the derived geometry of a linked body.
      const own = this.twins.get(item)
      if (own && owned.has(own)) return this.fragment(key, own).text
      const body = item as DirectBody
      if (key !== 'bodies' || !body.instance || body.mesh === undefined) return stringifyMeshJson(item)
      const old = bodies.get(body.id)
      const same = old
        ? (derivedNew && this.equalGeometry.get(body) === old) ||
          (!!old.instance && sameMeshJson(old.mesh, body.mesh) && sameMeshJson(old.brep, body.brep))
        : derivedNew
      return same ? serializeDocumentItem(key, body) : stringifyMeshJson(body)
    })
  }

  /** Drops texts that no listed snapshot uses; returns the characters they still hold. */
  sweep(snapshots: readonly DirectSnapshot[]): number {
    return sweepHistoryTextPool(this.textPool, [...snapshots])
  }
}
