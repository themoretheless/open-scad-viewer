import type { NurbsBrep } from '../kernel/geometry/brep/core'
import { directBrepDigest } from '../core/directBrepDigest'
import type {
  DirectChange,
  DirectDocument,
  DirectOperation,
  DirectStep,
  DirectStock,
  DrilledHoleEdit,
  HoleThread,
} from '../kernel/geometry/brep/directEdit'
import { boreStock } from './directFeatureHistory'

const record = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v)
const positive = (x: number) => Number.isFinite(x) && x > 0
const vector = (x: unknown, n = 3) => Array.isArray(x) && x.length === n && x.every(Number.isFinite)
const axis = (x: number[]) => vector(x) && x.some(v => v !== 0)
const id = (x: unknown) => typeof x === 'string' && /^[a-zA-Z0-9_.-]{1,64}$/.test(x)
const hash = (x: unknown) => typeof x === 'string' && /^[0-9a-f]{64}$/.test(x)
const face = (x: unknown) => typeof x === 'string' && /^f:[0-9a-f]{32}$/.test(x)
const exact = (v: object, ...fields: string[]) =>
  Object.keys(v).length === fields.length && fields.every(k => Object.hasOwn(v, k))
const ids = (v: unknown, limit: number, check: (x: unknown) => boolean) =>
  Array.isArray(v) && v.length <= limit && v.every(check) && new Set(v).size === v.length

function journalSource(s: DirectDocument['source']) {
  if (!s || typeof s !== 'object') return false
  if (!('kind' in s) || s.kind !== 'placed') return source(s)
  return (
    exact(s, 'kind', 'stock', 'matrix') &&
    source(s.stock) &&
    Array.isArray(s.matrix) &&
    s.matrix.length === 4 &&
    s.matrix.every(row => vector(row, 4)) &&
    s.matrix[3]!.every((x, i) => x === (i === 3 ? 1 : 0))
  )
}
function source(s: DirectStock) {
  if (!s || typeof s !== 'object') return false
  if (!('kind' in s)) return record(s) && boreStock(s) && s.faces.length <= 4096 && s.edges.length <= 16384
  switch (s.kind) {
    case 'block':
      return exact(s, 'kind', 'min', 'max') && vector(s.min) && vector(s.max) && s.max.every((x, i) => x > s.min[i]!)
    case 'gear':
    case 'tube':
      return boreStock(s as unknown as Record<string, unknown>)
    case 'sphere':
      return (
        exact(s, 'kind', 'center', 'radius', ...('poleCharts' in s ? ['poleCharts'] : [])) &&
        vector(s.center) &&
        positive(s.radius) &&
        (!('poleCharts' in s) || typeof s.poleCharts === 'boolean')
      )
    case 'torus':
      return (
        exact(s, 'kind', 'center', 'axis', 'major', 'minor') &&
        vector(s.center) &&
        axis(s.axis) &&
        positive(s.minor) &&
        positive(s.major) &&
        s.major > s.minor
      )
    case 'cone':
      return (
        exact(s, 'kind', 'apex', 'axis', 'radius', 'height') &&
        vector(s.apex) &&
        axis(s.axis) &&
        positive(s.radius) &&
        positive(s.height)
      )
    case 'frustum':
      return (
        exact(s, 'kind', 'origin', 'axis', 'bottomRadius', 'topRadius', 'height') &&
        vector(s.origin) &&
        axis(s.axis) &&
        [s.bottomRadius, s.topRadius].every(x => Number.isFinite(x) && x >= 0) &&
        s.topRadius + s.bottomRadius > 0 &&
        positive(s.height)
      )
    case 'cylinder':
      return (
        exact(s, 'kind', 'origin', 'axis', 'radius', 'heights') &&
        vector(s.origin) &&
        axis(s.axis) &&
        positive(s.radius) &&
        vector(s.heights, 2) &&
        s.heights[0] < s.heights[1]
      )
    default:
      return false
  }
}

