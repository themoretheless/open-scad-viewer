import { expect, it } from 'vitest'
import { commitCandidate } from '../src/features/directModeler/commitCandidate'
import { emptyDirectDocument, type DirectBody } from '../src/app/directModeling'

const body = (id: string): DirectBody => ({ id, name: id, mesh: { positions: [0, 0, 0], indices: [0, 0, 0] } })

it('shares published objects and copies new ones so a commit leaves the preview untouched', () => {
  const kept = body('kept'),
    added = body('added')
  const current = { ...emptyDirectDocument(), bodies: [kept] }
  const preview = { ...emptyDirectDocument(), bodies: [kept, added] }
  const next = commitCandidate(preview, current)
  expect(next.bodies[0]).toBe(kept)
  expect(next.bodies[1]).not.toBe(added)
  expect(next).toEqual(preview)
  next.bodies[1]!.group = 'Frame'
  next.bodies.push(body('later'))
  expect(added.group).toBeUndefined()
  expect(preview.bodies).toHaveLength(2)
})
