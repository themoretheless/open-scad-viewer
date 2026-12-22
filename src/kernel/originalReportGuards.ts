import type { ParameterBox3 } from './surfaceIsoTargetProtocol'

/** Structural guards shared by the original-surface evidence reports. */
export const integer = (x: unknown, lo: number, hi: number): x is number =>
  typeof x === 'number' && Number.isInteger(x) && x >= lo && x <= hi

export const interval = (x: unknown): x is [number, number] =>
  Array.isArray(x) &&
  x.length === 2 &&
  [x[0], x[1]].every(v => typeof v === 'number' && Number.isFinite(v)) &&
  x[0] <= x[1]

export const box = (x: unknown): x is ParameterBox3 =>
  Array.isArray(x) && x.length === 3 && [0, 1, 2].every(i => interval(x[i]))

/** Why an exact predicate stopped without a decision. */
export const UNDECIDED_REASONS: readonly string[] = [
  'PrecisionExhausted',
  'ResourceLimit',
  'Cancelled',
  'DeadlineExceeded',
  'MissingProof',
]
