import type { WorkspaceDocumentSnapshot } from './workspaceDocument'

export interface DraftLine {
  readonly kind: 'same' | 'removed' | 'added'
  readonly text: string
}
export interface DraftFileChange {
  readonly path: string
  readonly status: 'changed' | 'added' | 'removed'
  /** Changed lines with a little context; `null` stands for skipped equal lines. */
  readonly lines: readonly (DraftLine | null)[]
}

/** Above this many cells the middle part is shown as replaced as a whole. */
const MAX_CELLS = 4_000_000
const CONTEXT = 2

/** Line difference from `before` to `after`: a longest common subsequence between the equal ends. */
export function compareLines(before: string, after: string): DraftLine[] {
  const a = before.split('\n')
  const b = after.split('\n')
  let head = 0
  while (head < a.length && head < b.length && a[head] === b[head]) head++
  let tail = 0
  while (tail < a.length - head && tail < b.length - head && a.at(-1 - tail) === b.at(-1 - tail)) tail++
  const left = a.slice(head, a.length - tail)
  const right = b.slice(head, b.length - tail)
  const same = (text: string): DraftLine => ({ kind: 'same', text })
  const removed = (text: string): DraftLine => ({ kind: 'removed', text })
  const added = (text: string): DraftLine => ({ kind: 'added', text })
  const middle: DraftLine[] = []
  if (left.length * right.length > MAX_CELLS) middle.push(...left.map(removed), ...right.map(added))
  else {
    const width = right.length + 1
    const common = new Uint32Array((left.length + 1) * width)
    for (let i = left.length - 1; i >= 0; i--)
      for (let j = right.length - 1; j >= 0; j--)
        common[i * width + j] =
          left[i] === right[j]
            ? common[(i + 1) * width + j + 1]! + 1
            : Math.max(common[(i + 1) * width + j]!, common[i * width + j + 1]!)
    let i = 0
    let j = 0
    while (i < left.length || j < right.length) {
      if (i < left.length && j < right.length && left[i] === right[j]) {
        middle.push(same(left[i]!))
        i++
        j++
      } else if (j >= right.length || (i < left.length && common[(i + 1) * width + j]! >= common[i * width + j + 1]!))
        middle.push(removed(left[i++]!))
      else middle.push(added(right[j++]!))
    }
  }
  return [...a.slice(0, head).map(same), ...middle, ...a.slice(a.length - tail).map(same)]
}

function withContext(lines: readonly DraftLine[]): (DraftLine | null)[] {
  const shown = new Set<number>()
  lines.forEach((line, index) => {
    if (line.kind !== 'same') for (let near = index - CONTEXT; near <= index + CONTEXT; near++) shown.add(near)
  })
  const result: (DraftLine | null)[] = []
  lines.forEach((line, index) => {
    if (shown.has(index)) result.push(line)
    else if (result.at(-1) !== null) result.push(null)
  })
  return result
}

/** What changes in the files when `before` is replaced with `after`. */
export function compareDrafts(before: WorkspaceDocumentSnapshot, after: WorkspaceDocumentSnapshot): DraftFileChange[] {
  const files = (draft: WorkspaceDocumentSnapshot) => new Map(draft.projectFiles.map(file => [file.path, file.source]))
  const changes: DraftFileChange[] = []
  const compare = (path: string, from: string | undefined, to: string | undefined) => {
    if (from === to) return
    const status = from === undefined ? 'added' : to === undefined ? 'removed' : 'changed'
    const lines =
      from === undefined
        ? to!.split('\n').map(text => ({ kind: 'added', text }) as const)
        : to === undefined
          ? from.split('\n').map(text => ({ kind: 'removed', text }) as const)
          : withContext(compareLines(from, to))
    changes.push({ path, status, lines })
  }
  compare(after.fileName, before.source, after.source)
  const [old, next] = [files(before), files(after)]
  for (const path of new Set([...old.keys(), ...next.keys()])) compare(path, old.get(path), next.get(path))
  return changes
}
