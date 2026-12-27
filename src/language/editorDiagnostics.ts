import type { EditorAdapter } from '../editor/EditorAdapter'
import type { GeometryBuildError } from '../kernel/geometryWorkerProtocol'

export interface EditorDiagnostic {
  readonly severity: 'error' | 'warning'
  readonly message: string
  readonly code?: string | undefined
  readonly line: number
  readonly column: number
  readonly start: number
  readonly end: number
  /** Project file of the span; absent for the main document. */
  readonly path?: string | undefined
}

export function offsetForLineColumn(source: string, line: number, column: number): number | null {
  if (!Number.isSafeInteger(line) || line < 1 || !Number.isSafeInteger(column) || column < 1) return null
  let offset = 0
  for (let currentLine = 1; currentLine < line; currentLine++) {
    const newline = source.indexOf('\n', offset)
    if (newline < 0) return null
    offset = newline + 1
  }
  const lineEnd = source.indexOf('\n', offset)
  return Math.min(offset + column - 1, lineEnd < 0 ? source.length : lineEnd)
}

/** An error that knows only its line marks the statement on it, without the indent. */
function lineDiagnostic(source: string, error: GeometryBuildError, line: number): EditorDiagnostic | null {
  const start = offsetForLineColumn(source, line, 1)
  if (start === null) return null
  const text = /^[^\r\n]*/.exec(source.slice(start))![0]
  const indent = text.length - text.trimStart().length
  return {
    severity: 'error',
    message: error.message,
    code: error.code,
    line,
    column: indent + 1,
    start: start + indent,
    end: start + indent + text.trim().length,
    ...(error.path === undefined ? {} : { path: error.path }),
  }
}

export function diagnosticFromBuildError(
  built: string,
  error: GeometryBuildError,
  files: readonly { readonly path: string; readonly source: string }[] = [],
): EditorDiagnostic | null {
  if (error.line === undefined) return null
  const source = error.path === undefined ? built : files.find(file => file.path === error.path)?.source
  if (source === undefined) return null
  if (error.column === undefined) return lineDiagnostic(source, error, error.line)
  const start = error.start ?? offsetForLineColumn(source, error.line, error.column)
  if (start === null) return null
  // A failure at a single character marks the whole name that starts there.
  const word = source.slice(start).match(/^[\p{L}\p{N}_$]+/u)?.[0].length ?? 1
  const end = Math.min(source.length, Math.max(start + word, error.end ?? 0))
  return {
    severity: 'error',
    message: error.message,
    code: error.code,
    line: error.line,
    column: error.column,
    start,
    end,
    ...(error.path === undefined ? {} : { path: error.path }),
  }
}

export function revealDiagnostic(editor: Pick<EditorAdapter, 'focus' | 'setSelection'>, diagnostic: EditorDiagnostic) {
  editor.focus({ preventScroll: false })
  editor.setSelection(diagnostic.start, diagnostic.end, 'forward')
}
