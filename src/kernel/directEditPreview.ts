import {
  type DirectDocument,
  type DirectTransition,
  type DirectReport,
  type DirectState,
  type DirectStock,
  directHistory,
  editBrepDirect,
} from './geometry/brep/directEdit'
import type { BrepMesh, NurbsBrep } from './geometry/brep/core'
import { solidFeatureDisplay, type SurfaceBodyWire } from './surfaceBodyPreview'
import { assertBrepMeshBounds } from './brepMeshBounds'
import { isDirectJournal, priorEditKey } from '../app/directJournal'

export type EditCommand =
  | DirectTransition
  | { action: 'recognize' }
  | { action: 'estimate'; holes: boolean; pockets: boolean; fillets: boolean }
export type DirectEditRequest =
  | { action: 'create'; stock: DirectStock }
  | { action: 'open'; journal: DirectDocument }
  | { action: 'edit'; id: string; model: NurbsBrep; journal?: DirectDocument; command: EditCommand }

export interface DirectEditPreview extends DirectState {
  targetId: string | null
  prior: string | null
  analysis: DirectReport | null
  mesh: BrepMesh
  lines: SurfaceBodyWire
}

function stateFor(req: DirectEditRequest): [DirectState, DirectReport | null] {
  if (req.action === 'create') return [directHistory({ action: 'create', model: req.stock }), null]
  if (req.journal !== undefined && !isDirectJournal(req.journal))
    throw Object.assign(Error('Invalid journal.'), { code: 'BREP_DIRECT_HISTORY_INVALID' })
  if (req.action === 'open') return [directHistory({ action: 'replay', document: req.journal }), null]
  if (req.action !== 'edit' || !req.id || !req.model) throw Error('Missing edit target.')
  const { model, command } = req
  const initial = req.journal ? null : directHistory({ action: 'create', model })
  const document = req.journal ?? initial!.document
  if (command.action === 'recognize' || command.action === 'estimate') {
    const state = initial ?? directHistory({ action: 'replay', current: model, document })
    const { report } = editBrepDirect(
      state.model,
      command.action === 'recognize'
        ? { kind: 'recognize' }
        : { kind: 'defeature', holes: command.holes, pockets: command.pockets, fillets: command.fillets, dryRun: true },
    )
    return [state, report]
  }
  if (command.action === 'replay' && initial) return [initial, null]
  return [directHistory({ ...command, current: model, document }), null]
}

export function directEditPreview(request: DirectEditRequest): DirectEditPreview {
  const [state, analysis] = stateFor(request)
  const targetId = request.action === 'edit' ? request.id : null
  const prior = request.action === 'edit' ? priorEditKey(request.model, request.journal) : null
  const { model } = state
  if (model.bodies.length !== 1 || model.shells.some(s => !s.closed)) throw Error('Expected one closed solid.')
  // Four chords in a quarter are too coarse for the narrow step at the end of an external thread.
  const threaded = state.steps.some(step => step.edit.kind === 'boss-thread' && step.edit.form !== 'designation')
  const { mesh, lines } = solidFeatureDisplay(model, model.faces.length > 128 ? (threaded ? 8 : 4) : 12)
  assertBrepMeshBounds(model, mesh.positions)
  return { ...state, targetId, prior, analysis, mesh, lines }
}
