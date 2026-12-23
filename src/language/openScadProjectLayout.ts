import type { OpenScadProject } from './openScadProject'
import { OpenSCADParseError } from './openscadErrors'

interface PlacedSource {
  readonly path: string
  readonly source: string
  readonly base: number
}

/**
 * One position space for all sources of a project. The entrypoint starts at zero, so its
 * positions stay as authored; every other file has a range of its own after it. A position in
 * the expanded program then names both the file and the place in it.
 */
export interface OpenScadProjectLayout {
  /** All sources, each at its base. */
  readonly text: string
  /** Where the file starts in `text`. */
  base(path: string): number
  /** Turns an error at a position of `text` into an error at a place of its file. */
  localize(error: unknown): unknown
}

export function openScadProjectLayout(project: OpenScadProject): OpenScadProjectLayout {
  const entry = project.readEntrypoint()
  const placed: PlacedSource[] = [{ path: entry.path, source: entry.source, base: 0 }]
  let end = entry.source.length + 1
  for (const { kind, path } of project.list()) {
    if (kind !== 'source' || path === entry.path) continue
    const file = project.read(path)
    if (file?.kind !== 'source') continue
    placed.push({ path, source: file.source, base: end })
    end += file.source.length + 1
  }
  const bases = new Map(placed.map(file => [file.path, file.base]))
  return {
    text: placed.map(file => file.source).join('\n'),
    base: path => bases.get(path) ?? 0,
    localize(error) {
      if (!(error instanceof OpenSCADParseError) || error.path !== undefined) return error
      const file = placed.filter(candidate => candidate.base <= error.start).at(-1)
      if (file === undefined || file.base === 0) return error
      return new OpenSCADParseError(
        file.source,
        error.start - file.base,
        error.detail,
        error.code,
        error.end - file.base,
        file.path,
      )
    },
  }
}

/** Copies parsed nodes with their positions moved by `base`; modifier spans name their own file and stay. */
export function movePositions<T>(node: T, base: number): T {
  if (Array.isArray(node)) return node.map(item => movePositions(item as unknown, base)) as T
  if (node === null || typeof node !== 'object') return node
  const moved: Record<string, unknown> = {}
  for (const [key, value] of Object.entries(node)) {
    if (typeof value === 'number' && (key === 'p' || key === 'start' || key === 'end')) moved[key] = value + base
    else moved[key] = key === 'viewportModifiers' ? value : movePositions(value as unknown, base)
  }
  return moved as T
}
