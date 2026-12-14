import { describe, expect, it } from 'vitest'
import { parseDocumentQuantity, displayQuantity, dimensionLabel } from '../src/app/documentQuantity'
import { evaluateUnitExpression } from '../src/app/documentUnits'
import { evaluateSafeMathExpression } from '../src/kernel/cadQuantity'

describe('document dimension entry and display', () => {
  const kind = 'length'
  const unit = 'in'
  it.each([
    ['2*3', 152.4],
    ['1+2mm', 27.4],
    ['(2+3)cm', 50],
    ['max(1,2)', 50.8],
    ['min(5, max(2cm,1in))', 25.4],
    ['1,5cm + .5 in', 27.7],
    ['2*pi*r', 2 * Math.PI * 5],
    ['sqrt(4)*1in', 50.8],
    ['1e-3 m', 1],
    ['1e-3', 0.0254],
    ['1 in/2 + 1cm', 22.7],
    ['2^3*1mm', 8],
    ['10mm+1in', 35.4],
    ['-1,5', -38.1],
  ] as const)('applies the display scale once to %s', (text, value) => {
    const result = parseDocumentQuantity(text, { kind, unit, variables: { r: 5 } })
    expect(result.valid).toBe(true)
    if (result.valid) expect(result.value).toBeCloseTo(value, 10)
  })
  it('checks physical bounds, rejects malformed expressions and respects the dimension kind', () => {
    expect(parseDocumentQuantity('2', { kind, unit, max: 50 })).toEqual({ valid: false, reason: 'range' })
    expect(parseDocumentQuantity('0.1cm', { kind, unit, min: 1, max: 1 })).toEqual({ valid: true, value: 1 })
    expect(parseDocumentQuantity('2*3', { kind: 'scalar', unit })).toEqual({ valid: true, value: 6 })
    expect(parseDocumentQuantity('pi / 2 rad', { kind: 'angle', unit })).toEqual({ valid: true, value: 90 })
    for (const text of ['1mm2', '1 rad', '1e309', 'r/0', '__proto__', '2cm + 5°', '(2+4) ft']) {
      expect(parseDocumentQuantity(text, { kind, unit, variables: { r: 5 } }).valid, text).toBe(false)
    }
    expect(evaluateUnitExpression('2', evaluateSafeMathExpression, { defaultUnit: 'constructor' })).toEqual({
      valid: false,
      reason: 'unit',
    })
  })
  it('preserves small dimensions and labels only standalone length units', () => {
    expect(displayQuantity(0.000001, kind, 'm')).toBe('1e-9')
    expect(displayQuantity(7.62, kind, 'in')).toBe('0.3')
    expect(displayQuantity(10, 'angle', unit)).toBe('10')
    expect(dimensionLabel('Поле, мм.', 'in')).toBe('Поле, дюйм.')
    expect(dimensionLabel('Width (mm)', 'm')).toBe('Width (m)')
    expect(dimensionLabel('10/mm, 10 мм⁻¹', unit)).toBe('10/mm, 10 мм⁻¹')
  })
})
