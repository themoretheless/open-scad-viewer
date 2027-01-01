import { expect, it } from 'vitest'
import { ref, shallowRef } from 'svet'
import type { DirectDocument } from '../src/app/directModeling'
import { useReplacedBodies } from '../src/features/directModeler/useReplacedBodies'

const scene = (...ids: string[]) =>
  ({ version: 1, sketches: [], bodies: ids.map(id => ({ id })) }) as unknown as DirectDocument

it('shows the replaced body again after undo and hides it after redo', async () => {
  const document = shallowRef(scene('old', 'other'))
  const selection = ref('old')
  const hidden = ref(['other'])
  const replace = useReplacedBodies(document, selection, hidden)
  expect(await replace(async () => false)).toBe(false)
  expect(hidden.value).toEqual(['other'])
  await replace(async () => {
    document.value = scene('old', 'other', 'new')
    selection.value = 'new'
    return true
  })
  expect(hidden.value).toEqual(['other', 'old'])
  document.value = scene('old', 'other')
  expect(hidden.value).toEqual(['other'])
  document.value = scene('old', 'other', 'new')
  expect(hidden.value).toEqual(['other', 'old'])
  // A body shown by hand stays shown while the new one is there.
  hidden.value = []
  document.value = scene('old', 'new')
  expect(hidden.value).toEqual([])
})