const vertex = (v: unknown) => typeof v === 'string' && /^v:[a-f0-9]{32}$/.test(v)
const edgeId = (v: unknown) => typeof v === 'string' && /^e:[0-9a-f]{32}$/.test(v)
const sizes = (v: unknown) => Array.isArray(v) && v.length >= 1 && v.length <= 8 && v.every(positive)
function holeThread(e: { thread?: HoleThread }) {
  if (!('thread' in e)) return true
  const t = e.thread
  return (
    record(t) &&
    exact(
      t,
      'form',
      'diameterMm',
      'pitchMm',
      'left',
      'depthMm',
      ...('starts' in t ? ['starts'] : []),
      ...('runOutMm' in t ? ['runOutMm'] : []),
    ) &&
    (!('runOutMm' in t) || (t.form === 'modeled' && t.depthMm !== null && positive(t.runOutMm))) &&
    [1, 2, 3, 4, 5, 6, 7, 8].includes(t.starts ?? 1) &&
    ['designation', 'modeled'].includes(t.form) &&
    typeof t.left === 'boolean' &&
    [t.diameterMm, t.pitchMm, t.depthMm ?? 1].every(x => positive(x) && x <= 2e6) &&
    t.pitchMm < t.diameterMm
  )
}
function hole(e: DrilledHoleEdit<string>) {
  return (
    exact(
      e,
      'kind',
      'face',
      'centerMm',
      'diameterMm',
      'through',
      'depthMm',
      'head',
      'headDiameterMm',
      'headDepthMm',
      'headAngleDeg',
      'pointAngleDeg',
      ...('thread' in e ? ['thread'] : []),
    ) &&
    holeThread(e) &&
    vector(e.centerMm) &&
    typeof e.through === 'boolean' &&
    ['none', 'counterbore', 'countersink'].includes(e.head) &&
    [e.diameterMm, e.depthMm, e.headDiameterMm, e.headDepthMm].every(x => positive(x) && x <= 2e6) &&
    e.headAngleDeg >= 30 &&
    e.headAngleDeg <= 150 &&
    e.pointAngleDeg >= 30 &&
    e.pointAngleDeg <= 180
  )
}
function edit(e: DirectOperation<string>) {
  if (!e || typeof e !== 'object') return false
  if ('face' in e && !face(e.face)) return false
  if ('edge' in e && !edgeId(e.edge)) return false
  const fields = (...names: string[]) => exact(e, 'kind', ...names)
  switch (e.kind) {
    case 'move':
      return fields('face', 'vectorMm', 'scope') && ['plane', 'carrier'].includes(e.scope) && vector(e.vectorMm)
    case 'offset':
      return (
        fields('face', 'distanceMm', 'scope') &&
        ['strict', 'local', 'carrier'].includes(e.scope) &&
        Number.isFinite(e.distanceMm)
      )
    case 'split-face':
      return (
        fields('face', 'vertices') &&
        Array.isArray(e.vertices) &&
        e.vertices.length >= 2 &&
        e.vertices.length <= 32 &&
        e.vertices.length % 2 === 0 &&
        e.vertices.every(vertex) &&
        new Set(e.vertices).size === e.vertices.length
      )
    case 'merge-grid':
      return fields('faceIds') && ids(e.faceIds, 64, face) && e.faceIds.length >= 2
    case 'reface':
      return (
        fields('faceIds', 'join') && ids(e.faceIds, 64, face) && ['best', 'smooth', 'sharp'].includes(e.join as string)
      )
    case 'resize-round':
      return (
        fields('faceIds', 'radiusMm', 'connected') &&
        ids(e.faceIds, 64, face) &&
        Number.isFinite(e.radiusMm) &&
        e.radiusMm >= 0 &&
        e.radiusMm <= 1e6 &&
        typeof e.connected === 'boolean'
      )
    case 'join-faces':
      return fields('edge')
    case 'split-edge':
      return fields('edge', 'parameter') && Number.isFinite(e.parameter)
    case 'join-edges':
      return fields('edge', 'vertex') && vertex(e.vertex)
    case 'tooth':
      return (
        fields('gear', 'sector', 'flank', 'pole', 'offsetMm', 'preserveTangents') &&
        e.gear?.kind === 'gear' &&
        source(e.gear) &&
        e.gear.teeth >= 3 &&
        e.gear.teeth <= 256 &&
        Number.isSafeInteger(e.sector) &&
        e.sector >= 0 &&
        e.sector < e.gear.teeth &&
        (e.flank === 0 || e.flank === 1) &&
        Number.isSafeInteger(e.pole) &&
        e.pole >= (e.preserveTangents ? 2 : 1) &&
        e.pole <= 254 &&
        vector(e.offsetMm, 2) &&
        e.offsetMm.some(x => x !== 0) &&
        typeof e.preserveTangents === 'boolean'
      )
    case 'lighten':
      return (
        fields(
          'axis',
          'pattern',
          'cellMm',
          'ribMm',
          'rimMm',
          'bottomMm',
          'topMm',
          'lineWidthMm',
          'perimeters',
          'seed',
          'jitter',
        ) &&
        ['x', 'y', 'z'].includes(e.axis) &&
        ['grid', 'web', 'isogrid', 'triangles', 'honeycomb'].includes(e.pattern) &&
        [e.cellMm, e.ribMm, e.rimMm, e.bottomMm, e.topMm, e.lineWidthMm].every(
          x => Number.isFinite(x) && x >= 0 && x <= 2e6,
        ) &&
        e.lineWidthMm > 0 &&
        e.ribMm > 0 &&
        e.ribMm < e.cellMm / 2 &&
        e.lineWidthMm * e.perimeters <= e.ribMm + 1e-10 &&
        Number.isSafeInteger(e.seed) &&
        Number.isSafeInteger(e.perimeters) &&
        e.perimeters >= 1 &&
        e.perimeters <= 8 &&
        Number.isFinite(e.jitter) &&
        e.jitter >= 0 &&
        e.jitter <= 1
      )
    case 'hole':
      return hole(e)
    case 'boss-thread':
      return (
        fields(
          'face',
          'pitchMm',
          'left',
          'starts',
          'lengthMm',
          ...('form' in e ? ['form'] : []),
          ...('chamferMm' in e ? ['chamferMm'] : []),
          ...('runOutMm' in e ? ['runOutMm'] : []),
        ) &&
        (!('chamferMm' in e) || (e.form === 'modeled' && positive(e.chamferMm))) &&
        (!('runOutMm' in e) || (e.form === 'modeled' && positive(e.runOutMm))) &&
        (!('form' in e) || e.form === 'designation' || e.form === 'modeled') &&
        positive(e.pitchMm) &&
        positive(e.lengthMm) &&
        typeof e.left === 'boolean' &&
        Number.isSafeInteger(e.starts) &&
        e.starts >= 1 &&
        e.starts <= 8
      )
    case 'blend':
      return (
        fields('edges') &&
        Array.isArray(e.edges) &&
        e.edges.length >= 1 &&
        e.edges.length <= 128 &&
        e.edges.every(
          x =>
            x &&
            typeof x === 'object' &&
            edgeId(x.edge) &&
            (x.kind === 'round'
              ? exact(x, 'kind', 'edge', 'radiiMm') && sizes(x.radiiMm)
              : ['chamfer', 'g2', 'g3'].includes(x.kind) &&
                exact(x, 'kind', 'edge', 'face', 'firstMm', 'otherMm') &&
                face(x.face) &&
                sizes(x.firstMm) &&
                sizes(x.otherMm)),
        ) &&
        new Set(e.edges.map(x => x.edge)).size === e.edges.length
      )
    case 'fillet':
      return fields('edge', 'radiusMm') && positive(e.radiusMm)
    case 'chamfer':
      return fields('edge', 'distanceMm') && positive(e.distanceMm)
    case 'snap':
      return fields('face', 'toleranceMm') && positive(e.toleranceMm)
    case 'delete':
      return fields('face', 'strategy') && ['auto', 'extend', 'patch'].includes(e.strategy)
    case 'tweak':
      return (
        fields('face', 'origin', 'axis', 'angleDeg') && vector(e.origin) && axis(e.axis) && Number.isFinite(e.angleDeg)
      )
    case 'remove':
      return (
        fields('feature', 'faceIds') &&
        ['hole', 'fillet', 'pocket'].includes(e.feature) &&
        ids(e.faceIds, 4096, face) &&
        e.faceIds.length > 0
      )
    case 'defeature':
      return (
        fields('holes', 'pockets', 'fillets', 'dryRun') &&
        !e.dryRun &&
        [e.holes, e.pockets, e.fillets, e.dryRun].every(x => typeof x === 'boolean') &&
        (e.holes || e.pockets || e.fillets)
      )
    case 'replace': {
      if (!fields('face', 'target') || !e.target) return false
      const t = e.target
      switch (t.kind) {
        case 'cap':
          return exact(t, 'kind', 'pointMm') && vector(t.pointMm)
        case 'frustum':
          return exact(t, 'kind', 'radiiMm') && vector(t.radiiMm, 2) && t.radiiMm.every(x => x >= 0)
        case 'sphere':
          return exact(t, 'kind', 'radiusMm') && positive(t.radiusMm)
        case 'tube':
          return (
            exact(t, 'kind', 'outerMm', 'innerMm') &&
            positive(t.innerMm) &&
            positive(t.outerMm) &&
            t.outerMm > t.innerMm
          )
        case 'torus':
          return (
            exact(t, 'kind', 'majorMm', 'minorMm') &&
            positive(t.minorMm) &&
            positive(t.majorMm) &&
            t.majorMm > t.minorMm
          )
        case 'surface':
          return (
            exact(t, 'kind', 'surface') &&
            !!t.surface &&
            Array.isArray(t.surface.controlPoints) &&
            t.surface.controlPoints.length > 0
          )
        default:
          return false
      }
    }
    default:
      return false
  }
}

