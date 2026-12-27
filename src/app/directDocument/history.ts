import { countOperation } from '../../dev/operationCounters'
import { stringifyMeshJson } from '../../exchange/meshJson'
import { historyTransition } from '../../forma/paletteKernel.mjs'
import { SolidInstanceBatchCache } from '../../kernel/solidInstanceBatchCache'
import { cloneDocumentTree } from '../documentClone'
import { unpackHistoryText } from '../historyText'
import { emptyDirectDocument, type DirectBody, type DirectDocument } from './model'
import { parseDirectDocument } from './parsing'
import { sameSnapshotText, SnapshotStore, type DirectSnapshot } from './snapshots'

const clone = <T>(value: T): T => {
  countOperation('documentClones')
  return cloneDocumentTree(value)
}
const snapshotDocument = (snapshot: DirectSnapshot) => JSON.parse(unpackHistoryText(snapshot)) as DirectDocument

export class DirectHistory {
  private restoreGeneration = 0
  /** Synchronous commit/undo/redo re-validate on this thread; unchanged linked instances
   * reuse their transformed geometry instead of re-running the kernel for every instance. */
  private instanceCache = new SolidInstanceBatchCache()
  private store = new SnapshotStore()
  private revisions: DirectSnapshot[] = []
  private cursor = 0
  private current: DirectSnapshot & { document?: DirectDocument; restored?: DirectDocument }

  constructor(document = emptyDirectDocument()) {
    const text = stringifyMeshJson(document)
    const validated = parseDirectDocument(text, this.instanceCache)
    this.current = { ...this.store.pack(validated), document: validated }
  }

  private sweep() {
    return this.store.sweep([this.current, ...this.revisions])
  }
  private transition(operation: 'commit' | 'undo' | 'redo' | 'trim', retained = 0) {
    const previous = { chunks: this.current.chunks, characters: this.current.characters }
    const next = historyTransition(this.revisions, this.cursor, operation, previous, retained)
    if (!next) return false
    this.revisions = next.entries
    this.cursor = next.cursor
    return true
  }
  private get currentDocument(): DirectDocument {
    const restored = this.current.restored
    if (restored && !this.current.document) {
      delete this.current.restored
      // The published result may have been mutated since (UI state should not be, but the
      // history must not depend on it): keep the copy only if it still serializes to the snapshot.
      const adopted = this.store.adopt(restored, undefined)
      if (this.store.text(adopted) === unpackHistoryText(this.current)) this.current.document = adopted
    }
    return (this.current.document ??= parseDirectDocument(unpackHistoryText(this.current), this.instanceCache))
  }

  /** Export identity is metadata: retain it across existing Undo/Redo states without adding a geometry edit. */
  ensureBlenderProjectId(): string {
    if (this.currentDocument.blenderProjectId) return this.currentDocument.blenderProjectId
    const id = crypto.randomUUID()
    const stamp = (snapshot: DirectSnapshot): DirectSnapshot => {
      const document = snapshotDocument(snapshot)
      if (document.blenderProjectId) return snapshot
      document.blenderProjectId = id
      return this.store.pack(document)
    }
    this.revisions = this.revisions.map(stamp)
    this.current = { ...stamp(this.current), document: { ...this.currentDocument, blenderProjectId: id } }
    this.sweep()
    return id
  }

  /** Copies whose content is known to equal a snapshot: the UI document after a commit,
   * restore or `syncedDocument`. Autosave reuses the snapshot text instead of serializing. */
  private canonical = new WeakMap<object, DirectSnapshot>()
  /** The last registered copy: what the UI shows for the state it was registered with. */
  private published: DirectDocument | undefined
  private publish(copy: DirectDocument) {
    this.canonical.set(copy, this.current)
    this.published = copy
  }

