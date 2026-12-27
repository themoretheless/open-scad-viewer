import { IDBFactory } from 'fake-indexeddb'
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest'
import { emptyDirectDocument, parseDirectDocument, serializeDirectDocument } from '../src/app/directModeling'
import { insertLibraryPart, libraryPartText } from '../src/app/partsLibrary'
import { listLibraryParts, removeLibraryPart, saveLibraryPart } from '../src/kernel/partsLibraryStore'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { directHistory } from '../src/kernel/geometry/brep/directEdit'
import { bodyOf, threadedPlate } from './support/threadedPlate'

beforeAll(() => warmGeometryKernel())
beforeEach(() => vi.stubGlobal('indexedDB', new IDBFactory()))
afterEach(() => vi.unstubAllGlobals())

const scene = () => ({
  ...emptyDirectDocument(),
  bodies: [{ ...bodyOf(threadedPlate()), group: 'Fixtures', material: { name: 'Steel', color: '#808080' } }],
})
/** What the commit worker does to a new document. */
const committed = (document: ReturnType<typeof scene>) => parseDirectDocument(serializeDirectDocument(document))
const left = (positions: ArrayLike<number>) =>
  Math.min(...Array.from({ length: positions.length / 3 }, (_, i) => positions[i * 3]!))

it('gives a part to another project with its editable history, then repeats it as linked copies', () => {
  const part = libraryPartText(scene(), scene().bodies[0]!.id)!
  let next = committed(insertLibraryPart(emptyDirectDocument(), part.text, 'a') as never)
  expect(next.bodies).toHaveLength(1)
  expect(next.bodies[0]).toMatchObject({ id: 'a', name: part.name, material: { name: 'Steel' } })
  expect(next.bodies[0]!.group).toBeUndefined()
  expect(directHistory({ action: 'replay', document: next.bodies[0]!.directJournal! }).steps).toHaveLength(3)

  next = committed(insertLibraryPart(next, part.text, 'b') as never)
  next = committed(insertLibraryPart(next, part.text, 'c') as never)
  expect(next.bodies.map(({ name }) => name)).toEqual([part.name, `${part.name} (2)`, `${part.name} (3)`])
  expect(next.bodies.slice(1).map(body => body.instance?.sourceId)).toEqual(['a', 'a'])
  // The copies stand apart from each other.
  const [a, b, c] = next.bodies.map(body => left(body.mesh.positions))
  expect(b! - a!).toBeGreaterThan(1)
  expect(c! - b!).toBeCloseTo(b! - a!, 6)

  // A linked copy names the part that it repeats, and the part stays the same.
  expect(libraryPartText(next, 'b')!.text).toBe(part.text)
})

it('does not link to a part that was changed in the scene', () => {
  const part = libraryPartText(scene(), scene().bodies[0]!.id)!
  const inserted = committed(insertLibraryPart(emptyDirectDocument(), part.text, 'a') as never)
  const { directJournal: _, ...plain } = inserted.bodies[0]!
  const next = committed(insertLibraryPart({ ...inserted, bodies: [plain] }, part.text, 'b') as never)
  expect(next.bodies[1]!.instance).toBeUndefined()
  expect(next.bodies[1]!.directJournal).toBeDefined()
})

it('keeps parts between projects, newest first', async () => {
  const row = (id: string, savedAt: number) => ({ id, name: id, savedAt, text: '{}' })
  await saveLibraryPart(row('old', 1))
  await saveLibraryPart(row('new', 2))
  await saveLibraryPart({ ...row('old', 1), name: 'renamed' })
  expect((await listLibraryParts()).map(({ name }) => name)).toEqual(['new', 'renamed'])
  await removeLibraryPart('new')
  expect((await listLibraryParts()).map(({ id }) => id)).toEqual(['old'])
  await expect(saveLibraryPart({ ...row('huge', 3), text: ' '.repeat(16 * 1024 * 1024 + 1) })).rejects.toThrow(
    RangeError,
  )
  for (let i = 0; i < 199; i++) await saveLibraryPart(row(`p${i}`, 4))
  await expect(saveLibraryPart(row('more', 5))).rejects.toThrow('up to 200')
  // A saved part can still be replaced when the library is full.
  await saveLibraryPart({ ...row('old', 1), name: 'again' })
})
