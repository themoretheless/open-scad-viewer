import { inspectSolidDisplay } from './solidDiagnostics'
import type { DirectDocument } from '../app/directModeling'
import {
  analyzeNurbsBrep,
  displayImportedBrep,
  tessellateNurbsBrep,
  type BrepMassProperties,
  type NurbsBrep,
} from './geometry/brep'
import { closeNurbsBrepGaps, freeEdgeLines, type BrepGapReport } from './geometry/brep/closeGaps'
import { checkBody, type BodyCheck } from './geometry/brep/checkBody'
import { faceSeams, type FaceSeam } from './geometry/brep/faceSeams'
import { fillNurbsBrepHoles, type BrepFillReport } from './geometry/brep/fillHoles'
import { boundNurbsBrepMass, type BrepMassBounds } from './geometry/brep/massBounds'
import { probeSurface, surfaceMap, type SurfaceMap, type SurfaceProbe } from './geometry/brep/surfaceValues'
import type { SeamLimits } from './surfaceShape'
type Direction = [number, number, number]
export type SolidBrepToolOptions =
  | { id: string; kind: 'mass' }
  | { id: string; kind: 'massBounds' }
  | { id: string; kind: 'mesh'; segments: number }
  | { id: string; kind: 'closeGaps'; maxGapMm: number }
  /** What closing would do, with the edges to show; nothing is changed. */
  | { id: string; kind: 'showGaps'; maxGapMm: number }
  | { id: string; kind: 'fillHoles' }
  | { id: string; kind: 'check' }
  | { id: string; kind: 'seams'; reachMm: number; limits: SeamLimits }
  | { id: string; kind: 'surfaceMap'; direction: Direction; segments: number }
  | { id: string; kind: 'surfaceProbe'; face: number; near: Direction; direction: Direction }
  | { id: string; kind: 'display'; offset: number; normal: number[] }
export type SolidBrepToolResult =
  | { kind: 'display'; id: string; diagnostics: ReturnType<typeof inspectSolidDisplay> }
  | { kind: 'mass'; id: string; mass: BrepMassProperties }
  | { kind: 'massBounds'; id: string; bounds: BrepMassBounds }
  | { kind: 'mesh'; id: string; document: DirectDocument }
  /** The document is absent when nothing could be joined. */
  | { kind: 'closeGaps'; id: string; document: DirectDocument | null; report: BrepGapReport }
  /** Free edges now, and those that closing would leave. */
  | { kind: 'showGaps'; id: string; report: BrepGapReport; free: number[][][]; left: number[][][] }
  | { kind: 'check'; id: string; check: BodyCheck }
  | { kind: 'seams'; id: string; seams: FaceSeam[] }
  | { kind: 'surfaceMap'; id: string; map: SurfaceMap }
  | { kind: 'surfaceProbe'; id: string; probe: SurfaceProbe }
  /** The document is absent when no hole could be filled. */
  | { kind: 'fillHoles'; id: string; document: DirectDocument | null; report: BrepFillReport }
/** Its journal and recipe describe the old shape and go. */
function withRepairedBody(source: DirectDocument, id: string, model: NurbsBrep): DirectDocument {
  const document = structuredClone(source)
  const target = document.bodies.find(b => b.id === id)!
  target.brep = model
  target.mesh = displayImportedBrep(model)
  delete target.directJournal
  delete target.gearRecipe
  return document
}
function independentBrep(source: DirectDocument, id: string): NurbsBrep {
  const body = source.bodies.find(b => b.id === id)!
  if (body.instance || body.livePattern || body.featureHistory)
    throw Error('Make the body independent before repairing it.')
  return body.brep!
}
function gapsClosed(source: DirectDocument, id: string, maxGapMm: number) {
  if (!(maxGapMm > 0 && maxGapMm <= 10)) throw Error('The largest gap must be above 0 and at most 10 mm.')
  return closeNurbsBrepGaps(independentBrep(source, id), maxGapMm)
}
/** Sew an imported body whose faces do not meet. */
function closeBodyGaps(source: DirectDocument, id: string, maxGapMm: number): SolidBrepToolResult {
  const { model, report } = gapsClosed(source, id, maxGapMm)
  return { kind: 'closeGaps', id, document: report.sewnEdges ? withRepairedBody(source, id, model) : null, report }
}
/** The same, looked at first. */
function showBodyGaps(source: DirectDocument, id: string, maxGapMm: number): SolidBrepToolResult {
  const { model, report } = gapsClosed(source, id, maxGapMm)
  return { kind: 'showGaps', id, report, free: freeEdgeLines(independentBrep(source, id)), left: freeEdgeLines(model) }
}
/** Close every hole of an open body with one face, smooth where its neighbours allow it. */
function fillBodyHoles(source: DirectDocument, id: string): SolidBrepToolResult {
  const { model, report } = fillNurbsBrepHoles(independentBrep(source, id), 'best')
  return { kind: 'fillHoles', id, document: report.filled.length ? withRepairedBody(source, id, model) : null, report }
}
export function applySolidBrepTool(source: DirectDocument, p: SolidBrepToolOptions): SolidBrepToolResult {
  const body = source.bodies.find(b => b.id === p.id)
  if (p.kind === 'display') {
    if (!body) throw Error('Select an existing body.')
    return { kind: 'display', id: p.id, diagnostics: inspectSolidDisplay(body.mesh, p.offset, p.normal) }
  }
  if (!body?.brep) throw Error('Select an authored B-rep body.')
  if (p.kind === 'mass') return { kind: 'mass', id: p.id, mass: analyzeNurbsBrep(body.brep) }
  if (p.kind === 'massBounds') return { kind: 'massBounds', id: p.id, bounds: boundNurbsBrepMass(body.brep) }
  if (p.kind === 'closeGaps') return closeBodyGaps(source, p.id, p.maxGapMm)
  if (p.kind === 'showGaps') return showBodyGaps(source, p.id, p.maxGapMm)
  if (p.kind === 'check') return { kind: 'check', id: p.id, check: checkBody(body.brep) }
  if (p.kind === 'seams') return { kind: 'seams', id: p.id, seams: faceSeams(body.brep, p.reachMm, p.limits) }
  if (p.kind === 'surfaceProbe')
    return { kind: 'surfaceProbe', id: p.id, probe: probeSurface(body.brep, p.face, p.near, p.direction) }
  if (p.kind === 'fillHoles') return fillBodyHoles(source, p.id)
  if (!Number.isInteger(p.segments) || p.segments < 1 || p.segments > 32)
    throw Error('B-rep detail must be an integer between 1 and 32.')
  if (p.kind === 'surfaceMap')
    return { kind: 'surfaceMap', id: p.id, map: surfaceMap(body.brep, p.direction, p.segments) }
  const document = structuredClone(source),
    target = document.bodies.find(b => b.id === p.id)!,
    built = tessellateNurbsBrep(body.brep, p.segments)
  target.mesh = { positions: built.positions.slice(), indices: built.indices.slice() }
  return { kind: 'mesh', id: p.id, document }
}