  get document() {
    return clone(this.currentDocument)
  }
  /** A fresh copy of the current state, registered as matching the current snapshot. */
  get syncedDocument() {
    const own = this.currentDocument,
      copy = clone(own)
    this.store.link(copy, own)
    this.publish(copy)
    return copy
  }
  /** The published copy of the current state, to read and to send to a worker, never to change. */
  get view(): DirectDocument {
    const published = this.published
    return published && this.canonical.get(published) === this.current ? published : this.syncedDocument
  }
  /** The current state to build an edit from: its lists are new, its objects are the published
   * ones, so replace an object instead of changing it. Objects an edit leaves alone need no copy,
   * comparison or serialization when it is committed. */
  get draft(): DirectDocument {
    const out = { ...this.view } as Record<string, unknown>
    for (const key of Object.keys(out)) if (Array.isArray(out[key])) out[key] = [...(out[key] as unknown[])]
    return out as unknown as DirectDocument
  }
  /** Serialized current state when `document` is a registered copy of it (not mutated in place
   * afterwards, which UI state never is); otherwise undefined and the caller serializes. */
  canonicalText(document: object): string | undefined {
    const snapshot = this.canonical.get(document)
    return snapshot === this.current ? unpackHistoryText(snapshot) : undefined
  }
  /** Detached metadata projection: callers needing only identities do not copy geometry. */
  get objectIds(): string[] {
    // Async restore intentionally retains only a validated compact snapshot.
    // Reading identities must not resolve every linked instance on the UI thread.
    const d = this.current.document ?? this.current.restored ?? snapshotDocument(this.current)
    return [...d.bodies, ...d.sketches, ...(d.curves ?? []), ...(d.surfaces ?? []), ...(d.sourceBodies ?? [])].map(
      object => object.id,
    )
  }
  /** Immutable identity for consumers caching a committed snapshot across document copies. */
  get snapshotKey() {
    return unpackHistoryText(this.current)
  }
  /** Object identity of the current history state: it stays the same while that state moves
   * between the Undo, current and Redo positions, and differs for every committed edit. */
  get stateToken(): object {
    return this.current.chunks
  }
  get canUndo() {
    return this.cursor > 0
  }
  get canRedo() {
    return this.revisions.length - this.cursor > 0
  }
  get storageStats() {
    return {
      undoStates: this.cursor,
      redoStates: this.revisions.length - this.cursor,
      materializedStates: this.current.document ? 1 : 0,
      retainedCharacters: this.sweep(),
    }
  }