type Step = Pick<DirectStep, 'edit' | 'id' | 'dependsOn' | 'suppressed'>

/** Later steps get new names of what they start from, in the order of the steps. */
function rebind(plan: Step[], revised: number, moved: unknown) {
  if (!Array.isArray(moved)) return false
  let from = revised + 1
  for (const row of moved as { id: string; edit: DirectOperation<string> }[]) {
    if (!record(row) || !exact(row, 'id', 'edit') || !edit(row.edit)) return false
    const i = plan.findIndex((s, k) => k >= from && s.id === row.id)
    if (i < 0 || plan[i]!.edit.kind !== row.edit.kind) return false
    plan[i]!.edit = row.edit
    from = i + 1
  }
  return true
}

function advance(plan: Step[], c: DirectChange<string>) {
  if (!c || !id(c.id)) return false
  const i = plan.findIndex(s => s.id === c.id)
  if (c.type === 'append') {
    if (
      i >= 0 ||
      !exact(c, 'type', 'id', 'edit', 'dependsOn') ||
      !edit(c.edit) ||
      !ids(c.dependsOn, 64, id) ||
      !c.dependsOn!.every(k => plan.some(x => x.id === k))
    )
      return false
    plan.push({ id: c.id, edit: c.edit, dependsOn: c.dependsOn!, suppressed: false })
    return true
  }
  const s = plan[i]
  if (!s) return false
  switch (c.type) {
    case 'remove':
      if (!exact(c, 'type', 'id') || plan.some(x => x.dependsOn.includes(s.id))) return false
      plan.splice(i, 1)
      return true
    case 'suppress':
      if (!exact(c, 'type', 'id', 'suppressed') || typeof c.suppressed !== 'boolean') return false
      s.suppressed = c.suppressed
      return true
    case 'revise':
      if (!exact(c, 'type', 'id', 'edit', ...('dependents' in c ? ['dependents'] : [])) || !edit(c.edit)) return false
      s.edit = c.edit
      return !('dependents' in c) || rebind(plan, i, c.dependents)
    case 'reorder': {
      if (!exact(c, 'type', 'id', 'index') || !Number.isSafeInteger(c.index) || c.index < 0 || c.index >= plan.length)
        return false
      plan.splice(i, 1)
      plan.splice(c.index, 0, s)
      return plan.every((x, j) => x.dependsOn.every(k => plan.findIndex(y => y.id === k) < j))
    }
    default:
      return false
  }
}

