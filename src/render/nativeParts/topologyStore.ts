/** Named parts of the native snapshots of a scene, read once per snapshot and kept beside it. */
import type { NativeGeometryArtifact } from '../../core/nativeGeometry'
import type { NativeTopology } from '../../core/nativeTopology'

export type TopologyLoader = (
  source: NativeGeometryArtifact,
  signal: AbortSignal,
) => Promise<NativeTopology | null> | null

interface Entry {
  topology: NativeTopology | null
  readonly abort: AbortController
  readonly read: Promise<NativeTopology | null>
}

/** Names of a body come from its snapshot; names of a bare surface also from its place in the program. */
const keyOf = ({ kind, nodeId, revision }: NativeGeometryArtifact) =>
  kind === 'brep' ? revision : `${revision}\n${nodeId}`

export class TopologyStore {
  private readonly entries = new Map<string, Entry>()
  private live = new Set<string>()

  constructor(
    private readonly load: TopologyLoader,
    /** Called when parts arrive after they were asked for. */
    private readonly arrived: () => void,
    private readonly failed: (source: NativeGeometryArtifact, error: unknown) => void = () => {},
  ) {}

  /** The parts of a snapshot as far as they are known; asks for the missing ones. */
  get(source: NativeGeometryArtifact): NativeTopology | null {
    void this.read(source)
    return this.entries.get(keyOf(source))?.topology ?? null
  }

  read(source: NativeGeometryArtifact): Promise<NativeTopology | null> {
    const key = keyOf(source)
    const known = this.entries.get(key)
    if (known) return known.read
    const abort = new AbortController()
    const loading = this.load(source, abort.signal)
    // Without a reader the question is asked again later.
    if (!loading) return Promise.resolve(null)
    const read = loading.then(
      topology => {
        entry.topology = topology
        if (topology && !abort.signal.aborted) this.arrived()
        return topology
      },
      (error: unknown) => {
        if (!abort.signal.aborted) this.failed(source, error)
        return null
      },
    )
    const entry: Entry = { topology: null, abort, read }
    this.entries.set(key, entry)
    return read
  }

  /** Keeps the listed snapshots and those of the scene before, where a chosen part may come from. */
  retain(sources: Iterable<NativeGeometryArtifact>) {
    const live = new Set([...sources].map(keyOf))
    for (const [key, entry] of this.entries)
      if (!live.has(key) && !this.live.has(key)) {
        entry.abort.abort()
        this.entries.delete(key)
      }
    this.live = live
  }

  dispose() {
    for (const { abort } of this.entries.values()) abort.abort()
    this.entries.clear()
    this.live.clear()
  }
}
