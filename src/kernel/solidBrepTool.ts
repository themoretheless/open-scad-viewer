import { inspectSolidDisplay } from './solidDiagnostics'
import type { DirectDocument } from '../app/directModeling'
import { analyzeNurbsBrep, displayImportedBrep, tessellateNurbsBrep, type BrepMassProperties } from './geometry/brep'
import { closeNurbsBrepGaps, type BrepGapReport } from './geometry/brep/closeGaps'
import { boundNurbsBrepMass, type BrepMassBounds } from './geometry/brep/massBounds'
export type SolidBrepToolOptions =
  | { id: string; kind: 'mass' }
  | { id: string; kind: 'massBounds' }
  | { id: string; kind: 'mesh'; segments: number }
  | { id: string; kind: 'closeGaps'; maxGapMm: number }
  | { id: string; kind: 'display'; offset: number; normal: number[] }
export type SolidBrepToolResult =
  | { kind: 'display'; id: string; diagnostics: ReturnType<typeof inspectSolidDisplay> }
  | { kind: 'mass'; id: string; mass: BrepMassProperties }
  | { kind: 'massBounds'; id: string; bounds: BrepMassBounds }
  | { kind: 'mesh'; id: string; document: DirectDocument }
  /** The document is absent when nothing could be joined. */
  | { kind: 'closeGaps'; id: string; document: DirectDocument | null; report: BrepGapReport }
/** Sew an imported body whose faces do not meet. Its journal and recipe describe the old shape and go. */
function closeBodyGaps(source: DirectDocument, id: string, maxGapMm: number): SolidBrepToolResult {
  if (!(maxGapMm > 0 && maxGapMm <= 10)) throw Error('The largest gap must be above 0 and at most 10 mm.')
  const body = source.bodies.find(b => b.id === id)!
  if (body.instance || body.livePattern || body.featureHistory)
    throw Error('Make the body independent before closing its gaps.')
  const { model, report } = closeNurbsBrepGaps(body.brep!, maxGapMm)
  if (!report.sewnEdges) return { kind: 'closeGaps', id, document: null, report }
  const document = structuredClone(source)
  const target = document.bodies.find(b => b.id === id)!
  target.brep = model
  target.mesh = displayImportedBrep(model)
  delete target.directJournal
  delete target.gearRecipe
  return { kind: 'closeGaps', id, document, report }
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
  if (!Number.isInteger(p.segments) || p.segments < 1 || p.segments > 32)
    throw Error('B-rep detail must be an integer between 1 and 32.')
  const document = structuredClone(source),
    target = document.bodies.find(b => b.id === p.id)!,
    built = tessellateNurbsBrep(body.brep, p.segments)
  target.mesh = { positions: built.positions.slice(), indices: built.indices.slice() }
  return { kind: 'mesh', id: p.id, document }
}
