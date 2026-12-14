import type { DirectBody } from './directModeling'
import { cadCandidateActive } from '../kernel/cadCandidate'

function hasHistory(b: DirectBody) {
  return Boolean(b.exactFullRound || b.directJournal || b.featureHistory)
}

/** A command that replaces geometry outside the history cannot carry
 * the old recipe into the new body. This also protects pinned kernels. */
export function expectIndependentGeometry(body: DirectBody) {
  if (hasHistory(body)) throw Error('Edit the retained feature or use an independent copy before changing this body.')
}

export function requireHistoryPlacement(bodies: readonly DirectBody[]) {
  if (!cadCandidateActive && bodies.some(hasHistory))
    throw Error('Placing editable body histories requires the CAD candidate.')
}
