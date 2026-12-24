import { expect, it } from 'vitest'
import { cadRoadmapParts } from '../benchmarks/cad-roadmap-fixtures'
import { DirectHistory, parseDirectDocument, type DirectDocument } from '../src/app/directModeling'
import { stringifyMeshJson } from '../src/exchange/meshJson'
import { assignSolidMaterial } from '../src/kernel/solidMaterial'
import { validSolidTexture } from '../src/kernel/solidTexture'

it('accepts only known patterns with a sensible size and an embedded picture', () => {
  expect(validSolidTexture({ pattern: 'wood', sizeMm: 8 })).toBe(true)
  expect(validSolidTexture({ pattern: 'image', sizeMm: 8, image: 'data:image/png;base64,AAAA' })).toBe(true)
  for (const bad of [
    null,
    { pattern: 'marble', sizeMm: 8 },
    { pattern: 'wood', sizeMm: 0 },
    { pattern: 'wood', sizeMm: Infinity },
    { pattern: 'wood', sizeMm: 8, angleDeg: 400 },
    { pattern: 'wood', sizeMm: 8, image: 'data:image/png;base64,AAAA' },
    { pattern: 'image', sizeMm: 8 },
    { pattern: 'image', sizeMm: 8, image: 'https://example.com/a.png' },
    { pattern: 'image', sizeMm: 8, image: 'data:image/svg+xml;base64,AAAA' },
  ])
    expect(validSolidTexture(bad)).toBe(false)
})

it('keeps the pattern and the light of the scene through undo and reload', () => {
  const body = cadRoadmapParts()[3].body
  const history = new DirectHistory({ version: 1, sketches: [], bodies: [body] })
  const texture = { pattern: 'carbon' as const, sizeMm: 6, angleDeg: 30 }
  history.commit(assignSolidMaterial(history.document, [body.id], { name: 'Custom', color: '#cc7744', texture }))
  history.commit({ ...history.document, environment: 'workshop' })
  const reload = (document: DirectDocument) => parseDirectDocument(stringifyMeshJson(document))
  expect(reload(history.document)).toMatchObject({ environment: 'workshop', bodies: [{ material: { texture } }] })
  expect(history.undo().environment).toBeUndefined()
  expect(history.undo().bodies[0].material).toBeUndefined()
  expect(() =>
    assignSolidMaterial(history.document, [body.id], {
      name: 'x',
      color: '#cc7744',
      texture: { pattern: 'wood', sizeMm: -1 },
    }),
  ).toThrow('Invalid body material')
  expect(() => reload({ ...history.document, environment: 5 as never })).toThrow('Invalid scene environment')
})
