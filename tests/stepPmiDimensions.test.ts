import { describe, expect, it } from 'vitest'
import type { StepPmiModel } from '../src/kernel/cadStepPmi'
import { validPmiResult } from '../src/kernel/mainSolidProtocol/results/stepPmi'

const face = (n: number) => 'f:' + String(n).padStart(32, '0')

function reply(change: (pmi: StepPmiModel) => void = () => {}) {
  const pmi: StepPmiModel = {
    schema: 'open-scad-viewer.step-pmi.v1',
    capability: 'step-ap242-semantic-pmi/1',
    tolerances: [
      {
        entity: 60,
        name: 'position',
        description: '',
        kind: 'POSITION_TOLERANCE',
        magnitude: 0.1,
        modifiers: [],
        shapeAspect: 20,
        faceId: face(1),
        faceIds: [face(1), face(2)],
        datumReferences: [
          {
            precedence: 'primary',
            modifiers: [],
            datums: [{ entity: 30, featureEntity: 30, label: 'K', faceId: null, faceIds: [], modifiers: [] }],
          },
        ],
      },
    ],
    datumFeatures: [],
    dimensions: [
      {
        entity: 70,
        name: 'diameter',
        unit: 'mm',
        nominal: 12,
        lower: 11.95,
        upper: 12.05,
        fit: null,
        notes: [],
        faceIds: [face(1), face(2)],
        toFaceIds: null,
      },
    ],
    shapeAspects: [],
    shapeAspectRelationships: [],
    shapeAspectToFace: {},
    diagnostics: [{ kind: 'Skipped', entity: 61, message: 'Compound tolerance' }],
    presentationPolylines: [],
  }
  change(pmi)
  return {
    text: null,
    report: {
      schema: 'step-bound-pmi/1',
      graphIdentity: 'a'.repeat(64),
      status: 'semantic',
      units: 'mm',
      faceIds: [face(1), face(2)],
      pmi,
      error: null,
      permitsTopologyChange: false,
    },
  }
}
const accepted = (change?: (pmi: StepPmiModel) => void) => validPmiResult({ action: 'read', text: '' }, reply(change))

describe('annotations of a foreign STEP file', () => {
  it('accepts a requirement of several faces, a datum without a face and dimensions', () => {
    expect(accepted()).toBe(true)
    expect(accepted(pmi => (pmi.tolerances = []))).toBe(true)
  })

  it('refuses faces that the body has not and broken limits', () => {
    expect(accepted(pmi => pmi.tolerances[0]!.faceIds!.push(face(3)))).toBe(false)
    expect(accepted(pmi => pmi.tolerances[0]!.faceIds!.reverse())).toBe(false)
    expect(accepted(pmi => pmi.dimensions![0]!.faceIds.push(face(3)))).toBe(false)
    expect(accepted(pmi => (pmi.dimensions![0]!.upper = null))).toBe(false)
    expect(accepted(pmi => (pmi.dimensions![0]!.nominal = NaN))).toBe(false)
    expect(accepted(pmi => (pmi.dimensions![0]!.nominal = null))).toBe(true)
  })
})
