import { expect, it, vi } from 'vitest'
import { emptyDirectDocument, type DirectDocument } from '../src/app/directModeling'
import { createBlenderLink, type LinkedFile } from '../src/features/directModeler/blenderLink'

const mesh = { positions: [0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1], indices: [0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3] }
const scene = (...ids: string[]): DirectDocument => ({
  ...emptyDirectDocument(),
  bodies: ids.map(id => ({ id, name: id, mesh })),
})

function disk() {
  const versions: string[][] = []
  const gate = { open: Promise.resolve() }
  const file: LinkedFile = {
    name: 'live.json',
    createWritable: async () => {
      let text = ''
      return {
        write: async part => {
          await gate.open
          text += part
        },
        close: async () => {
          versions.push(JSON.parse(text).bodies.map((body: { id: string }) => body.id))
        },
      }
    },
  }
  return { versions, gate, file, pick: async () => file }
}

it('writes the scene at once and after every change', async () => {
  const { versions, pick } = disk()
  const link = createBlenderLink({ projectId: () => 'p', pauseMs: 0 })
  link.push(scene('ignored'))
  await link.start(pick, () => scene('a'))
  expect(versions).toEqual([['a']])
  expect(link.status.value).toBe('saved')
  link.push(scene('a', 'b'))
  link.push(scene('a', 'c'))
  await vi.waitFor(() => expect(versions).toHaveLength(2))
  expect(versions[1]).toEqual(['a', 'c'])
  link.stop()
  link.push(scene('late'))
  await new Promise(resolve => setTimeout(resolve, 20))
  expect(versions).toHaveLength(2)
})

it('ends with the last change when one arrives during a write', async () => {
  const { versions, gate, pick } = disk()
  const link = createBlenderLink({ projectId: () => 'p', pauseMs: 0 })
  await link.start(pick, () => scene('a'))
  let release = () => {}
  gate.open = new Promise(resolve => (release = resolve))
  link.push(scene('b'))
  await vi.waitFor(() => expect(link.status.value).toBe('writing'))
  link.push(scene('c'))
  link.push(scene('d'))
  await new Promise(resolve => setTimeout(resolve, 20))
  expect(versions).toHaveLength(1)
  release()
  await vi.waitFor(() => expect(versions).toEqual([['a'], ['b'], ['d']]))
})

it('counts what a mesh scene cannot show and sends the bodies', async () => {
  const { versions, pick } = disk()
  const link = createBlenderLink({ projectId: () => 'p' })
  const document = scene('a')
  document.sketches.push({ id: 's', name: 's', closed: false, points: [] })
  await link.start(pick, () => document)
  expect(versions).toEqual([['a']])
  expect(link.omitted.value).toBe(1)
})

it('says why the file was not written and recovers at the next change', async () => {
  const { versions, file } = disk()
  const link = createBlenderLink({ projectId: () => 'p', pauseMs: 0 })
  const open = file.createWritable
  file.createWritable = async () => {
    throw new Error('The disk is full.')
  }
  await link.start(
    async () => file,
    () => scene('a'),
  )
  expect([link.status.value, link.error.value]).toEqual(['failed', 'The disk is full.'])
  file.createWritable = open
  link.push(scene('b'))
  await vi.waitFor(() => expect(versions).toEqual([['b']]))
  expect(link.error.value).toBe('')
})

it('stays off when the dialog is closed', async () => {
  const link = createBlenderLink({ projectId: () => 'p' })
  await link.start(
    async () => {
      throw new DOMException('closed', 'AbortError')
    },
    () => scene('a'),
  )
  expect(link.file.value).toBe(null)
  expect(link.error.value).toBe('')
})
