/** One call of the program, with the calls it made; repeated calls from one place are one entry. */
export interface SourceOperation {
  name: string
  /** Span in the built source; null for a call written in another project file. */
  span: [start: number, end: number] | null
  /** Index of the calling entry, always smaller than its own; -1 at the top level. */
  parent: number
  /** How many times the call ran at this place of the tree, such as the passes of a loop. */
  count: number
}

/** The evaluated program as a tree, in evaluation order. */
export interface OperationTree {
  operations: SourceOperation[]
  /** The program made more distinct calls than are kept. */
  truncated: boolean
}

export const MAX_TREE_OPERATIONS = 2_000

/** Calls without a shape of their own. */
const SILENT = new Set(['echo', 'assert'])

export class OperationRecorder {
  readonly tree: OperationTree = { operations: [], truncated: false }
  private readonly known = new Map<string, number>()

  constructor(private readonly sourceLength: number) {}

  /** The entry of a call, to pass as the parent of the calls inside it. */
  enter(parent: number, name: string, start: number, end: number): number {
    if (SILENT.has(name)) return parent
    const key = `${parent}:${start}`
    const existing = this.known.get(key)
    if (existing !== undefined) {
      this.tree.operations[existing]!.count++
      return existing
    }
    if (this.tree.operations.length >= MAX_TREE_OPERATIONS) {
      this.tree.truncated = true
      return parent
    }
    const index = this.tree.operations.length
    this.tree.operations.push({ name, span: end <= this.sourceLength ? [start, end] : null, parent, count: 1 })
    this.known.set(key, index)
    return index
  }
}

const count = (value: unknown): value is number => Number.isSafeInteger(value) && (value as number) >= 0

export function validOperationTree(value: unknown): value is OperationTree {
  const { operations, truncated, ...rest } = (value ?? {}) as OperationTree
  return (
    Object.keys(rest).length === 0 &&
    typeof truncated === 'boolean' &&
    Array.isArray(operations) &&
    operations.length <= MAX_TREE_OPERATIONS &&
    operations.every(
      (operation, index) =>
        typeof operation?.name === 'string' &&
        operation.name.length <= 1_024 &&
        (operation.span === null ||
          (Array.isArray(operation.span) &&
            operation.span.length === 2 &&
            operation.span.every(count) &&
            operation.span[0] <= operation.span[1])) &&
        Number.isSafeInteger(operation.parent) &&
        operation.parent >= -1 &&
        operation.parent < index &&
        count(operation.count) &&
        operation.count > 0,
    )
  )
}
