import type { DirectFeatureHistory as History, BoreHistory, RidgeHistory } from '../../../app/directFeatureHistory'
import { callGeometryRust } from '../kernel'
import type { NurbsBrep } from './core'
import type { BorePlan, FinishedBoreReport } from './boreFinish'
import type { RidgeFillet, RidgeReport } from './ridgeCorner'

export type FeatureCommand =
  | { action: 'create'; kind: 'ridge'; stock: RidgeHistory['stock']; plan: RidgeFillet }
  | { action: 'create'; kind: 'bore'; stock: BoreHistory['stock']; plan: BorePlan }
  | ({ document: History; current?: NurbsBrep } & (
      | { action: 'replay' | 'verify' | 'undo' | 'redo' }
      | { action: 'checkout'; cursor: number }
      | { action: 'revise'; plan: RidgeFillet | BorePlan }
      | { action: 'place'; matrix: number[][] }
    ))

export type FeatureState = {
  model: NurbsBrep
  checkedRevisions: number
  reportFrame: 'local'
} & ({ document: RidgeHistory; report: RidgeReport } | { document: BoreHistory; report: FinishedBoreReport })

/** Rebuild from the original stock. Only the resulting B-rep is placed in world coordinates. */
export function featureHistory(command: FeatureCommand): FeatureState {
  return callGeometryRust('brep_feature_history', command)
}
