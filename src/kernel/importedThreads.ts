import type { DirectBody } from '../app/directModeling'
import { validImportedThreads, type ImportedThread } from '../app/importedThreads'
import type { StepPmiReport } from './cadStepPmi'
import { cylindricalDiameter } from './cylindricalDiameter'
import type { HoleThreadReport } from './geometry/brep/directEdit'
import type { NurbsBrep } from './geometry/brep/core'

type Point = [number, number, number]
const sub = (a: readonly number[], b: readonly number[]) => [0, 1, 2].map(i => a[i]! - b[i]!) as Point
const dot = (a: readonly number[], b: readonly number[]) => a[0]! * b[0]! + a[1]! * b[1]! + a[2]! * b[2]!
const cross = (a: Point, b: Point): Point => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
]
const along = (origin: Point, axis: Point, t: number) => origin.map((x, i) => x + axis[i]! * t) as Point
const unit = (v: Point) => v.map(x => x / Math.hypot(...v)) as Point

/** A face that still exists, and the diameter of the wall that these faces share. */
function wallOf(brep: NurbsBrep, faceIds: readonly string[]) {
  const ids: readonly string[] = brep.topologyIds?.faces ?? []
  const faces = faceIds.map(id => ids.indexOf(id)).filter(face => face >= 0)
  const sizes = faces.map(face => cylindricalDiameter(brep.faces[face]!.surface))
  const [wallMm] = sizes
  const one = wallMm !== undefined && sizes.every(size => size !== undefined && Math.abs(size - wallMm) < 1e-6)
  return { faces, wallMm: one ? wallMm : undefined }
}

/** Threads among the attributes that a STEP file gives to faces of this body. */
export function importedThreads(
  report: Pick<StepPmiReport, 'pmi'> | undefined,
  brep: NurbsBrep,
): ImportedThread[] | undefined {
  const threads = (report?.pmi?.shapeAspects ?? []).flatMap(({ attributes, candidateFaceIds }): ImportedThread[] => {
    const text = attributes?.find(({ name, kind }) => kind === 'text' && /^thread( designation)?$/i.test(name.trim()))
    if (typeof text?.value !== 'string' || !text.value.trim()) return []
    const { faces, wallMm } = wallOf(brep, candidateFaceIds)
    // The aspect belongs to another body of the assembly.
    if (!faces.length || faces.length !== candidateFaceIds.length) return []
    const length = attributes!.find(({ name, kind }) => kind === 'lengthMm' && /^thread (length|depth)$/i.test(name))
    return [
      {
        designation: text.value.trim(),
        faceIds: candidateFaceIds,
        ...(typeof length?.value === 'number' && { lengthMm: length.value }),
        ...(wallMm !== undefined && { wallMm }),
      },
    ]
  })
  return validImportedThreads(threads) ? threads : undefined
}

const fits = ({ wallMm: before }: ImportedThread, wallMm: number | undefined) =>
  before === undefined || (wallMm !== undefined && Math.abs(before - wallMm) < 1e-6)

/** Threads whose faces are all in the body and keep their size, with the current indices of the faces. */
export const liveImportedThreads = ({ brep, importedThreads: threads }: Pick<DirectBody, 'brep' | 'importedThreads'>) =>
  (brep ? (threads ?? []) : []).flatMap(thread => {
    const { faces, wallMm } = wallOf(brep!, thread.faceIds)
    return faces.length === thread.faceIds.length && fits(thread, wallMm) ? [{ thread, faces }] : []
  })

/** A wall is still there, but its new size no longer matches the designation. */
export const outgrownThreads = ({ brep, importedThreads: threads }: Pick<DirectBody, 'brep' | 'importedThreads'>) =>
  Boolean(
    brep &&
    threads?.some(thread => {
      const { faces, wallMm } = wallOf(brep, thread.faceIds)
      return faces.length > 0 && !fits(thread, wallMm)
    }),
  )

/** Center and axis of a cylinder whose control net `cylindricalDiameter` accepts. */
function cylinderAxis({ controlPoints: net, degreeU }: NurbsBrep['faces'][number]['surface']) {
  const ring = (end: 0 | 1) => (degreeU === 2 ? net.map(row => row[end]!) : net[end]!)
  const center = (points: readonly (readonly number[])[]) =>
    [0, 1, 2].map(i =>
      points.length === 3 ? points[0]![i]! + points[2]![i]! - points[1]![i]! : (points[0]![i]! + points[4]![i]!) / 2,
    ) as Point
  const origin = center(ring(0))
  return { origin, axis: unit(sub(center(ring(1)), origin)) }
}

/** Outward direction of the material at the corner of the net that shows it best. */
function outward(brep: NurbsBrep, face: number): { at: Point; normal: Point } {
  const net = brep.faces[face]!.surface.controlPoints
  let best: { at: Point; normal: Point } = { at: net[0]![0]! as Point, normal: [0, 0, 0] }
  for (const [row, next] of [
    [0, 1],
    [net.length - 1, net.length - 2],
  ] as const) {
    const at = net[row]![0]! as Point
    const u = sub(net[next]![0]!, at)
    const normal = cross(row ? (u.map(x => -x) as Point) : u, sub(net[row]![1]!, at))
    if (Math.hypot(...normal) > Math.hypot(...best.normal)) best = { at, normal }
  }
  const reversed = brep.shells.some(shell => shell.faces.some(use => use.face === face && use.reversed))
  return reversed ? { at: best.at, normal: best.normal.map(x => -x) as Point } : best
}

