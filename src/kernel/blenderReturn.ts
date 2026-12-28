import type { DirectBody, DirectDocument, DirectMaterial } from '../app/directModeling'
import { transformBodies } from '../app/directSolidTools'
import { inverse, multiply } from '../app/directGroupPlacement'
import { resolveSolidInstances } from './solidInstances'
import { normalizePolygonMesh } from './geometry/polygon'
import type { SolidInstanceBatchCache } from './solidInstanceBatchCache'

type Matrix = number[][]
type Vec3 = [number, number, number]

/** What the add-on sends back: a new place for a body it left as it was, or a mesh in millimetres. */
export interface BlenderReturnedBody {
  id: string
  name: string
  /** Bounds of the body that was placed, to notice that it has changed here since. */
  from?: number[]
  place?: Matrix
  mesh?: { positions: number[]; indices: number[] }
  material?: DirectMaterial
}
export interface BlenderReturn {
  moves: { id: string; place: Matrix }[]
  meshes: BlenderReturnedBody[]
}
export type BlenderRefusal = { name: string; reason: 'missing' | 'changed' | 'array' | 'exact' }

/** A body that is only a mesh: its geometry may be replaced without losing how it was made. */
export const isPlainMeshBody = (body: DirectBody): boolean =>
  Object.entries(body).every(
    ([key, value]) => value === undefined || ['id', 'name', 'mesh', 'group', 'material'].includes(key),
  )

const finite = (values: unknown, length?: number): values is number[] =>
  Array.isArray(values) && (length === undefined || values.length === length) && values.every(Number.isFinite)

function parse(text: string): { projectId: string; bodies: BlenderReturnedBody[] } {
  const file = JSON.parse(text)
  const bodies = file?.bodies as BlenderReturnedBody[]
  if (file?.schema !== 'openscad-viewer/blender-return-1' || file.units !== 'mm' || !Array.isArray(bodies))
    throw Error('Expected a file that the Blender add-on sent back.')
  const ids = new Set<string>()
  for (const body of bodies) {
    const mesh = body?.mesh
    const placed =
      finite(body?.from, 6) && finite(body?.place?.flat?.(), 16) && body.place!.every(row => row.length === 4)
    const count = (mesh?.positions?.length ?? 0) / 3
    const meshed =
      finite(mesh?.positions) &&
      finite(mesh?.indices) &&
      count >= 3 &&
      count % 1 === 0 &&
      mesh!.indices.length > 0 &&
      mesh!.indices.length % 3 === 0 &&
      mesh!.indices.every(index => Number.isInteger(index) && index >= 0 && index < count)
    if (
      typeof body?.id !== 'string' ||
      !body.id ||
      body.id.length > 200 ||
      ids.has(body.id) ||
      typeof body.name !== 'string' ||
      placed === meshed
    )
      throw Error('The file from Blender is damaged.')
    ids.add(body.id)
  }
  return { projectId: String(file.projectId), bodies }
}

function bounds(positions: ArrayLike<number>): number[] {
  const box = [Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity]
  for (let i = 0; i < positions.length; i++) {
    const axis = i % 3
    box[axis] = Math.min(box[axis]!, positions[i]!)
    box[axis + 3] = Math.max(box[axis + 3]!, positions[i]!)
  }
  return box
}

/** Which of the returned bodies can be taken over, and why the others cannot. */
export function planBlenderReturn(
  document: DirectDocument,
  text: string,
): BlenderReturn & { refused: BlenderRefusal[] } {
  const { projectId, bodies } = parse(text)
  if (!document.blenderProjectId || projectId !== document.blenderProjectId)
    throw Error('This file belongs to another project.')
  const known = new Map(document.bodies.map(body => [body.id, body]))
  const plan: BlenderReturn & { refused: BlenderRefusal[] } = { moves: [], meshes: [], refused: [] }
  for (const returned of bodies) {
    const body = known.get(returned.id)
    const refuse = (reason: BlenderRefusal['reason']) => plan.refused.push({ name: returned.name, reason })
    if (returned.mesh) {
      if (body && !isPlainMeshBody(body)) refuse('exact')
      else plan.meshes.push(returned)
      continue
    }
    if (!body) {
      refuse('missing')
      continue
    }
    if (body.livePattern || body.instance?.pattern) {
      refuse('array')
      continue
    }
    const here = bounds(body.mesh.positions)
    // Blender keeps single precision.
    const tolerance = 1e-6 + 1e-5 * Math.max(...here.map(Math.abs))
    if (here.some((value, i) => Math.abs(value - returned.from![i]!) > tolerance)) refuse('changed')
    else plan.moves.push({ id: body.id, place: returned.place! })
  }
  return plan
}

const significant = (value: number, digits: number) => Number(value.toPrecision(digits))

