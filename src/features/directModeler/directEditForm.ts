import { cylindricalDiameter } from './diameterEdit'
import type { DirectBody } from '../../app/directModeling'
import type { DirectOperation, DirectReplacement, DirectStock, DirectStep, NurbsBrep } from '../../kernel/geometry/brep'
import type { BossThreadEdit, DrilledHoleEdit, HoleThread } from '../../kernel/geometry/brep/directEdit'
import type { SurfaceBodyWire } from '../../kernel/surfaceBodyPreview'

import { isGearStock } from '../../app/directFeatureHistory'

export const stockOptions = {
  gear: {
    kind: 'gear',
    module: 1.5,
    teeth: 32,
    height: 10,
    pressureAngle: 20,
    helixAngle: -35,
    herringbone: true,
    bore: 44,
    internal: false,
    rimWidth: 2,
    clearance: 0.1,
    backlash: 0.05,
  },
  block: { kind: 'block', min: [0, 0, 0], max: [40, 30, 20] },
  tube: { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], height: 12, outerRadius: 10, innerRadius: 6 },
  cylinder: { kind: 'cylinder', origin: [0, 0, 0], axis: [0, 0, 1], radius: 10, heights: [0, 15] },
  frustum: { kind: 'frustum', origin: [0, 0, 0], axis: [0, 0, 1], bottomRadius: 10, topRadius: 6, height: 12 },
  sphere: { kind: 'sphere', center: [0, 0, 0], radius: 10 },
  torus: { kind: 'torus', center: [0, 0, 0], axis: [0, 0, 1], major: 12, minor: 3 },
} satisfies Record<string, DirectStock>
export type StockKind = keyof typeof stockOptions
export const editKinds = [
  'offset',
  'move',
  'hole',
  'boss-thread',
  'replace',
  'tweak',
  'blend',
  'lighten',
  'tooth',
  'fillet',
  'resize-round',
  'chamfer',
  'split-face',
  'join-faces',
  'merge-grid',
  'split-edge',
  'join-edges',
  'delete',
  'reface',
  'snap',
  'defeature',
] as const
export type EditKind = (typeof editKinds)[number]
export const targetKinds = ['cap', 'frustum', 'tube', 'sphere', 'torus', 'surface'] as const

