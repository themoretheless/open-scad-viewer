import {
  evaluateSafeMathExpression,
  parseCadQuantity,
  type QuantityKind,
  type QuantityResult,
} from '../kernel/cadQuantity'
import { evaluateUnitExpression, fromMillimetres, toMillimetres, type DocumentLengthUnit } from './documentUnits'

type Field = {
  kind: QuantityKind
  unit?: DocumentLengthUnit
  variables?: Readonly<Record<string, number>> | undefined
  min?: number | undefined
  max?: number | undefined
}

const explicit = /(?:\d|[.,])\s*(?:mm|cm|in|m)(?![a-z_0-9])/i
const literal = /^[+-]?(?:\d+(?:[.,]\d*)?|[.,]\d+)(?:e[+-]?\d+)?\s*(?:mm|cm|in|m)$/i

/** Length fields exchange millimetres with the kernel, including named
 * variables and range limits. Only their display and bare input use the
 * document unit. Parenthesized expressions may carry a trailing unit. */
export function parseDocumentQuantity(text: string, field: Field): QuantityResult {
  const { kind, unit = 'mm', min, max, variables } = field
  const input = text.trim()
  const scale = kind === 'length' && unit !== 'mm'
  if (scale && explicit.test(input) && !literal.test(input)) {
    const terms = evaluateUnitExpression(input, evaluateSafeMathExpression, {
      kind,
      defaultUnit: unit,
      min,
      max,
      variables,
    })
    if (terms.valid || terms.reason !== 'number') return terms
  }
  const raw = parseCadQuantity(input, kind)
  if (raw.valid) {
    const value = scale && !/(mm|cm|in|m)$/i.test(input) ? toMillimetres(raw.value, unit) : raw.value
    if (!Number.isFinite(value)) return { valid: false, reason: 'number' }
    if ((min !== undefined && value < min) || (max !== undefined && value > max))
      return { valid: false, reason: 'range' }
    return { valid: true, value }
  }
  const mixed = evaluateUnitExpression(input, evaluateSafeMathExpression, {
    kind,
    defaultUnit: scale ? unit : undefined,
    min,
    max,
    variables,
  })
  return mixed.valid || mixed.reason !== 'number' ? mixed : raw
}

export function displayQuantity(value: number, kind: QuantityKind, unit: DocumentLengthUnit = 'mm'): string {
  if (kind !== 'length' || unit === 'mm') return String(value)
  return String(Number(fromMillimetres(value, unit).toPrecision(15)))
}

export function lengthUnitText(unit: DocumentLengthUnit = 'mm', ru = false): string {
  return ru ? ({ mm: 'мм', cm: 'см', m: 'м', in: 'дюйм' } as const)[unit] : unit
}

export function dimensionLabel(text: string, unit: DocumentLengthUnit = 'mm'): string {
  if (unit === 'mm') return text
  return text.replace(
    /(^|[\s,(])(?:mm|мм)(?=$|[\s,.)])/gu,
    part => part.slice(0, -2) + lengthUnitText(unit, part.endsWith('мм')),
  )
}