/** Rotation and scale of a similarity, freed from the noise of single precision. */
function similarity(place: Matrix): { axis: Vec3; angle: number; scale: number } {
  const m = place.slice(0, 3).map(row => row.slice(0, 3))
  const column = (c: number) => Math.hypot(m[0]![c]!, m[1]![c]!, m[2]![c]!)
  const scale = (column(0) + column(1) + column(2)) / 3
  const r = m.map(row => row.map(value => value / scale)) as number[][]
  const at = (i: number, j: number) => r[i]![j]!
  const determinant =
    at(0, 0) * (at(1, 1) * at(2, 2) - at(1, 2) * at(2, 1)) -
    at(0, 1) * (at(1, 0) * at(2, 2) - at(1, 2) * at(2, 0)) +
    at(0, 2) * (at(1, 0) * at(2, 1) - at(1, 1) * at(2, 0))
  const skew = [0, 1, 2].some(i =>
    [0, 1, 2].some(j => Math.abs(at(0, i) * at(0, j) + at(1, i) * at(1, j) + at(2, i) * at(2, j) - +(i === j)) > 1e-4),
  )
  if (!(scale > 0) || skew || determinant < 0) throw Error('Blender returned a place that stretches or mirrors a body.')
  // The largest quaternion component is the stable one to divide by, near half a turn as well.
  const trace = at(0, 0) + at(1, 1) + at(2, 2)
  const squares = [trace, ...[0, 1, 2].map(i => 2 * at(i, i) - trace)]
  const largest = squares.indexOf(Math.max(...squares))
  const q = [0, 0, 0, 0]
  q[largest] = Math.sqrt(1 + squares[largest]!) / 2
  const f = 1 / (4 * q[largest]!)
  const minus = [at(2, 1) - at(1, 2), at(0, 2) - at(2, 0), at(1, 0) - at(0, 1)]
  if (largest === 0) for (let i = 0; i < 3; i++) q[i + 1] = minus[i]! * f
  else {
    const i = largest - 1
    q[0] = minus[i]! * f
    for (let j = 0; j < 3; j++) if (j !== i) q[j + 1] = (at(i, j) + at(j, i)) * f
  }
  const length = Math.hypot(q[1]!, q[2]!, q[3]!)
  const angle = Math.round((2 * Math.atan2(length, q[0]!) * 180e5) / Math.PI) / 1e5
  const clean = Math.abs(scale - 1) < 1e-5 ? 1 : significant(scale, 6)
  if (length < 1e-9 || angle === 0) return { axis: [0, 0, 1], angle: 0, scale: clean }
  const axis = [q[1]!, q[2]!, q[3]!].map(value => {
    const part = value / length
    return Math.abs(part) < 1e-6 ? 0 : Math.abs(part) > 1 - 1e-9 ? Math.sign(part) : part
  }) as Vec3
  return { axis, angle, scale: clean }
}

/** The same movement as a matrix, for linked instances. */
function matrixOf({ axis, angle, scale }: ReturnType<typeof similarity>, shift: Vec3): Matrix {
  const radians = (angle * Math.PI) / 180
  const quarter = angle % 90 === 0
  const [c, s] = quarter
    ? [Math.round(Math.cos(radians)), Math.round(Math.sin(radians))]
    : [Math.cos(radians), Math.sin(radians)]
  const [x, y, z] = axis
  const rows = [
    [c + x * x * (1 - c), x * y * (1 - c) - z * s, x * z * (1 - c) + y * s],
    [y * x * (1 - c) + z * s, c + y * y * (1 - c), y * z * (1 - c) - x * s],
    [z * x * (1 - c) - y * s, z * y * (1 - c) + x * s, c + z * z * (1 - c)],
  ]
  return [...rows.map((row, i) => [...row.map(value => value * scale), shift[i]!]), [0, 0, 0, 1]]
}

/** Exact bodies stay exact: they are moved, not replaced. */
export function applyBlenderReturn(
  document: DirectDocument,
  returned: BlenderReturn,
  cache?: SolidInstanceBatchCache,
): DirectDocument {
  const next = structuredClone(document)
  const moves = new Map(
    returned.moves.map(({ id, place }) => {
      const turn = similarity(place)
      const shift = [0, 1, 2].map(i => Math.round(significant(place[i]![3]!, 7) * 1e6) / 1e6) as Vec3
      return [id, { turn, matrix: matrixOf(turn, shift) }]
    }),
  )
  const sources = new Map(next.bodies.filter(body => !body.instance).map(body => [body.id, body]))
  next.bodies = next.bodies.map(body => {
    const move = moves.get(body.id)
    if (body.instance) {
      const source = moves.get(body.instance.sourceId)
      if (body.instance.pattern || (!move && !source)) return body
      // An instance follows its source; in Blender each object stands on its own.
      let matrix = body.instance.matrix
      if (move) matrix = multiply(move.matrix, matrix)
      if (source && sources.has(body.instance.sourceId)) matrix = multiply(matrix, inverse(source.matrix))
      return { ...body, instance: { ...body.instance, matrix } }
    }
    if (!move) return body
    // The kernel turns a body about the middle of its bounds.
    const box = bounds(body.mesh.positions)
    const middle = [0, 1, 2].map(i => box[i]! * 0.5 + box[i + 3]! * 0.5)
    const delta = [0, 1, 2].map(
      i =>
        move.matrix[i]!.slice(0, 3).reduce((sum, value, j) => sum + value * middle[j]!, move.matrix[i]![3]!) -
        middle[i]!,
    ) as Vec3
    return transformBodies([body], delta, move.turn.axis, move.turn.angle, move.turn.scale)[0]!
  })
  for (const { id, name, mesh, material } of returned.meshes) {
    const body = next.bodies.find(item => item.id === id)
    if (body && !isPlainMeshBody(body)) throw Error('Only a mesh body can be replaced: ' + body.name)
    const taken = { positions: Float64Array.from(mesh!.positions), indices: Uint32Array.from(mesh!.indices) }
    normalizePolygonMesh(taken)
    if (body) body.mesh = taken
    else next.bodies.push({ id, name: name.slice(0, 100) || 'Blender', mesh: taken, ...(material ? { material } : {}) })
  }
  return resolveSolidInstances(next, cache)
}
