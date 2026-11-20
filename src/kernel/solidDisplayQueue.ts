import type { MainSolidJob } from './mainSolidProtocol'
import type { DirectBody } from '../app/directModeling'
import { SolidDisplayCache, solidDisplayKey, type DisplayMesh } from './solidDisplayCache'
type DisplayJob = Extract<MainSolidJob, { kind: 'displayMesh' }>
type DisplayBatchJob = Extract<MainSolidJob, { kind: 'displayMeshBatch' }>
interface DisplayPort {
  run(job: DisplayJob): Promise<DisplayMesh>
  runBatch?(job: DisplayBatchJob): Promise<(DisplayMesh | null)[]>
  cancel(): void
}
function yieldDisplayScan(): Promise<void> {
  return new Promise(resolve => {
    const channel = new MessageChannel()
    channel.port1.onmessage = () => {
      channel.port1.close()
      channel.port2.close()
      resolve()
    }
    channel.port2.postMessage(null)
  })
}
/** Reuse display topology only for resolved axis-aligned boxes on the integer grid. */
function gridBox(body: DirectBody) {
  const b = body.brep
  if (!b || body.instance || b.faces.length !== 6 || b.vertices.length !== 8 ||
      b.edges.length !== 12 || b.shells.length !== 1 || !b.shells[0]?.closed ||
      body.mesh.indices.length !== 36) return false
  if (b.edges.some(({curve}) => curve.degree !== 1 || curve.controlPoints.length !== 2) ||
      b.loops.length !== 6 || b.loops.some(loop => loop.coedges.length !== 4 ||
        loop.coedges.some(({pcurve}) => !pcurve || pcurve.degree !== 1 || pcurve.controlPoints.length !== 2))) return false
  const axes = [0,1,2].map(axis => new Set(b.vertices.map(v => v.point[axis]!)))
  if (axes.some(values => values.size !== 2 || [...values].some(x => !Number.isSafeInteger(x) || Math.abs(x) > 1e6))) return false
  return b.faces.every(({surface, holes}) => {
    if (holes.length || surface.degreeU !== 1 || surface.degreeV !== 1 ||
        surface.controlPoints.length !== 2 || surface.controlPoints.some(row => row.length !== 2) ||
        surface.weights.some(row => row.some(w => w !== 1))) return false
    const points = surface.controlPoints.flat()
    return points.every(p => axes.every((values,i) => values.has(p[i]!))) &&
      new Set(points.map(p => p.join(','))).size === 4 &&
      axes.some((_,i) => points.every(p => p[i] === points[0]![i]))
  })
}
function translatedBoxDisplay(body: DirectBody, source: DirectBody, display: DisplayMesh): DisplayMesh | undefined {
  const m = body.instance!.matrix
  if (!m.every((row,i) => row.every((v,j) => j === 3 && i < 3 ?
    Number.isSafeInteger(v) && Math.abs(v) <= 1e6 : v === Number(i === j)))) return
  const a = source.mesh, b = body.mesh
  if (a.indices.length !== b.indices.length || a.positions.length !== b.positions.length ||
      !a.indices.every((v,i) => b.indices[i] === v) ||
      !a.positions.every((v,i) => b.positions[i] === v + m[i%3]![3]!)) return
  const {flat: _flat, ...translated} = display
  const mesh = display.mesh
  return {...translated, mesh: {...mesh, positions: mesh.positions.map((v,i) => v + m[i%3]![3]!)}}
}
/** One request in flight bounds temporary response allocations. Cache publication
 * belongs to a generation; a cancelled scene never receives its old display data. */
