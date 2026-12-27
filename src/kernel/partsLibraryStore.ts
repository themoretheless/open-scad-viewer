/** Parts that the user keeps for other projects, in a database of their own in this browser. */
const DATABASE = 'open-scad-viewer-parts'
const STORE = 'parts'
export const MAX_LIBRARY_PARTS = 200
export const MAX_LIBRARY_PART_CHARACTERS = 16 * 1024 * 1024

export interface LibraryPart {
  readonly id: string
  readonly name: string
  readonly savedAt: number
  /** Direct document with one body. */
  readonly text: string
}

const settled = <T>(request: IDBRequest<T>) =>
  new Promise<T>((resolve, reject) => {
    request.onsuccess = () => resolve(request.result)
    request.onerror = () => reject(request.error ?? Error('The parts library request failed.'))
  })

async function withParts<T>(mode: IDBTransactionMode, action: (parts: IDBObjectStore) => Promise<T>): Promise<T> {
  const opening = indexedDB.open(DATABASE, 1)
  opening.onupgradeneeded = () => opening.result.createObjectStore(STORE, { keyPath: 'id' })
  const database = await settled(opening)
  try {
    const transaction = database.transaction(STORE, mode)
    const done = new Promise<void>((resolve, reject) => {
      transaction.oncomplete = () => resolve()
      transaction.onabort = transaction.onerror = () =>
        reject(transaction.error ?? Error('The parts library transaction failed.'))
    })
    // The transaction can fail before the action does; its reason is reported by the await below.
    done.catch(() => {})
    const result = await action(transaction.objectStore(STORE))
    await done
    return result
  } finally {
    database.close()
  }
}

/** Newest first. */
export async function listLibraryParts(): Promise<LibraryPart[]> {
  const parts = await withParts('readonly', store => settled<LibraryPart[]>(store.getAll()))
  return parts.sort((a, b) => b.savedAt - a.savedAt)
}

export async function saveLibraryPart(part: LibraryPart): Promise<void> {
  if (part.text.length > MAX_LIBRARY_PART_CHARACTERS) throw RangeError('The part is larger than 16 MB.')
  await withParts('readwrite', async store => {
    const known = await settled(store.getKey(part.id))
    if (known === undefined && (await settled(store.count())) >= MAX_LIBRARY_PARTS)
      throw RangeError(`The library holds up to ${MAX_LIBRARY_PARTS} parts.`)
    await settled(store.put(part))
  })
}

export const removeLibraryPart = (id: string) =>
  withParts('readwrite', async store => void (await settled(store.delete(id))))