/** Validate the complete event chain, including the redo branch. Rust
 * independently rebuilds the selected state before every operation. */
export function isDirectJournal(v: unknown): v is DirectDocument {
  if (
    !record(v) ||
    !exact(v, 'format', 'source', 'events', 'cursor', 'root') ||
    v.format !== 'direct-brep/1' ||
    !hash(v.root) ||
    !Array.isArray(v.events) ||
    v.events.length > 64 ||
    typeof v.cursor !== 'number' ||
    !Number.isSafeInteger(v.cursor) ||
    v.cursor < 0 ||
    v.cursor > v.events.length
  )
    return false
  try {
    const d = v as unknown as DirectDocument
    if (!journalSource(d.source)) return false
    const plan: Step[] = []
    let last = d.root
    for (const row of d.events) {
      if (
        !row ||
        !exact(row, 'change', 'resultHash', 'digest') ||
        !hash(row.resultHash) ||
        !hash(row.digest) ||
        !advance(plan, row.change) ||
        row.digest !== directBrepDigest(last, row.change, row.resultHash)
      )
        return false
      last = row.digest
    }
    return new TextEncoder().encode(JSON.stringify(v)).length <= 6 * 1024 * 1024
  } catch {
    return false
  }
}

/** Bind the cached B-rep to the selected event, including the stock at
 * cursor zero. Full regeneration still runs before editing or placement. */
