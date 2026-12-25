/** Thread that a STEP file names on faces of a body. The identities of the faces survive edits elsewhere. */
export interface ImportedThread {
  designation: string
  faceIds: string[]
  lengthMm?: number
  /** Diameter of the wall when it was read; a wall of another size does not fit the designation. */
  wallMm?: number
}

const MAX_THREADS = 256
const positive = (value: unknown) =>
  value === undefined || (typeof value === 'number' && Number.isFinite(value) && value > 0)

export const validImportedThreads = (threads: unknown): threads is ImportedThread[] =>
  Array.isArray(threads) &&
  threads.length > 0 &&
  threads.length <= MAX_THREADS &&
  threads.every(
    (thread: Partial<ImportedThread> | null) =>
      !!thread &&
      typeof thread.designation === 'string' &&
      thread.designation.length > 0 &&
      thread.designation.length <= 100 &&
      Array.isArray(thread.faceIds) &&
      thread.faceIds.length > 0 &&
      thread.faceIds.length <= 4096 &&
      thread.faceIds.every(id => typeof id === 'string' && /^f:[0-9a-f]{32}$/.test(id)) &&
      positive(thread.lengthMm) &&
      positive(thread.wallMm),
  )
