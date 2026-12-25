import 'fake-indexeddb/auto'
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { emptyDirectDocument } from '../src/app/directModeling'
import { condenseStepNotes, importStepForWorkbench, inspectStepRoute } from '../src/kernel/cadStepRouting'
import { prepareSolidStepImport } from '../src/kernel/solidStepExchange'
import { splineFamily } from '../src/language/stepSplineFamily'

const read = (path: string) => readFileSync(path, 'utf8')
const M6 = read('crates/cad-step/tests/fixtures/m6-sections-guides-ap214.step')
const PDI = read('crates/cad-step/tests/fixtures/caxif-pdi-0-e5-ap242.stp')
const NIST_AP203 = read('crates/cad-step/tests/fixtures/nist-ftc-11-ap203.stp')
const NIST_AP242 = read('crates/cad-step/tests/fixtures/nist-ctc-01-ap242-e1.stp')

const header = (schema: string) => `ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('test'),'2;1');
FILE_NAME('t.step','',(''),(''),'','','');
FILE_SCHEMA(('${schema}'));
ENDSEC;
DATA;
`
const tessellated = `${header('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF')}#1=CARTESIAN_POINT_LIST_3D('',((0.,0.,0.),(1.,0.,0.),(0.,1.,0.)));
#2=TRIANGULATED_FACE_SET('',#1,3,$,.F.,((1,2,3)),$);
#3=TESSELLATED_SHAPE_REPRESENTATION('',(#2),$);
ENDSEC;
END-ISO-10303-21;`
const annotations = `${header('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF')}#1=ANNOTATION_PLACEHOLDER_OCCURRENCE_WITH_LEADER_LINE('',#2,$);
#2=DRAUGHTING_CALLOUT('',#3);
#3=CARTESIAN_POINT('',(0.,0.,0.));
ENDSEC;
END-ISO-10303-21;`

describe('T01.6 STEP representations and import limits', () => {
  it('routes the M6 AP214 wireframe as curves, never as an exact root', () => {
    expect(inspectStepRoute(M6)).toBe('wireframe-curves')
    expect(splineFamily(M6)).toBe('curves')
    expect(() => importStepForWorkbench(M6)).toThrow(/wireframe and surface spline sets.*no exact body/i)
  })

  it('keeps the tessellated example a mesh route without exact body operations', () => {
    expect(inspectStepRoute(tessellated)).toBe('tessellated-shape')
    const routed = importStepForWorkbench(tessellated)
    expect(routed.report.route).toBe('tessellated-shape')
    expect(routed.report.retained).toBe(false)
    expect(routed.report.representations).toMatchObject({ mesh: true, exact: false })
    expect(routed.bodies.length).toBeGreaterThan(0)
    expect(routed.bodies.every(body => body.brep === undefined)).toBe(true)
    expect(routed.retainedModel).toBeUndefined()
  })

  it('classifies NIST and CAx-IF originals on their exact retained routes', () => {
    expect(inspectStepRoute(NIST_AP203)).toBe('retained-ap203-brep')
    expect(inspectStepRoute(NIST_AP242)).toBe('retained-ap242-brep')
    expect(inspectStepRoute(PDI)).toBe('retained-ap242-brep')
  })

  it('opens the NIST AP242 original as an exact body with every face', () => {
    const { bodies, report } = importStepForWorkbench(NIST_AP242)
    expect(report.route).toBe('retained-ap242-brep')
    expect(bodies).toHaveLength(1)
    expect(bodies[0]!.brep!.faces).toHaveLength(117)
  })

  it('does not take the centre lines beside a body for a set of curves', async () => {
    expect(NIST_AP242).toMatch(/GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION/)
    expect(splineFamily(NIST_AP242)).toBeNull()
    const { document } = await prepareSolidStepImport(NIST_AP242, emptyDirectDocument())
    expect(document.bodies.map(body => body.brep!.faces.length)).toEqual([117])
    expect(document.curves ?? []).toEqual([])
  })

  it('finds a solid listed in a plain shape representation', () => {
    const plain = NIST_AP242.replaceAll('ADVANCED_BREP_SHAPE_REPRESENTATION', 'SHAPE_REPRESENTATION')
    expect(inspectStepRoute(plain)).toBe('retained-ap242-brep')
  })

  it('counts notes that differ only in the entity once there are many', () => {
    const notes = Array.from({ length: 300 }, (_, i) => `Unread curve #${i + 1}: outside the subset`)
    expect(condenseStepNotes(notes.slice(0, 5))).toEqual(notes.slice(0, 5))
    expect(condenseStepNotes([...notes, 'presentation_style'])).toEqual([
      'Unread curve #1: outside the subset (300 entities)',
      'presentation_style',
    ])
  })

  it('separates annotation-only input and refuses to fabricate an exact body', () => {
    expect(inspectStepRoute(annotations)).toBe('annotations')
    expect(() => importStepForWorkbench(annotations)).toThrow(/only presentation annotations.*no exact body/i)
  })
})
