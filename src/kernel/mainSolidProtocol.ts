import { isBoundaryConnectivity } from './structuralSectionsValidation'
import { arrayOf } from './mainSolidProtocol/mainSolidExpectation'
import type { MainSolidJob } from './mainSolidProtocol/jobKinds'
import type { MainSolidResults } from './mainSolidProtocol/resultTypes'
export { isBoundaryConnectivity }
export * from './mainSolidProtocol/jobKinds'
export * from './mainSolidProtocol/resultTypes'
export * from './mainSolidProtocol/expectationTypes'
export { mainSolidExpectation } from './mainSolidProtocol/mainSolidExpectation'
export { mainSolidResult } from './mainSolidProtocol/mainSolidResult'

export interface ResidentDocumentRef {
  resident: string
}
/** Drag edits send their base document once (`retainAs`), refer to it afterwards and may ask
 * for the answer as a `DirectDocumentDelta` against it instead of a whole document. */
export interface ResidentDocumentOptions {
  retainAs?: string
  delta?: true
}
export const isResidentDocumentRef = (value: unknown): value is ResidentDocumentRef =>
  !!value &&
  typeof value === 'object' &&
  typeof (value as { resident?: unknown }).resident === 'string' &&
  (value as { version?: unknown }).version === undefined
export interface MainSolidRequest {
  version: 1
  id: number
  job: MainSolidJob
  /** Canonical snapshot text of the document of the job, which then travels without it. */
  documentText?: string
  /** Answer the document as a `DirectDocumentDelta` against the document of the job. */
  documentDelta?: true
  traceTiming?: boolean
}
export type MainSolidResponse = {
  version: 1
  id: number
  kind: MainSolidJob['kind']
  timing?: { warmupMs: number; executeMs: number; prepareMs: number }
} & (
  | { ok: true; result: MainSolidResults[keyof MainSolidResults] }
  | {
      ok: false
      error: { name: string; message: string; code?: string; field?: string; target?: string[]; edges?: number[] }
    }
)
export interface MainSolidProgress {
  phase: string
  completed: number
  total: number
}
export type MainSolidProgressMessage = {
  version: 1
  id: number
  kind: MainSolidJob['kind']
  progress: MainSolidProgress
}

export const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v)
/** Mesh buffers arrive as typed views after the worker transfer; plain arrays from JSON. */
export const isNumericSequence = (v: unknown): v is ArrayLike<number> =>
  Array.isArray(v) || (ArrayBuffer.isView(v) && !(v instanceof DataView))
export const vector = (v: unknown) => arrayOf(v, 3, finite)
