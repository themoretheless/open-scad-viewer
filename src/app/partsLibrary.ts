import {
  emptyDirectDocument,
  parseDirectDocument,
  serializeDirectDocument,
  type DirectBody,
  type DirectDocument,
} from './directModeling'
import { stringifyMeshJson } from '../exchange/meshJson'

/** What makes a part: its geometry and the recipes that keep its dimensions editable. */
const DEFINITION = [
  'mesh',
  'brep',
  'exactFullRound',
  'featureHistory',
  'gearRecipe',
  'directJournal',
  'importedThreads',
] as const

const definition = (body: DirectBody) =>
  Object.fromEntries(DEFINITION.flatMap(key => (body[key] === undefined ? [] : [[key, body[key]]])))

const sameSize = (a: DirectBody, b: DirectBody) =>
  a.mesh.positions.length === b.mesh.positions.length &&
  a.mesh.indices.length === b.mesh.indices.length &&
  a.brep?.faces.length === b.brep?.faces.length

/** The body as a document of its own. A linked copy gives the part that it repeats. */
export function libraryPartText(document: DirectDocument, bodyId: string): { name: string; text: string } | undefined {
  const chosen = document.bodies.find(body => body.id === bodyId)
  const source = chosen?.instance ? document.bodies.find(body => body.id === chosen.instance!.sourceId) : chosen
  if (!chosen || !source) return
  const material = chosen.material ?? source.material
  const body = { ...definition(source), id: 'part', name: source.name, ...(material && { material }) } as DirectBody
  return { name: source.name, text: serializeDirectDocument({ ...emptyDirectDocument(), bodies: [body] }) }
}

const reach = (bodies: readonly DirectBody[]) => {
  const range: [low: number, high: number] = [Infinity, -Infinity]
  for (const { mesh } of bodies)
    for (let i = 0; i < mesh.positions.length; i += 3) {
      range[0] = Math.min(range[0], mesh.positions[i]!)
      range[1] = Math.max(range[1], mesh.positions[i]!)
    }
  return range
}

/**
 * The scene with one more use of a part. The first one is an independent body, so its dimensions
 * stay editable; the next ones are linked copies of it and follow its changes. A part that was
 * changed in the scene no longer equals the one in the library and is left alone.
 */
export function insertLibraryPart(document: DirectDocument, text: string, id: string): DirectDocument {
  const [part] = parseDirectDocument(text).bodies
  if (!part) throw Error('The library part has no body.')
  const known = part.exactFullRound
    ? undefined
    : document.bodies.find(
        body =>
          !body.instance &&
          sameSize(body, part) &&
          stringifyMeshJson(definition(body)) === stringifyMeshJson(definition(part)),
      )
  const taken = new Set(document.bodies.map(body => body.name))
  let name = part.name
  for (let i = 2; taken.has(name); i++) name = `${part.name.slice(0, 90)} (${i})`
  if (!known) return { ...document, bodies: [...document.bodies, { ...part, id, name }] }
  // To the right of everything, with a gap.
  const [low, high] = reach([known])
  const shift = reach(document.bodies)[1] - low + Math.max(1, (high - low) / 10)
  const copy: DirectBody = {
    id,
    name,
    mesh: known.mesh,
    ...(known.brep && { brep: known.brep }),
    ...(part.material && { material: part.material }),
    instance: {
      sourceId: known.id,
      matrix: [
        [1, 0, 0, shift],
        [0, 1, 0, 0],
        [0, 0, 1, 0],
        [0, 0, 0, 1],
      ],
    },
  }
  return { ...document, bodies: [...document.bodies, copy] }
}