export function matchesDirectJournal(
  document: unknown,
  model: NurbsBrep,
  expectedHash?: string,
): document is DirectDocument {
  if (!isDirectJournal(document)) return false
  try {
    const actual = directBrepDigest('body', model, '')
    if (expectedHash !== undefined && actual !== expectedHash) return false
    return document.cursor
      ? document.events[document.cursor - 1]!.resultHash === actual
      : directBrepDigest('source', document.source, actual) === document.root
  } catch {
    return false
  }
}

export function journalSteps(d: DirectDocument): Omit<DirectStep, 'report'>[] {
  const plan: Step[] = []
  for (const row of d.events.slice(0, d.cursor)) {
    if (!advance(plan, row.change)) throw Error('Invalid operation order.')
  }
  const blocked = new Set<string>()
  return plan.map(s => {
    const dangling = !s.suppressed && s.dependsOn.some(k => blocked.has(k))
    if (s.suppressed || dangling) blocked.add(s.id)
    const next = plan.findIndex(x => x.dependsOn.includes(s.id))
    const allowed: [number, number] = [
      Math.max(0, ...s.dependsOn.map(k => plan.findIndex(x => x.id === k) + 1)),
      next < 0 ? plan.length - 1 : next - 1,
    ]
    return { ...s, allowed, dangling }
  })
}

/** With equal geometry, changing a suppressed or undone step still
 * invalidates a preview built against a different branch of the journal. */
export function priorEditKey(model: NurbsBrep, journal?: DirectDocument) {
  return directBrepDigest(
    'target',
    model,
    journal ? [journal.root, journal.cursor, journal.events.at(-1)?.digest ?? ''].join('/') : '',
  )
}
