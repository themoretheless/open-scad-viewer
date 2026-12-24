import type { DrawingJournal } from './drawingThreads'
import { buildSurfaceBody, type SurfaceBodyRequest } from './surfaceBodyPreview'
import { inspectSurface, type SurfaceInspection } from './surfaceInspection'
import type { DirectBody, DirectDocument } from '../app/directModeling'
import type { DocumentLengthUnit } from '../app/documentUnits'
import type { ExactFullRoundHistoryDocument } from './exactFullRoundHistory'
import type { NurbsBrep } from './geometry/brep/core'
import type { NurbsSurface } from './nurbsSurface'
import { callGeometryRust } from './geometry/kernel'

export type GraphOperation = 'union' | 'intersection' | 'difference' | 'xor'
export type GraphOperand = NurbsBrep | { roof: NurbsSurface; floorMm: number; toleranceMm?: number }
export interface GraphSnapshot {
  format: 'brep-graph-boolean/1'
  first: NurbsBrep
  second: NurbsBrep
  operation: GraphOperation
  model: NurbsBrep
}
export type GraphRequest =
  | { action: 'capture'; first: GraphOperand; second: GraphOperand; operation: GraphOperation }
  | { action: 'restore'; snapshot: GraphSnapshot }

export interface FullRoundExchange {
  model: NurbsBrep
  supportErrorUpperMm: number
  sourceRepresentation: 'rational-brep'
  representation: 'binary64-brep'
  cursor: number
  permitsTopologyChange: false
}
export type StepExportRequest =
  | { scope: 'splines'; geometry: import('./cadStepSplines').StepSplineSet; units: DocumentLengthUnit }
  | {
      scope: 'body'
      body: Pick<DirectBody, 'brep' | 'exactFullRound'>
      journal?: DrawingJournal
      units?: DocumentLengthUnit | undefined
    }
  | { scope: 'assembly'; document: DirectDocument }

export type RetainedCadJob =
  | { kind: 'directHistory'; request: import('./directEditPreview').DirectEditRequest }
  | { kind: 'retainedFeature'; request: import('./retainedFeature').RetainedFeatureRequest }
  | { kind: 'stepPmi'; request: import('./cadStepPmi').StepPmiRequest }
  | { kind: 'surfaceBody'; request: SurfaceBodyRequest }
  | { kind: 'surfaceAudit'; surface: NurbsSurface; query: SurfaceInspection }
  | { kind: 'graphSnapshot'; request: GraphRequest }
  | { kind: 'fullRoundExchange'; history: ExactFullRoundHistoryDocument }
  | { kind: 'stepExport'; request: StepExportRequest }
  | { kind: 'stepImportSplines'; text: string; family: 'curves' | 'surfaces' }

function operand(input: GraphOperand): GraphOperand {
  if (!('roof' in input)) return input
  return { roof: input.roof, floorMm: input.floorMm, toleranceMm: input.toleranceMm ?? 1e-7 }
}

function graph(request: GraphRequest): GraphSnapshot {
  const { action } = request
  if (action === 'restore')
    return callGeometryRust<{ snapshot: GraphSnapshot }>('brep_graph_snapshot', {
      action,
      snapshot: request.snapshot,
    }).snapshot
  if (action !== 'capture') throw Error('Unknown graph snapshot action')
  return callGeometryRust<{ snapshot: GraphSnapshot }>('brep_graph_snapshot', {
    action,
    first: operand(request.first),
    second: operand(request.second),
    operation: request.operation,
  }).snapshot
}

function exchange(history: ExactFullRoundHistoryDocument): FullRoundExchange {
  return callGeometryRust('brep_full_round', { action: 'exchange', history, maxCells: 100_000 })
}

/** Replay the exact feature for export only. The document and its display cache never become the exchange copy. */
function currentBody(body: Pick<DirectBody, 'brep' | 'exactFullRound'>): NurbsBrep {
  if (body.exactFullRound) {
    if (body.brep) throw Error('Ambiguous STEP source: both Full Round and B-rep geometry are present.')
    return exchange(body.exactFullRound.history).model
  }
  if (!body.brep) throw Error('Current STEP export requires an exact B-rep body. Export this mesh as STL or OBJ.')
  return body.brep
}

async function step(request: StepExportRequest): Promise<{ text: string }> {
  if (request.scope === 'splines') {
    const { exportStepSplines } = await import('./cadStepSplines')
    return { text: exportStepSplines(request.geometry, request.units).text }
  }
  if (request.scope === 'body') {
    const { exportDirectStepV9 } = await import('./cadNurbsStep')
    const { stepThreads } = await import('./stepThreads')
    const brep = currentBody(request.body)
    return { text: exportDirectStepV9(brep, request.units, stepThreads(request.journal, brep)).text }
  }
  if (request.scope !== 'assembly') throw Error('Unknown STEP export scope')
  const { writeStepAssembly } = await import('./writeStepAssembly')
  return { text: await writeStepAssembly(request.document, currentBody) }
}

/** Operates only on an owned snapshot in a warm kernel. */
export function executeRetainedCad(job: RetainedCadJob) {
  switch (job.kind) {
    case 'directHistory':
      return import('./directEditPreview').then(({ directEditPreview }) => directEditPreview(job.request))
    case 'retainedFeature':
      return import('./retainedFeature').then(({ retainedFeaturePreview }) => retainedFeaturePreview(job.request))
    case 'stepPmi':
      return import('./stepPmiDrawing').then(({ runStepPmi }) => runStepPmi(job.request))
    case 'surfaceBody':
      return buildSurfaceBody(job.request, graph)
    case 'surfaceAudit':
      return inspectSurface(job.surface, job.query)
    case 'graphSnapshot':
      return graph(job.request)
    case 'fullRoundExchange':
      return exchange(job.history)
    case 'stepImportSplines':
      return import('./cadStepSplines').then(({ importStepSplines }) => {
        const result = importStepSplines(job.text)
        if (result.geometry.kind !== job.family) throw Error('STEP geometry kind changed during import')
        return result
      })
    case 'stepExport':
      return step(job.request)
  }
}
