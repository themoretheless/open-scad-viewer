import { cloneDocumentTree } from '../app/documentClone'

/** Where the changing numbers are: the slot of one number, or `key, place` pairs of a container. */
type Places = number | readonly (string | Places)[]
/** One body placed many times: the first placement in full, for the others their changing numbers. */
export interface SharedPlacements<T> {
  first: T
  places: Places | null
  /** A row of numbers, or the whole body where it differs in more than numbers. */
  rows: (ArrayLike<number> | T)[]
}

function rebuild(value: unknown, places: Places, row: ArrayLike<number>): unknown {
  if (typeof places === 'number') return row[places]
  if (ArrayBuffer.isView(value)) {
    const numbers = (value as Float64Array).slice()
    for (let i = 0; i < places.length; i += 2) numbers[places[i] as number] = row[places[i + 1] as number]!
    return numbers
  }
  if (Array.isArray(value)) {
    const out = new Array<unknown>(value.length)
    let next = 0
    for (let i = 0; i < value.length; i++)
      if (places[next] === i) {
        out[i] = rebuild(value[i], places[next + 1] as Places, row)
        next += 2
      } else out[i] = cloneDocumentTree(value[i])
    return out
  }
  const out: Record<string, unknown> = {}
  // The two sides may list the keys of an object in different orders, so look them up.
  for (const [key, item] of Object.entries(value as object)) {
    const at = places.indexOf(key)
    out[key] = at < 0 ? cloneDocumentTree(item) : rebuild(item, places[at + 1] as Places, row)
  }
  return out
}

/** Every placement as a body of its own that shares nothing with the others. */
export function expandPlacements<T extends object>({ first, places, rows }: SharedPlacements<T>): T[] {
  return rows.map(row =>
    Array.isArray(row) || ArrayBuffer.isView(row)
      ? ((places === null ? cloneDocumentTree(first) : rebuild(first, places, row as ArrayLike<number>)) as T)
      : (row as T),
  )
}
