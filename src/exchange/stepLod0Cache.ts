import type { DirectStepLod0Import, DirectStepLod0Shell } from '../kernel/cadStepReplica'
import { MAX_BODY_MESH_COMPONENTS } from '../core/directDocumentLimits'
import { cadCandidateActive } from '../kernel/cadCandidate'
import { sha256Hex } from '../core/sha256'
import { storageGet, storageKeys, storageRemove, storageSet } from '../core/safeStorage'

const INDEX_KEY = 'open-scad-viewer.step-lod0-index-v2.' + (cadCandidateActive ? 'candidate' : 'published')
const ENTRY_PREFIX = 'open-scad-viewer.step-lod0-v1.'
export const MAX_LOD0_MEMORY_BYTES = 32 * 1024 * 1024
export const MAX_LOD0_DURABLE_BYTES = 4 * 1024 * 1024
export const MAX_LOD0_SOURCE_INDEX_BYTES = 512 * 1024
export const MAX_LOD0_ENTRIES = 64

interface Lod0Mesh {
  positions: Float64Array
  indices: Uint32Array
}
export interface CachedStepLod0Shell extends Omit<DirectStepLod0Shell, 'mesh'> {
  mesh: Lod0Mesh
}
export interface CachedStepLod0Import extends Omit<DirectStepLod0Import, 'lod0Shells'> {
  lod0Shells: CachedStepLod0Shell[]
}
interface DocumentIndex {
  source: string
  document: Omit<DirectStepLod0Import, 'lod0Shells'>
  shellKeys: string[]
}
interface DurableIndex {
  version: 2
  documents: DocumentIndex[]
}

const memory = new Map<string, CachedStepLod0Shell>()
let memoryBytes = 0
let documents: DocumentIndex[] = []

const shellBytes = (shell: CachedStepLod0Shell) => {
  let bytes = shell.mesh.positions.byteLength + shell.mesh.indices.byteLength + shell.name.length * 2
  for (const f of shell.faces ?? []) bytes += f.normals.length * 3 * 8 + f.name.length * 2 + 64
  return bytes
}
const encodedBytes = (text: string) => new TextEncoder().encode(text).byteLength
const finite = (value: unknown) => typeof value === 'number' && Number.isFinite(value)
const validMesh = (value: unknown): value is { positions: number[]; indices: number[] } => {
  if (!value || typeof value !== 'object') return false
  const mesh = value as { positions?: unknown; indices?: unknown }
  if (
    !Array.isArray(mesh.positions) ||
    !Array.isArray(mesh.indices) ||
    mesh.positions.length < 9 ||
    mesh.positions.length > MAX_BODY_MESH_COMPONENTS ||
    mesh.positions.length % 3 ||
    mesh.indices.length < 3 ||
    mesh.indices.length > MAX_BODY_MESH_COMPONENTS ||
    mesh.indices.length % 3
  )
    return false
  const positions = mesh.positions,
    indices = mesh.indices
  return (
    positions.every(finite) &&
    indices.every(index => Number.isInteger(index) && index >= 0 && index < positions.length / 3)
  )
}
const entity = (v: number) => Number.isSafeInteger(v) && v > 0
const links = (ids: number[]) => Array.isArray(ids) && ids.every(entity) && new Set(ids).size === ids.length
const validFacets = (s: DirectStepLod0Shell) => {
  // Pinned kernels before per-face AP242 tables use a single mesh.
  if (s.sourceKind === undefined && s.faces === undefined) return s.linkedEntityId === undefined
  if (
    !s.sourceKind ||
    !['shell', 'solid', 'surface-set'].includes(s.sourceKind) ||
    (s.linkedEntityId !== null && !entity(s.linkedEntityId!)) ||
    !Array.isArray(s.faces)
  )
    return false
  let t = 0,
    v = 0
  const seen = new Set<number>()
  for (const f of s.faces) {
    if (
      !f ||
      !entity(f.entityId) ||
      seen.has(f.entityId) ||
      !entity(f.coordinatesEntityId) ||
      typeof f.name !== 'string' ||
      (f.geometricLink !== null && !entity(f.geometricLink)) ||
      f.vertexStart !== v ||
      f.triangleStart !== t ||
      !entity(f.triangleCount) ||
      !entity(f.vertexCount) ||
      f.vertexCount < 3 ||
      v + f.vertexCount > s.vertexCount ||
      t + f.triangleCount > s.triangleCount ||
      !Array.isArray(f.normals) ||
      ![0, 1, f.vertexCount].includes(f.normals.length) ||
      !f.normals.every(n => Array.isArray(n) && n.length === 3 && n.every(finite) && n.some(x => x !== 0))
    )
      return false
    seen.add(f.entityId)
    for (let i = 3 * t; i < 3 * (t + f.triangleCount); i++) {
      const k = s.mesh.indices[i]!
      if (k < v || k >= v + f.vertexCount) return false
    }
    t += f.triangleCount
    v += f.vertexCount
  }
  return t === s.triangleCount && v === s.vertexCount
}
const validShell = (value: unknown): value is DirectStepLod0Shell => {
  if (!value || typeof value !== 'object') return false
  const shell = value as DirectStepLod0Shell
  return (
    typeof shell.cacheKey === 'string' &&
    /^[0-9a-f]{64}$/.test(shell.cacheKey) &&
    entity(shell.shellEntityId) &&
    shell.source === 'step-ap242-tessellated' &&
    typeof shell.name === 'string' &&
    validMesh(shell.mesh) &&
    shell.mesh.positions.length === 3 * shell.vertexCount &&
    shell.mesh.indices.length === 3 * shell.triangleCount &&
    links(shell.exactBrepEntityIds) &&
    validFacets(shell)
  )
}
const validSummary = (d: DocumentIndex['document']) =>
  !!d &&
  d.source === 'step-ap242-tessellated' &&
  d.cacheReady === true &&
  d.requiresRetessellation === false &&
  d.exactGeometryAuthoritative === true &&
  typeof d.cacheKey === 'string' &&
  /^[0-9a-f]{64}$/.test(d.cacheKey) &&
  Array.isArray(d.diagnostics) &&
  Array.isArray(d.schemaDiagnostics) &&
  links(d.exactBrepEntityIds)