export function canEdit(body: DirectBody | null | undefined): body is DirectBody & { brep: NurbsBrep } {
  return (
    !!body?.brep &&
    !body.instance &&
    !body.livePattern &&
    !body.featureHistory &&
    !body.exactFullRound &&
    body.brep.bodies.length === 1 &&
    body.brep.shells.every(s => s.closed) &&
    !!body.brep.topologyIds
  )
}
export function nameEdit(k: DirectOperation['kind'], ru: boolean) {
  return {
    move: ['Перенести грань', 'Move face'],
    offset: ['Сместить грань', 'Offset face'],
    replace: ['Заменить поверхность', 'Replace surface'],
    tweak: ['Повернуть грань', 'Rotate face'],
    hole: ['Отверстие', 'Hole'],
    'boss-thread': ['Наружная резьба', 'External thread'],
    tooth: ['Профиль зуба', 'Gear tooth profile'],
    lighten: ['Облегчить деталь', 'Lighten solid'],
    blend: ['Переходы на рёбрах', 'Edge blends'],
    fillet: ['Скруглить ребро', 'Fillet edge'],
    chamfer: ['Снять фаску', 'Chamfer edge'],
    'resize-round': ['Изменить скругление', 'Change round'],
    'split-face': ['Разделить грань', 'Split face'],
    'merge-grid': ['Объединить участки NURBS', 'Merge NURBS patches'],
    'join-faces': ['Объединить грани', 'Join faces'],
    'split-edge': ['Разделить ребро', 'Split edge'],
    'join-edges': ['Объединить рёбра', 'Join edges'],
    canonicalize: ['Привести поверхность к канонической', 'Canonicalize surface'],
    rechart: ['Перестроить карту поверхности', 'Rechart surface'],
    simplify: ['Упростить поверхности', 'Simplify surfaces'],
    delete: ['Удалить грань', 'Delete face'],
    reface: ['Заменить грани одной', 'Replace faces by one'],
    snap: ['Подогнать поверхность', 'Fit surface'],
    defeature: ['Упростить деталь', 'Simplify part'],
    recognize: ['Распознать элементы', 'Recognize features'],
    remove: ['Убрать элемент', 'Remove feature'],
  }[k][ru ? 0 : 1]!
}
export function nameStock(k: DirectReplacement['kind'] | StockKind, ru: boolean) {
  return {
    gear: ['Шевронное колесо, 32 зуба', '32-tooth herringbone gear'],
    block: ['Блок', 'Block'],
    cylinder: ['Цилиндр', 'Cylinder'],
    tube: ['Втулка', 'Sleeve'],
    frustum: ['Конус', 'Cone'],
    sphere: ['Сфера', 'Sphere'],
    torus: ['Тор', 'Torus'],
    cap: ['Торцевая плоскость', 'End plane'],
    surface: ['Поверхность NURBS', 'NURBS surface'],
  }[k][ru ? 0 : 1]!
}
export function replacement(k: DirectReplacement['kind'], m: NurbsBrep): DirectReplacement {
  switch (k) {
    case 'cap':
      return { kind: k, pointMm: [0, 0, 16] }
    case 'frustum':
      return { kind: k, radiiMm: [12, 6] }
    case 'tube':
      return { kind: k, outerMm: 12, innerMm: 7 }
    case 'torus':
      return { kind: k, majorMm: 14, minorMm: 4 }
    case 'sphere':
      return { kind: k, radiusMm: 12 }
    case 'surface':
      return { kind: k, surface: structuredClone(m.faces[0]!.surface) }
  }
}

