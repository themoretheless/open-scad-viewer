import { beforeAll, expect, it } from 'vitest'
import {
  DirectHistory,
  emptyDirectDocument,
  parseDirectDocument,
  type DirectBody,
  type DirectDocument,
} from '../src/app/directModeling'
import { stringifyMeshJson } from '../src/exchange/meshJson'
import { setLiveBodyPattern } from '../src/app/liveBodyPattern'
import { createBrepBox, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { resolveSolidInstances } from '../src/kernel/solidInstances'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'

beforeAll(() => warmGeometryKernel())

/** Array members appear when the pattern is expanded and their geometry is derived. */
const resolved = (document: DirectDocument) => parseDirectDocument(stringifyMeshJson(resolveSolidInstances(document)))
const scene = (): DirectDocument => {
  const brep = createBrepBox([0, 0, 0], [4, 4, 4])
  const { positions, indices } = tessellateNurbsBrep(brep, 2)
  const source: DirectBody = { id: 'source', name: 'source', brep, mesh: { positions, indices } }
  return resolved(
    setLiveBodyPattern({ ...emptyDirectDocument(), bodies: [source] }, 'source', {
      kind: 'grid',
      rows: 1,
      columns: 3,
      spacing: [6, 6],
    }),
  )
}
const sent = (text: string) => (JSON.parse(text) as DirectDocument).bodies

it('sends linked bodies without geometry once it is known to be the published one', () => {
  const history = new DirectHistory(scene())
  const published = history.syncedDocument
  const next = history.document
  const linked = next.bodies.filter(body => body.instance)
  expect(linked).toHaveLength(2)
  for (const body of linked)
    expect(
      history.keepsGeometry(
        body,
        published.bodies.find(old => old.id === body.id)!,
      ),
    ).toBe(true)
  const bodies = sent(history.commitPayload(next))
  expect(bodies.filter(body => body.instance).every(body => body.mesh === undefined)).toBe(true)
  expect(bodies.find(body => body.id === 'source')!.mesh).toBeDefined()
})

it('still reports and sends a linked body whose geometry was changed', () => {
  const history = new DirectHistory(scene())
  const published = history.syncedDocument
  const next = history.document
  const linked = next.bodies.find(body => body.instance)!
  linked.mesh.positions = Array.from(linked.mesh.positions, (v, i) => (i ? v : v + 1))
  expect(
    history.keepsGeometry(
      linked,
      published.bodies.find(old => old.id === linked.id)!,
    ),
  ).toBe(false)
  expect(sent(history.commitPayload(next)).find(body => body.id === linked.id)!.mesh).toBeDefined()
})

it('leaves the geometry of a new linked body to the parser', () => {
  const { livePattern: _pattern, ...source } = scene().bodies.find(body => body.id === 'source')!
  const history = new DirectHistory({ ...emptyDirectDocument(), bodies: [source] })
  const next = resolved(
    setLiveBodyPattern(history.document, 'source', { kind: 'grid', rows: 1, columns: 2, spacing: [6, 6] }),
  )
  const added = next.bodies.find(body => body.instance)!
  expect(added.mesh).toBeDefined()
  const bodies = sent(history.commitPayload(next))
  expect(bodies.find(body => body.id === added.id)!.mesh).toBeUndefined()
  history.commit(next)
  expect(history.document.bodies.find(body => body.id === added.id)!.mesh.positions).toEqual(added.mesh.positions)
})
