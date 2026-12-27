/** A document keeps finite coordinates within a kilometre of its origin. */
export const isCoordinate = (value: unknown): value is number =>
  typeof value === 'number' && Number.isFinite(value) && Math.abs(value) <= 1e6
export const isPoint = (p: unknown, size: 2 | 3) => Array.isArray(p) && p.length === size && p.every(isCoordinate)