export function outerVertices(m: NurbsBrep, face: number) {
  const f = m.faces[face]
  return f ? m.loops[f.outer]!.coedges.map(c => m.edges[c.edge]!.vertices[c.reversed ? 1 : 0]) : []
}
/** Ends that a cut of the face may take: vertices that occur once on its wires. */
export function cutVertices(m: NurbsBrep, face: number) {
  const f = m.faces[face]
  if (!f) return []
  const all = [f.outer, ...f.holes].flatMap(w =>
    m.loops[w]!.coedges.map(c => m.edges[c.edge]!.vertices[c.reversed ? 1 : 0]),
  )
  return all.filter((v, i) => all.indexOf(v) === i && all.lastIndexOf(v) === i)
}
export function faceDiagonal(m: NurbsBrep, face: number): [number, number] {
  const ring = outerVertices(m, face)
  return [ring[0]!, ring[Math.floor(ring.length / 2)]!]
}
export function nativeInterval(m: NurbsBrep, edge: number): [number, number] | null {
  const curve = m.edges[edge]?.curve
  return curve ? [curve.knots[curve.degree]!, curve.knots[curve.controlPoints.length]!] : null
}
export function edgeMiddle(m: NurbsBrep, edge: number) {
  const [a, b] = nativeInterval(m, edge)!
  return a / 2 + b / 2
}
/** Coarse metric threads of ISO 261: nominal diameter and pitch. */
export const METRIC_THREADS = [
  [2, 0.4],
  [2.5, 0.45],
  [3, 0.5],
  [4, 0.7],
  [5, 0.8],
  [6, 1],
  [8, 1.25],
  [10, 1.5],
  [12, 1.75],
  [16, 2],
  [20, 2.5],
  [24, 3],
] as const
/** Give the hole a thread; its drill diameter is the nominal one less the pitch. */
export function threadHole(edit: DrilledHoleEdit, diameterMm: number, pitchMm: number) {
  const thread = edit.thread ?? { form: 'designation', left: false, depthMm: null }
  edit.thread = { ...thread, diameterMm, pitchMm }
  edit.diameterMm = Number((diameterMm - pitchMm).toPrecision(12))
}
export function setThreadForm(edit: DrilledHoleEdit, form: 'none' | HoleThread['form']) {
  if (form === 'none') return void delete edit.thread
  if (!edit.thread) {
    const [diameter, pitch] = METRIC_THREADS.filter(([d]) => d <= edit.diameterMm * 1.25).at(-1) ?? METRIC_THREADS[0]
    threadHole(edit, diameter, pitch)
  }
  edit.thread!.form = form
  setThreadDepth(edit, edit.thread!.depthMm)
}
/** Null threads the whole hole. Modeled turns then end on a flat floor. */
export function setThreadDepth(edit: DrilledHoleEdit, depthMm: number | null) {
  if (!edit.thread) return
  edit.thread.depthMm = depthMm
  if (edit.thread.form !== 'modeled' || depthMm === null) delete edit.thread.runOutMm
  if (edit.thread.form === 'modeled' && depthMm === null) edit.pointAngleDeg = 180
}
/** Give modeled turns a run-out of 1.25 pitches, the short one of ISO 3508, or take it away. */
export function setRunOut(thread: { pitchMm: number; runOutMm?: number }, on: boolean) {
  if (on) thread.runOutMm = Number((thread.pitchMm * 1.25).toPrecision(3))
  else delete thread.runOutMm
}
/** A first depth of a thread that ends inside its hole; modeled turns leave a plain part below them. */
export function partialThreadDepth(edit: DrilledHoleEdit) {
  const nominal = edit.thread?.diameterMm ?? edit.diameterMm
  if (edit.thread?.form !== 'modeled') return Math.min(edit.depthMm, nominal)
  const above = edit.head === 'counterbore' ? edit.headDepthMm : 0
  const room = edit.through ? nominal : Math.min(nominal, (edit.depthMm - above) * 0.75)
  return Number((above + room).toPrecision(6))
}
/** A through hole in the middle of the face, a quarter of the face wide. */
export function holeEdit(m: NurbsBrep, face: number): DirectOperation {
  const points = outerVertices(m, face).map(v => m.vertices[v]!.point)
  const span = [0, 1, 2].map(i => {
    const values = points.map(p => p[i]!)
    return [Math.min(...values), Math.max(...values)] as const
  })
  const sides = span.map(([a, b]) => b - a).filter(x => x > m.toleranceMm)
  const diameterMm = Number((Math.min(...sides, 40) / 4).toPrecision(2))
  return {
    kind: 'hole',
    face,
    centerMm: span.map(([a, b]) => a / 2 + b / 2) as [number, number, number],
    diameterMm,
    through: true,
    depthMm: diameterMm * 2,
    head: 'none',
    headDiameterMm: diameterMm * 2,
    headDepthMm: diameterMm,
    headAngleDeg: 90,
    pointAngleDeg: 118,
  }
}
/** Distance between opposite corners of a round face; zero for any other face. */
export function roundEnd(m: NurbsBrep, face: number) {
  const f = m.faces[face]
  if (!f || f.holes.length || f.surface.degreeU !== 1 || f.surface.degreeV !== 1) return 0
  const wire = m.loops[f.outer]!.coedges
  if (wire.length !== 4 || wire.some(c => m.edges[c.edge]!.curve.degree !== 2)) return 0
  const [a, , b] = outerVertices(m, face).map(v => m.vertices[v]!.point)
  return Math.hypot(...a!.map((x, i) => x - b![i]!))
}
/** Height of the walls that meet the round face. */
function bossHeight(m: NurbsBrep, face: number) {
  const point = (v: number) => m.vertices[v]!.point
  const rim = outerVertices(m, face)
  const edges = new Set(m.loops[m.faces[face]!.outer]!.coedges.map(c => c.edge))
  const beside = m.faces.flatMap((f, i) => (m.loops[f.outer]!.coedges.some(c => edges.has(c.edge)) ? [i] : []))
  const far = beside.flatMap(i => outerVertices(m, i)).filter(v => !rim.includes(v))
  const to = (v: number) => Math.min(...rim.map(r => Math.hypot(...point(r).map((x, i) => x - point(v)[i]!))))
  return Math.min(...far.map(to))
}
/** The usual pitch of the diameter and a length of one and a half diameters, if the boss is long enough for it;
 * prefers a round face. */
