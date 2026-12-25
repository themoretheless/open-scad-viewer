import type { CertifiedInterval } from '../kernel/geometry/brep'

/** Rounds a positive number up to two significant digits. */
function roundUp(value: number): string {
  const [digits, power] = value.toExponential(1).split('e')
  const text = `${digits}e${power}`
  if (Number(text) >= value) return Number(text).toString()
  const next = Number(`${(Number(digits) + 0.1).toFixed(1)}e${power}`)
  return next.toString()
}

/** "value ± error" whose printed digits still enclose the whole interval. */
export function formatEnclosure({ lower, upper }: CertifiedInterval): string {
  const half = (upper - lower) / 2
  const decimals = half > 0 ? Math.min(9, Math.max(0, 1 - Math.floor(Math.log10(half)))) : 9
  const text = (lower + half).toFixed(decimals)
  const error = Math.max(upper - Number(text), Number(text) - lower)
  return error > 0 ? `${text} ± ${roundUp(error)}` : text
}