const edgesOf = ({ faces, loops }: NurbsBrep, face: number) =>
  [faces[face]!.outer, ...faces[face]!.holes].flatMap(loop => loops[loop]!.coedges.map(({ edge }) => edge))

/**
 * Placement of a thread on the wall of a hole or of a boss. Nothing when the open end that it starts
 * from is not known: a short thread in a hole that is open at both ends may start from either, `into` the
 * body in one of two directions.
 */
function placement(brep: NurbsBrep, walls: readonly number[], lengthMm: number | undefined, into?: Point) {
  const { origin, axis } = cylinderAxis(brep.faces[walls[0]!]!.surface)
  const heightOf = (vertex: number) => dot(sub(brep.vertices[vertex]!.point, origin), axis)
  const edges = [...new Set(walls.flatMap(face => edgesOf(brep, face)))]
  const heights = edges.flatMap(edge => brep.edges[edge]!.vertices.map(heightOf))
  const low = Math.min(...heights),
    high = Math.max(...heights),
    slack = 1e-6 * Math.max(1, high - low)
  if (!(high - low > slack)) return
  const { at, normal } = outward(brep, walls[0]!)
  const radial = sub(at, along(origin, axis, dot(sub(at, origin), axis)))
  const external = dot(normal, radial) > 0
  // An end is open when the material of the next face looks away from the wall.
  const open = [low, high].map((height, end) => {
    const rim = edges.filter(edge => brep.edges[edge]!.vertices.every(v => Math.abs(heightOf(v) - height) <= slack))
    const next = brep.faces.flatMap((_, face) =>
      !walls.includes(face) && edgesOf(brep, face).some(edge => rim.includes(edge)) ? [face] : [],
    )
    return next.length > 0 && next.every(face => dot(outward(brep, face).normal, axis) * (end ? 1 : -1) > 0)
  })
  const whole = lengthMm === undefined || lengthMm >= high - low - slack
  if (!open[0] && !open[1]) return
  const either = open[0] && open[1] && !whole
  const up = either && into ? dot(into, axis) > 0 : open[0]
  const start = up ? low : high
  return {
    either: Boolean(either && !into),
    external,
    through: Boolean(open[0] && open[1] && whole),
    originMm: along(origin, axis, start),
    direction: (up ? axis : axis.map(x => -x)) as Point,
    spanMm: [0, whole ? high - low : lengthMm!] as [number, number],
  }
}

const METRIC = /^M(\d+(?:\.\d+)?)\s*[×xX*]\s*(?:Ph\s*\d+(?:\.\d+)?\s*P\s*)?(\d+(?:\.\d+)?)(?=$|[\s-])/

export interface ImportedDrawingThread extends Pick<
  HoleThreadReport,
  'designation' | 'minorDiameterMm' | 'originMm' | 'direction' | 'spanMm'
> {
  diameterMm: number
  through: boolean
  external: boolean
}
/** Which way a short thread goes into a wall that is open at both ends. The file does not say it. */
export interface ThreadStart {
  designation: string
  lengthMm?: number
  into: [number, number, number]
}
const starts = ({ designation, lengthMm, into }: ThreadStart, thread: ImportedThread, direction: Point) =>
  designation === thread.designation && lengthMm === thread.lengthMm && Math.abs(dot(into, direction)) > 1 - 1e-6

function* metricThreads(body: Pick<DirectBody, 'brep' | 'importedThreads'>, chosen: readonly ThreadStart[]) {
  for (const { thread, faces } of liveImportedThreads(body)) {
    const { designation, lengthMm, wallMm } = thread
    const [, nominal, pitch] = (METRIC.exec(designation) ?? []).map(Number)
    let place = nominal && pitch && wallMm ? placement(body.brep!, faces, lengthMm) : undefined
    if (!place) continue
    const minorDiameterMm = nominal! - ((5 * Math.sqrt(3)) / 8) * pitch!
    const matches = place.external
      ? Math.abs(wallMm! - nominal!) <= pitch! / 2
      : wallMm! <= nominal! + 1e-6 && wallMm! >= minorDiameterMm - pitch! / 2
    if (!(minorDiameterMm > 0 && matches)) continue
    const { direction } = place
    const choice = place.either ? chosen.find(start => starts(start, thread, direction)) : undefined
    if (choice) place = placement(body.brep!, faces, lengthMm, choice.into)!
    yield { designation, diameterMm: nominal!, minorDiameterMm, ...place }
  }
}

/** Metric threads that a drawing can mark: the wall is a cylinder that fits the nominal diameter. */
export const importedDrawingThreads = (
  body: Pick<DirectBody, 'brep' | 'importedThreads'>,
  chosen: readonly ThreadStart[] = [],
): ImportedDrawingThread[] =>
  [...metricThreads(body, chosen)].flatMap(({ either, ...thread }) => (either ? [] : [thread]))

/** Threads that need a choice of the end they start from, one for all equal parallel ones. */
export function undecidedThreads(body: Pick<DirectBody, 'brep' | 'importedThreads'>): ThreadStart[] {
  const found: ThreadStart[] = []
  for (const { either, designation, direction, spanMm } of metricThreads(body, [])) {
    const start = { designation, lengthMm: spanMm[1], into: direction }
    if (either && !found.some(known => starts(known, { ...start, faceIds: [] }, direction))) found.push(start)
  }
  return found
}