export function bossThreadEdit(m: NurbsBrep, selected: number): BossThreadEdit {
  const face = roundEnd(m, selected)
    ? selected
    : Math.max(
        0,
        m.faces.findIndex((_, i) => roundEnd(m, i)),
      )
  const diameter = roundEnd(m, face)
  const [, pitchMm] = METRIC_THREADS.filter(([d]) => d <= diameter + 1e-6).at(-1) ?? METRIC_THREADS[0]
  const most = diameter ? Math.min(diameter * 1.5, bossHeight(m, face) * 0.8) : pitchMm * 4
  const lengthMm = Number(most.toPrecision(3))
  return { kind: 'boss-thread', form: 'modeled', face, pitchMm, left: false, starts: 1, lengthMm }
}
/** Only modeled turns have a chamfer and a run-out. A new chamfer passes the roots of the thread with some spare. */
export function setBossForm(edit: BossThreadEdit, form: HoleThread['form']) {
  edit.form = form
  if (form === 'modeled') return
  delete edit.chamferMm
  delete edit.runOutMm
}
export function setBossChamfer(edit: BossThreadEdit, on: boolean) {
  if (on) edit.chamferMm = Number((edit.pitchMm * 0.75).toPrecision(2))
  else delete edit.chamferMm
}
function toothEdit(m: NurbsBrep, face: number, body?: DirectBody): DirectOperation {
  const source = body?.directJournal?.source
  const stock = source && 'kind' in source && source.kind === 'placed' ? source.stock : source
  const saved = body?.directJournal?.events
    .slice(0, body.directJournal.cursor)
    .reverse()
    .map(e => e.change)
    .find(c => 'edit' in c && c.edit.kind === 'tooth')
  const hint =
    saved && 'edit' in saved && saved.edit.kind === 'tooth'
      ? saved.edit.gear
      : stock && 'kind' in stock && stock.kind === 'gear'
        ? stock
        : body?.gearRecipe
  const gear = isGearStock(hint) ? { ...hint } : { ...stockOptions.gear }
  const cap = m.faces.at(-2)
  const loop = gear.internal ? cap?.holes[0] : cap?.outer
  const wire = loop === undefined ? undefined : m.loops[loop]?.coedges
  const width = (wire?.length ?? 0) / gear.teeth
  const count = (m.faces.length - 2) / (gear.herringbone && gear.helixAngle ? 2 : 1)
  const i = wire?.findIndex(c => c.edge === face % count) ?? -1
  const pick = i >= 0 && (width === 4 || width === 6)
  const sector = pick ? Math.floor(i / width) : 0
  const side =
    pick && wire ? wire.slice(sector * width, i + 1).filter(c => m.edges[c.edge]!.curve.degree > 2).length : 0
  return {
    kind: 'tooth',
    gear,
    sector,
    flank: side === 2 ? 1 : 0,
    pole: 2,
    offsetMm: [0.001, 0],
    preserveTangents: true,
  }
}
export function initialEdit(kind: EditKind, m: NurbsBrep, face: number, body?: DirectBody): DirectOperation {
  const selected = m.faces[face]!
  const plane = selected.surface.degreeU === 1 && selected.surface.degreeV === 1 && !selected.holes.length
  const edge = Math.max(
    0,
    m.edges.findIndex(e => {
      const [a, b] = e.vertices.map(v => m.vertices[v]!.point)
      return a![2] !== b![2] && a![0] === b![0] && a![1] === b![1]
    }),
  )
  switch (kind) {
    case 'split-face':
      return { kind, face, vertices: faceDiagonal(m, face) }
    case 'split-edge': {
      const first = m.loops[selected.outer]!.coedges.find(c => !m.edges[c.edge]!.degenerate)?.edge ?? edge
      return { kind, edge: first, parameter: edgeMiddle(m, first) }
    }
    case 'merge-grid': {
      const sides = new Set(m.loops[selected.outer]!.coedges.map(c => c.edge))
      const adjacent = m.faces.findIndex(
        (f, i) =>
          i !== face &&
          m.loops[f.outer]!.coedges.some(c => sides.has(c.edge) && !m.edges[c.edge]!.degenerate) &&
          f.surface.degreeU === selected.surface.degreeU &&
          f.surface.degreeV === selected.surface.degreeV,
      )
      return { kind, faceIds: adjacent >= 0 ? [face, adjacent] : [face] }
    }
    case 'reface':
      return { kind, faceIds: [face], join: 'best' }
    case 'resize-round':
      return { kind, faceIds: [face], radiusMm: 1, connected: true }
    case 'join-faces':
      return { kind, edge: m.edges.length - 1 }
    case 'join-edges': {
      const last = m.edges.length - 1
      return { kind, edge: last, vertex: Math.max(...m.edges[last]!.vertices) }
    }
    case 'offset': {
      const cylindrical = cylindricalDiameter(selected.surface) !== undefined
      return {
        kind,
        face,
        scope: plane || cylindrical ? 'local' : 'carrier',
        distanceMm: cylindrical ? 0 : 1,
      }
    }
    case 'move':
      return { kind, face, scope: plane ? 'plane' : 'carrier', vectorMm: [0, 0, 1] }
    case 'tweak':
      return { kind, face, origin: [0, 0, 0], axis: [0, 1, 0], angleDeg: 5 }
    case 'hole':
      return holeEdit(m, face)
    case 'boss-thread':
      return bossThreadEdit(m, face)
    case 'tooth':
      return toothEdit(m, face, body)
    case 'lighten':
      return {
        kind,
        axis: 'z',
        pattern: 'grid',
        cellMm: 10,
        ribMm: 1.5,
        rimMm: 2,
        bottomMm: 1,
        topMm: 0,
        lineWidthMm: 0.45,
        perimeters: 2,
        seed: 42,
        jitter: 0.6,
      }
    case 'blend':
      return { kind, edges: [{ edge, kind: 'round', radiiMm: [1, 1] }] }
    case 'fillet':
      return { kind, edge, radiusMm: 1 }
    case 'chamfer':
      return { kind, edge, distanceMm: 1 }
    case 'delete':
      return { kind, face, strategy: 'auto' }
    case 'snap':
      return { kind, face, toleranceMm: 0.001 }
    case 'replace': {
      const target =
        m.faces.length === 10 && m.faces.some(f => f.holes.length)
          ? 'tube'
          : m.faces.length === 16
            ? 'torus'
            : m.faces.length === 8
              ? 'sphere'
              : 'frustum'
      return { kind, face, target: replacement(target, m) }
    }
    case 'defeature':
      return { kind, holes: true, fillets: false, pockets: false, dryRun: false }
  }
}

export function nextStep(steps: Pick<DirectStep, 'id'>[]) {
  let n = 1
  while (steps.some(s => s.id === 'op' + n)) n++
  return 'op' + n
}
export function selectedLines(
  p: { model: NurbsBrep; lines: SurfaceBodyWire },
  faces: number[],
  edge?: number | number[],
) {
  const m = p.model
  const selected = new Set<number>()
  for (const i of faces) {
    const f = m.faces[i]
    if (f) for (const loop of [f.outer, ...f.holes]) for (const c of m.loops[loop]!.coedges) selected.add(c.edge)
  }
  if (Array.isArray(edge)) for (const i of edge) selected.add(i)
  else if (edge !== undefined) selected.add(edge)
  let cursor = 0
  const lines: SurfaceBodyWire = []
  for (const [i, e] of m.edges.entries()) {
    if (e.degenerate) continue
    if (selected.has(i)) lines.push(p.lines[cursor]!)
    cursor++
  }
  return lines
}
