/** Finds the step that made a line of the generated text; the map is ordered by line. */
export function sourceMapEntry<T extends { line: number }>(sourceMap: readonly T[], line: number): T | undefined {
  let lo = 0
  let hi = sourceMap.length - 1
  let best: T | undefined
  while (lo <= hi) {
    const mid = (lo + hi) >>> 1
    const entry = sourceMap[mid]
    if (entry !== undefined && entry.line <= line) {
      best = entry
      lo = mid + 1
    } else {
      hi = mid - 1
    }
  }
  return best
}