const validDocumentIndex = (value: unknown): value is DocumentIndex => {
  if (!value || typeof value !== 'object') return false
  const row = value as DocumentIndex
  return (
    typeof row.source === 'string' &&
    row.source.length <= MAX_LOD0_SOURCE_INDEX_BYTES &&
    validSummary(row.document) &&
    Array.isArray(row.shellKeys) &&
    row.shellKeys.length > 0 &&
    row.shellKeys.length <= MAX_LOD0_ENTRIES &&
    row.shellKeys.every(key => typeof key === 'string' && /^[0-9a-f]{64}$/.test(key)) &&
    new Set(row.shellKeys).size === row.shellKeys.length
  )
}
// Check the entire stored payload, including geometry, links and normals.
// The cache key alone identifies the source, not the resulting mesh bytes.
const frame = (payload: string) => sha256Hex(payload) + '\n' + payload
function unpack(raw: string) {
  const payload = raw.slice(65)
  if (raw[64] !== '\n' || sha256Hex(payload) !== raw.slice(0, 64)) throw Error('Damaged AP242 display cache')
  return JSON.parse(payload) as unknown
}
const decodeIndex = () => {
  const raw = storageGet(INDEX_KEY)
  if (!raw || encodedBytes(raw) > MAX_LOD0_SOURCE_INDEX_BYTES) return []
  try {
    const value = unpack(raw) as DurableIndex
    return value.version === 2 && Array.isArray(value.documents)
      ? value.documents.filter(validDocumentIndex).slice(0, 8)
      : []
  } catch {
    return []
  }
}
documents = decodeIndex()

