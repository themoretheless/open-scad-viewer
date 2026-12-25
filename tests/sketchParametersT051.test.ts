import { describe, expect, it } from 'vitest'
import { dimensionSolverExtras, editSketchDimension } from '../src/app/directDimensions'
import {
  emptyDirectDocument,
  parseDirectDocument,
  serializeDirectDocument,
  type DirectSketch,
} from '../src/app/directModeling'
import {
  addSketchConstraint,
  SketchConstraintConflictError,
  sketchConstraintResidual,
  type SketchConstraint,
} from '../src/app/sketchConstraints'
import {
  applySketchParameterExpressions,
  resolveSketchParameters,
  SketchParameterError,
  type SketchParameter,
} from '../src/app/sketchParameters'

describe('T05.1 sketch parameters, expressions and conflict diagnostics', () => {
  it('drives M1 bore diameter, reference-point position, slot and cm units via variables', () => {
    const baseParams: SketchParameter[] = [
      { name: 'plate_w', kind: 'length', expression: '80mm' },
      { name: 'bore_d', kind: 'length', expression: '8mm' },
      { name: 'bore_x', kind: 'length', expression: 'plate_w / 4' },
      { name: 'bore_y', kind: 'length', expression: '25mm' },
    ]
    const boreSketch: DirectSketch = {
      id: 'm1-bore',
      name: 'M1 bore',
      closed: true,
      points: [],
      analytic: { kind: 'circle', center: [20, 25], radius: 4, start: 0, sweep: 360 },
      dimensions: [{ kind: 'diameter', expression: 'bore_d' }],
      slot: { a: [20, 25], b: [40, 25], width: 8 },
    }
    const first = applySketchParameterExpressions(boreSketch, baseParams, {
      centerExpressions: ['bore_x', 'bore_y'],
      slotExpressions: { width: 'bore_d', length: 'bore_x' },
    })
    expect(first.sketch.analytic!.radius).toBeCloseTo(4, 9)
    expect(first.sketch.analytic!.center).toEqual([20, 25])
    expect(first.sketch.slot!.width).toBeCloseTo(8, 9)
    expect(
      Math.hypot(first.sketch.slot!.b[0] - first.sketch.slot!.a[0], first.sketch.slot!.b[1] - first.sketch.slot!.a[1]),
    ).toBeCloseTo(20, 9)

    // Update two variables: bore_d 8 -> 10 mm and plate_w 80 -> 100 mm (bore_x 20 -> 25 mm).
    const updatedParams: SketchParameter[] = [
      { name: 'plate_w', kind: 'length', expression: '100mm' },
      { name: 'bore_d', kind: 'length', expression: '10mm' },
      { name: 'bore_x', kind: 'length', expression: 'plate_w / 4' },
      { name: 'bore_y', kind: 'length', expression: '25mm' },
    ]
    const updated = applySketchParameterExpressions(first.sketch, updatedParams, {
      centerExpressions: ['bore_x', 'bore_y'],
      slotExpressions: { width: 'bore_d', length: 'bore_x' },
    })
    expect(updated.sketch.analytic!.radius).toBeCloseTo(5, 9)
    expect(updated.sketch.analytic!.center).toEqual([25, 25])
    expect(updated.sketch.slot!.width).toBeCloseTo(10, 9)
    expect(
      Math.hypot(
        updated.sketch.slot!.b[0] - updated.sketch.slot!.a[0],
        updated.sketch.slot!.b[1] - updated.sketch.slot!.a[1],
      ),
    ).toBeCloseTo(25, 9)
    for (const [x, y] of updated.sketch.points) {
      expect(Math.hypot(x - 25, y - 25)).toBeCloseTo(5, 6)
    }

    // Constrained polyline sketch driven by horizontal offset (bore_x) and bore length (bore_d).
    const poly: DirectSketch = {
      id: 'm1-ref',
      name: 'M1 offset ref',
      closed: false,
      points: [
        [0, 0],
        [20, 0],
        [20, 8],
        [0, 8],
      ],
      constraints: [
        { kind: 'horizontal', a: 0, b: 1 },
        { kind: 'vertical', a: 1, b: 2 },
      ],
      dimensions: [
        { kind: 'horizontal', a: 0, b: 1, expression: 'bore_x' },
        { kind: 'length', a: 1, b: 2, expression: 'bore_d' },
      ],
    }
    const drivenPoly = applySketchParameterExpressions(poly, updatedParams)
    expect(drivenPoly.sketch.points[1]![0] - drivenPoly.sketch.points[0]![0]).toBeCloseTo(25, 5)
    expect(
      Math.hypot(
        drivenPoly.sketch.points[2]![0] - drivenPoly.sketch.points[1]![0],
        drivenPoly.sketch.points[2]![1] - drivenPoly.sketch.points[1]![1],
      ),
    ).toBeCloseTo(10, 5)
    for (const c of drivenPoly.sketch.constraints!) {
      expect(sketchConstraintResidual(drivenPoly.sketch.points, c)).toBeLessThanOrEqual(1e-5)
    }

    // Default unit cm: bare '1' resolves to 10 mm.
    const cmResolved = resolveSketchParameters([{ name: 'bore_d', kind: 'length', expression: '1' }], 'cm')
    expect(cmResolved.get('bore_d')!.value).toBeCloseTo(10, 9)
  })

  it('diagnoses cyclic parameter references with exact element names', () => {
    try {
      resolveSketchParameters([
        { name: 'a', kind: 'length', expression: 'b + 2mm' },
        { name: 'b', kind: 'length', expression: 'a * 2' },
      ])
      expect.unreachable('Expected cyclic parameter error')
    } catch (error) {
      expect(error).toBeInstanceOf(SketchParameterError)
      const err = error as SketchParameterError
      expect(err.code).toBe('SKETCH_PARAM_CYCLE')
      expect(err.elements).toContain('a')
      expect(err.elements).toContain('b')
    }
  })

  it('diagnoses incompatible inline and cross-variable units naming offending elements', () => {
    try {
      resolveSketchParameters([{ name: 'bad_len', kind: 'length', expression: '10mm + 45deg' }])
      expect.unreachable('Expected unit mismatch error')
    } catch (error) {
      expect(error).toBeInstanceOf(SketchParameterError)
      const err = error as SketchParameterError
      expect(err.code).toBe('SKETCH_PARAM_UNIT_MISMATCH')
      expect(err.elements).toContain('bad_len')
    }

    const boreSketch: DirectSketch = {
      id: 'm1-bore',
      name: 'M1 bore',
      closed: true,
      points: [],
      analytic: { kind: 'circle', center: [20, 25], radius: 4, start: 0, sweep: 360 },
      dimensions: [{ kind: 'diameter', expression: 'bore_d + tilt' }],
    }
    try {
      applySketchParameterExpressions(boreSketch, [
        { name: 'bore_d', kind: 'length', expression: '8mm' },
        { name: 'tilt', kind: 'angle', expression: '30deg' },
      ])
      expect.unreachable('Expected cross-variable unit mismatch error')
    } catch (error) {
      expect(error).toBeInstanceOf(SketchParameterError)
      const err = error as SketchParameterError
      expect(err.code).toBe('SKETCH_PARAM_UNIT_MISMATCH')
      expect(err.elements).toContain('m1-bore:dimension-0')
      expect(err.elements).toContain('tilt')
    }
  })

  it('names specific conflicting constraint and dimension elements', () => {
    const quad: DirectSketch = {
      id: 'q',
      name: 'Quad',
      closed: true,
      points: [
        [0, 0],
        [10, 0],
        [10, 6],
        [0, 6],
      ],
    }
    const withH = addSketchConstraint(quad, { kind: 'horizontal', a: 0, b: 1 })
    try {
      addSketchConstraint(withH, { kind: 'vertical', a: 0, b: 1 })
      expect.unreachable('Expected conflict error')
    } catch (error) {
      expect(error).toBeInstanceOf(SketchConstraintConflictError)
      const err = error as SketchConstraintConflictError
      expect(err.elements.some(el => el === 'constraint-0' || el === 'constraint-1')).toBe(true)
    }

    const constrained: DirectSketch = {
      ...quad,
      constraints: [
        { kind: 'horizontal', a: 0, b: 1 },
        { kind: 'vertical', a: 1, b: 2 },
        { kind: 'equal_length', a: 0, b: 1, c: 1, d: 2 },
      ] as SketchConstraint[],
      dimensions: [
        { kind: 'length', a: 0, b: 1 },
        { kind: 'length', a: 1, b: 2 },
      ],
    }
    try {
      editSketchDimension(constrained, 0, 20)
      expect.unreachable('Expected dimension/constraint conflict error')
    } catch (error) {
      expect(error).toBeInstanceOf(SketchConstraintConflictError)
      const err = error as SketchConstraintConflictError
      expect(err.elements.some(el => el.startsWith('dimension-') || el.startsWith('constraint-'))).toBe(true)
    }
    expect(dimensionSolverExtras(constrained).constraints.length).toBeGreaterThan(0)
  })

  it('solves coupled equal_length dimensions driven by one variable in a single pass', () => {
    const coupled: DirectSketch = {
      id: 'coupled',
      name: 'Coupled',
      closed: true,
      points: [
        [0, 0],
        [10, 0],
        [10, 10],
        [0, 10],
      ],
      constraints: [
        { kind: 'horizontal', a: 0, b: 1 },
        { kind: 'vertical', a: 1, b: 2 },
        { kind: 'equal_length', a: 0, b: 1, c: 1, d: 2 },
      ] as SketchConstraint[],
      dimensions: [
        { kind: 'length', a: 0, b: 1, expression: 'side' },
        { kind: 'length', a: 1, b: 2, expression: 'side' },
      ],
    }
    const updated = applySketchParameterExpressions(coupled, [{ name: 'side', kind: 'length', expression: '15mm' }])
    expect(
      Math.hypot(
        updated.sketch.points[1]![0] - updated.sketch.points[0]![0],
        updated.sketch.points[1]![1] - updated.sketch.points[0]![1],
      ),
    ).toBeCloseTo(15, 5)
    expect(
      Math.hypot(
        updated.sketch.points[2]![0] - updated.sketch.points[1]![0],
        updated.sketch.points[2]![1] - updated.sketch.points[1]![1],
      ),
    ).toBeCloseTo(15, 5)
    for (const c of updated.sketch.constraints!) {
      expect(sketchConstraintResidual(updated.sketch.points, c)).toBeLessThanOrEqual(1e-5)
    }
  })

  it('rejects malformed sketch dimension expressions in parseDirectDocument (I-02)', () => {
    const baseDoc = {
      ...emptyDirectDocument(),
      sketches: [
        {
          id: 's1',
          name: 'S1',
          closed: false,
          points: [
            [0, 0],
            [10, 0],
          ],
          dimensions: [{ kind: 'length' as const, a: 0, b: 1, expression: '10mm' }],
        },
      ],
    }
    const nonString = JSON.parse(serializeDirectDocument(baseDoc))
    nonString.sketches[0].dimensions[0].expression = 42
    expect(() => parseDirectDocument(JSON.stringify(nonString))).toThrow(/expression/i)

    const tooLong = JSON.parse(serializeDirectDocument(baseDoc))
    tooLong.sketches[0].dimensions[0].expression = '1'.repeat(257)
    expect(() => parseDirectDocument(JSON.stringify(tooLong))).toThrow(/expression/i)
  })

  it('performs dimensional analysis on multiplicative, divisive and root expressions (I-08)', () => {
    const base: SketchParameter[] = [
      { name: 'plate_w', kind: 'length', expression: '80mm' },
      { name: 'bore_d', kind: 'length', expression: '8mm' },
    ]
    const expectMismatch = (params: SketchParameter[], expectedElements: string[]) => {
      try {
        resolveSketchParameters(params)
        expect.unreachable(`Expected SKETCH_PARAM_UNIT_MISMATCH for ${params.at(-1)?.name}`)
      } catch (error) {
        expect(error).toBeInstanceOf(SketchParameterError)
        const err = error as SketchParameterError
        expect(err.code).toBe('SKETCH_PARAM_UNIT_MISMATCH')
        for (const el of expectedElements) expect(err.elements).toContain(el)
      }
    }

    expectMismatch([{ name: 'area_as_len', kind: 'length', expression: '10mm * 20mm' }], ['area_as_len'])
    expectMismatch(
      [...base, { name: 'bad_prod', kind: 'length', expression: 'plate_w * bore_d' }],
      ['bad_prod', 'plate_w', 'bore_d'],
    )
    expectMismatch([...base, { name: 'bad_inv', kind: 'length', expression: '2 / plate_w' }], ['bad_inv', 'plate_w'])
    expectMismatch(
      [...base, { name: 'ratio_as_len', kind: 'length', expression: 'plate_w / bore_d' }],
      ['ratio_as_len', 'plate_w', 'bore_d'],
    )

    const ok = resolveSketchParameters([
      ...base,
      { name: 'half_w', kind: 'length', expression: 'plate_w / 2' },
      { name: 'double_w', kind: 'length', expression: '2 * plate_w' },
      { name: 'geom_mean', kind: 'length', expression: 'sqrt(plate_w * bore_d)' },
      { name: 'ratio', kind: 'scalar', expression: 'plate_w / bore_d' },
    ])
    expect(ok.get('half_w')!.value).toBeCloseTo(40, 9)
    expect(ok.get('double_w')!.value).toBeCloseTo(160, 9)
    expect(ok.get('geom_mean')!.value).toBeCloseTo(Math.sqrt(80 * 8), 9)
    expect(ok.get('ratio')!.value).toBeCloseTo(10, 9)
  })
})