  commit(document: DirectDocument, validateChange?: (resolved: DirectDocument) => void) {
    this.commitValidated(parseDirectDocument(this.commitText(document), this.instanceCache), validateChange)
  }
  /** The text `commit(document)` hands to the authoritative parser, for a worker to parse instead.
   * An edit made here cannot bring a foreign cache, so new linked instances go without geometry too. */
  commitPayload(document: DirectDocument): string {
    return this.commitText(document, true)
  }
  private commitText(document: DirectDocument, derivedNew = false): string {
    const current = this.current.restored ? this.currentDocument : this.current.document
    return this.store.commitText(document, current, derivedNew)
  }
  /** Whether a candidate keeps the geometry of a published linked body; `commitPayload` of the
   * same candidate then does not compare it again. */
  keepsGeometry(candidate: DirectBody, published: DirectBody): boolean {
    return this.store.keepsGeometry(candidate, published)
  }
  /** Commits a document the caller has just produced with `parseDirectDocument` and hands over:
   * the history keeps that object as its current state without re-serializing, re-parsing or
   * copying it. The caller must not keep or mutate it afterwards (read `document` instead). */
  commitParsed(document: DirectDocument, validateChange?: (resolved: DirectDocument) => void) {
    this.commitValidated(document, validateChange)
  }
  /** Loader must run the authoritative parser; no history changes while it runs. */
  async commitAsync(
    load: () => Promise<DirectDocument>,
    validateChange?: (resolved: DirectDocument) => void,
  ): Promise<boolean> {
    const loaded = await this.loadUndisturbed(load)
    if (!loaded) return false
    this.commitValidated(this.store.adopt(loaded, this.current.document), validateChange)
    if (loaded.blenderProjectId === this.currentDocument.blenderProjectId) this.publish(loaded)
    return true
  }
  /** What `load` returns, unless the history has changed or another load has begun meanwhile. */
  private async loadUndisturbed(load: () => Promise<DirectDocument>): Promise<DirectDocument | undefined> {
    const generation = ++this.restoreGeneration,
      base = this.current
    const loaded = await load()
    return generation === this.restoreGeneration && this.current === base ? loaded : undefined
  }
  private commitValidated(next: DirectDocument, validateChange?: (resolved: DirectDocument) => void) {
    const base = this.current
    if (next.blenderProjectId === undefined) {
      const inherited = (this.current.document ?? snapshotDocument(this.current)).blenderProjectId
      if (inherited !== undefined) next.blenderProjectId = inherited
    }
    // UI policies (for example locked linked bodies) must see resolved geometry.
    // Give the policy its own copy so it cannot mutate the validated state.
    if (validateChange) validateChange(clone(next))
    if (this.current !== base) throw Error('History changed during commit validation.')
    const packed = this.store.pack(next)
    if (sameSnapshotText(packed, this.current)) return
    this.transition('commit')
    this.current = { ...packed, document: next }
    countOperation('historyCommits')
    // Count unique retained text, including the current snapshot. Keep at least
    // one undo state even when a single document exceeds the storage budget.
    while (this.transition('trim', this.sweep())) {
      /* trim excess revisions */
    }
  }

  private restore(direction: 'undo' | 'redo') {
    const d = this.revisions[direction === 'undo' ? this.cursor - 1 : this.cursor]
    if (d) {
      const document = parseDirectDocument(unpackHistoryText(d), this.instanceCache)
      this.transition(direction)
      this.current = { ...d, document }
    }
    return this.document
  }
  undo() {
    return this.restore('undo')
  }
  redo() {
    return this.restore('redo')
  }
  /** The loader must validate geometry with the authoritative parser. Startup
   * recovery replaces the baseline only if no intervening edit or cancellation occurred. */
  async resetAsync(load: () => Promise<DirectDocument>): Promise<boolean> {
    const loaded = await this.loadUndisturbed(load)
    if (!loaded) return false
    const document = this.store.adopt(loaded, this.current.document)
    this.current = { ...this.store.pack(document), document }
    this.revisions = []
    this.cursor = 0
    this.sweep()
    return true
  }
  cancelRestore() {
    this.restoreGeneration++
  }
  /** The loader must run the authoritative document parser (normally in a worker).
   * Keep both stacks intact until it succeeds against this exact history state. */
  async restoreAsync(direction: 'undo' | 'redo', load: (text: string) => Promise<DirectDocument>): Promise<boolean> {
    const index = direction === 'undo' ? this.cursor - 1 : this.cursor
    const snapshot = this.revisions[index]
    if (!snapshot) {
      this.restoreGeneration++
      return false
    }
    const loaded = await this.loadUndisturbed(() => load(unpackHistoryText(snapshot)))
    if (!loaded || this.revisions[index] !== snapshot) return false
    // A response for another snapshot cannot move the stacks. Geometry validation
    // belongs to the loader; re-parsing here would block the main thread again.
    if (this.store.text(loaded) !== unpackHistoryText(snapshot))
      throw Error('History restore returned a different document.')
    this.transition(direction)
    // Retain the compact snapshot plus the validated published result; a synchronous history
    // consumer that asks for geometry later adopts it (copying only items this history does
    // not already own) instead of re-parsing the snapshot on this thread.
    this.current = { ...snapshot, restored: loaded }
    this.publish(loaded)
    countOperation('historyRestores')
    return true
  }
}