const touch = (key: string) => {
  const value = memory.get(key)
  if (!value) return
  memory.delete(key)
  memory.set(key, value)
}
const evictMemory = () => {
  while (memory.size > MAX_LOD0_ENTRIES || memoryBytes > MAX_LOD0_MEMORY_BYTES) {
    const oldest = memory.keys().next().value as string | undefined
    if (!oldest) break
    const entry = memory.get(oldest)!
    memory.delete(oldest)
    memoryBytes -= shellBytes(entry)
  }
}
const putMemory = (shell: CachedStepLod0Shell) => {
  const previous = memory.get(shell.cacheKey)
  if (previous) memoryBytes -= shellBytes(previous)
  memory.delete(shell.cacheKey)
  memory.set(shell.cacheKey, shell)
  memoryBytes += shellBytes(shell)
  evictMemory()
}
const getMemory = (key: string) => {
  const shell = memory.get(key)
  if (shell) touch(key)
  return shell
}
const decodeShell = (key: string) => {
  const raw = storageGet(ENTRY_PREFIX + key)
  if (!raw || encodedBytes(raw) > MAX_LOD0_DURABLE_BYTES) return
  try {
    const shell = unpack(raw)
    if (!validShell(shell) || shell.cacheKey !== key) return
    return {
      ...shell,
      mesh: { positions: Float64Array.from(shell.mesh.positions), indices: Uint32Array.from(shell.mesh.indices) },
    } as CachedStepLod0Shell
  } catch {
    return
  }
}
const durableBytes = () => storageKeys(ENTRY_PREFIX).reduce((sum, key) => sum + encodedBytes(storageGet(key) ?? ''), 0)
const persistShell = (shell: CachedStepLod0Shell) => {
  const data = JSON.stringify({
    ...shell,
    mesh: { positions: Array.from(shell.mesh.positions), indices: Array.from(shell.mesh.indices) },
  })
  if (encodedBytes(data) + 65 > MAX_LOD0_DURABLE_BYTES) return
  const encoded = frame(data)
  const key = ENTRY_PREFIX + shell.cacheKey
  const previous = encodedBytes(storageGet(key) ?? '')
  if (durableBytes() - previous + encodedBytes(encoded) <= MAX_LOD0_DURABLE_BYTES) storageSet(key, encoded)
}
const persistIndex = () => {
  // Durable source lookup is deliberately bounded; shell entries remain independently addressable.
  const retained: DocumentIndex[] = []
  let size = 65 + encodedBytes(JSON.stringify({ version: 2, documents: [] }))
  for (const row of documents) {
    if (row.source.length > MAX_LOD0_SOURCE_INDEX_BYTES) continue
    const extra = encodedBytes(JSON.stringify(row)) + Number(retained.length > 0)
    if (size + extra > MAX_LOD0_SOURCE_INDEX_BYTES) continue
    retained.push(row)
    size += extra
  }
  storageSet(INDEX_KEY, frame(JSON.stringify({ version: 2, documents: retained } satisfies DurableIndex)))
}

export const stepLod0Cache = {
  get(cacheKey: string): CachedStepLod0Shell | undefined {
    const cached = getMemory(cacheKey) ?? decodeShell(cacheKey)
    if (cached && !memory.has(cacheKey)) putMemory(cached)
    return cached
  },
  getDocument(text: string): CachedStepLod0Import | undefined {
    const index = documents.find(row => row.source === text)
    if (!index) return
    const shells = index.shellKeys.map(key => this.get(key))
    if (shells.some(shell => !shell)) return
    documents = [index, ...documents.filter(row => row !== index)]
    return { ...index.document, lod0Shells: shells as CachedStepLod0Shell[] }
  },
  putDocument(text: string, imported: DirectStepLod0Import): CachedStepLod0Import {
    const { lod0Shells: rows, ...document } = imported
    if (
      !validSummary(document) ||
      !Array.isArray(rows) ||
      !rows.length ||
      !rows.every(validShell) ||
      new Set(rows.map(s => s.cacheKey)).size !== rows.length ||
      new Set(rows.map(s => s.shellEntityId)).size !== rows.length
    )
      throw Error('Invalid AP242 LOD-0 shell payload.')
    const shells: CachedStepLod0Shell[] = rows.map(shell => ({
      ...shell,
      mesh: { positions: Float64Array.from(shell.mesh.positions), indices: Uint32Array.from(shell.mesh.indices) },
    }))
    // Validate all items before touching the cache. Oversized documents
    // remain displayable without evicting useful entries they cannot replace.
    if (shells.length <= MAX_LOD0_ENTRIES && shells.reduce((n, s) => n + shellBytes(s), 0) <= MAX_LOD0_MEMORY_BYTES) {
      for (const shell of shells) {
        putMemory(shell)
        persistShell(shell)
      }
      const candidates = [
        { source: text, document, shellKeys: shells.map(shell => shell.cacheKey) },
        ...documents.filter(row => row.document.cacheKey !== document.cacheKey && row.source !== text),
      ]
      let remaining = MAX_LOD0_MEMORY_BYTES / 4
      documents = candidates
        .filter(row => {
          const cost = 2 * row.source.length
          if (cost > remaining) return false
          remaining -= cost
          return true
        })
        .slice(0, 8)
      persistIndex()
    }
    return { ...document, lod0Shells: shells }
  },
  reload() {
    memory.clear()
    memoryBytes = 0
    documents = decodeIndex()
  },
  clear() {
    memory.clear()
    memoryBytes = 0
    documents = []
    for (const key of storageKeys(ENTRY_PREFIX)) storageRemove(key)
    storageRemove(INDEX_KEY)
  },
  stats() {
    return { entries: memory.size, bytes: memoryBytes, documents: documents.length }
  },
}