export class SolidDisplayQueue {
  private generation = 0
  private keys = new WeakMap<DirectBody, string>()
  constructor(
    private port: DisplayPort,
    private cache: SolidDisplayCache,
    private yieldScan: () => Promise<void> = yieldDisplayScan,
  ) {}
  cancel() {
    this.generation++
    this.keys = new WeakMap()
    this.port.cancel()
  }
  /** Lookup only within the prepared scene revision; never serialize during rendering. */
  get(body: DirectBody) {
    const key = this.keys.get(body)
    return key === undefined ? undefined : this.cache.get(key)
  }
  async prepare(bodies: readonly DirectBody[]): Promise<boolean> {
    this.cancel()
    const generation = this.generation
    const requested = new Map<string, DirectBody>(),
      preparedKeys = new WeakMap<DirectBody, string>()
    let scanned = 0,
      yielded = false,
      hasCached = false,
      sliceStart = performance.now()
    for (const body of bodies)
      if (body.brep) {
        const key = solidDisplayKey(body)
        preparedKeys.set(body, this.cache.canonicalKey(key) ?? key)
        if (this.cache.get(key)) hasCached = true
        else requested.set(key, body)
        // Key construction traverses full B-rep geometry. Let input/cancellation run
        // between bounded batches rather than blocking a thousand-body scene scan.
        if ((++scanned % 32 === 0 || performance.now() - sliceStart >= 8) && scanned < bodies.length) {
          yielded = true
          await this.yieldScan()
          if (generation !== this.generation) return false
          sliceStart = performance.now()
        }
      }
    this.keys = preparedKeys
    // A render can happen while a scan yields; publish newly available cache keys
    // even when every refinement was already cached.
    let changed = yielded && hasCached
    const sourceIds = new Set(bodies.flatMap(body => body.instance ? [body.instance.sourceId] : []))
    const boxes = new Map(bodies.filter(body => sourceIds.has(body.id) && body.brep?.vertices && gridBox(body)).map(body => [body.id, body]))
    // Finish source meshes before their dependents, irrespective of outliner order.
    const sources = [], others = []
    for (const entry of requested) {
      if (boxes.has(entry[1].id)) sources.push(entry)
      else others.push(entry)
    }
    const entries = sources.concat(others)
    for (let offset = 0; offset < entries.length;) {
      let end = offset + 1
      let characters = entries[offset]![0].length
      const stop = offset < sources.length ? sources.length : entries.length
      while (this.port.runBatch && end < stop && end - offset < 16) {
        const next = entries[end]![0].length
        if (characters + next > 1_000_000) break
        characters += next
        end++
      }
      const batch = entries.slice(offset, end)
      offset = end
      for (let i = batch.length - 1; i >= 0; i--) {
        const [key, body] = batch[i]!
        const source = body.instance && boxes.get(body.instance.sourceId)
        const display = source && this.get(source)
        if (!source || !display) continue
        const translated = translatedBoxDisplay(body, source, display)
        if (!translated || solidDisplayKey(body) !== key) continue
        this.cache.set(key, translated)
        batch.splice(i, 1)
        changed = true
      }
      if (!batch.length) {
        await this.yieldScan()
        if (generation !== this.generation) return false
        continue
      }
      const items = batch.map(([, body]) => ({
        mesh: body.mesh,
        ...(body.brep !== undefined ? { brep: body.brep } : {}),
        segments: 12,
      }))
      try {
        const results = this.port.runBatch && batch.length > 1
          ? await this.port.runBatch({kind: 'displayMeshBatch', items})
          : [await this.port.run({kind: 'displayMesh', ...items[0]!})]
        if (generation !== this.generation) return false
        for (let i = 0; i < batch.length; i++) {
          const [key, body] = batch[i]!, result = results[i]
          if (!result) continue
          // Defend against in-place edits in addition to the caller's revision watcher.
          if (solidDisplayKey(body) !== key) {
            this.keys.delete(body)
            continue
          }
          this.cache.set(key, result)
          changed = true
        }
      } catch {
        if (generation !== this.generation) return false
        // A failed refinement keeps the working mesh. Continue the other bodies.
      }
    }
    return generation === this.generation && changed
  }
}
