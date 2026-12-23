/** Raised when cooperative cancellation supersedes an OpenSCAD evaluation. */
export class AbortedError extends Error {
  constructor() {
    super('Evaluation aborted: superseded by a newer request')
    this.name = 'AbortedError'
  }
}

/** Attach a kernel/runtime failure to the call that produced it. */
export function positionKernelError(source: string, position: number, error: unknown): OpenSCADParseError {
  if (error instanceof OpenSCADParseError) return error
  const raw = error instanceof Error ? error.message : String(error)
  const message = raw.startsWith('Geometry kernel:') ? raw : `Geometry kernel: ${raw || 'operation failed'}`
  return new OpenSCADParseError(source, position, message)
}

/** Syntax or evaluation error carrying a stable source position. */
export class OpenSCADParseError extends Error {
  readonly line: number
  readonly column: number
  readonly code?: LanguageDiagnosticCode | undefined
  readonly start: number
  readonly end: number
  /** Source-free diagnostic detail supplied by the language evaluator. */
  readonly detail: string
  /** Project file of the position; absent for the entrypoint and for a single source. */
  readonly path?: string | undefined

  constructor(
    source: string,
    position: number,
    message: string,
    code?: LanguageDiagnosticCode,
    endPosition?: number,
    path?: string,
  ) {
    const safePosition = Math.max(0, Math.min(position, source.length))
    const before = source.slice(0, safePosition)
    const line = before.split('\n').length
    const lineStart = before.lastIndexOf('\n') + 1
    const lineEnd = source.indexOf('\n', safePosition)
    const excerpt = source.slice(lineStart, lineEnd < 0 ? source.length : lineEnd)
    const column = safePosition - lineStart + 1
    super(
      `${path === undefined ? '' : `${path}: `}Line ${line}, column ${column}: ${message}\n${excerpt}\n${' '.repeat(Math.max(0, column - 1))}^`,
    )
    this.name = 'OpenSCADParseError'
    this.line = line
    this.column = column
    this.code = code
    this.start = safePosition
    this.end = Math.max(safePosition, Math.min(endPosition ?? safePosition + 1, source.length))
    this.detail = message
    if (path !== undefined) this.path = path
  }
}
import type { LanguageDiagnosticCode } from '../core/languageContract'
