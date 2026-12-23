import type { DirectBody } from './directModeling'

function hasHistory(b: DirectBody) {
  return Boolean(b.exactFullRound || b.directJournal || b.featureHistory)
}

/** A command that replaces geometry outside the history cannot carry
 * the old recipe into the new body. */
export function expectIndependentGeometry(body: DirectBody) {
  if (hasHistory(body)) throw Error('Edit the retained feature or use an independent copy before changing this body.')
}
