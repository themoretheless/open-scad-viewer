import { expect, it } from 'vitest'
import { parseOpenSCAD } from '../src/language/openscadParser'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { buildOwnNurbs } from '../src/language/rushGraphNurbsKernel'
import { analyzeNurbsBrep, inspectNurbsBrep, type NurbsBrep } from '../src/kernel/geometry/brep'

const rectangle = (name: string, x: number, y: number, centre: number) => {
  const corners = [
    [-x, -y],
    [x, -y],
    [x, y],
    [-x, y],
    [-x, -y],
  ].map(([a, b]) => `[${a! + centre}mm,${b}mm]`)
  return `${name}=nurbs_curve(1,[0,0,0.25,0.5,0.75,1,1],[${corners.join(',')}],[1,1,1,1,1])`
}
const source = (sections: string, heights = '[0mm,20mm]') =>
  [
    '// @rush/1',
    rectangle('base', 10, 6, 0),
    rectangle('left', 3, 3, -9),
    rectangle('right', 3, 3, 9),
    ...(sections.includes('bore') ? [rectangle('bore', 1, 1, 0)] : []),
    `body=brep_profile_loft(sections:${sections},heights:${heights})`,
    'show body.brep_tessellate(4)',
  ].join('\n')

it('joins one outline to two in Rush text and in the viewer', async () => {
  const text = source('[[[base]],[[left],[right]]]')
  const compiled = compileRushFrontend(text)
  expect(compiled.execution_target).toBe('own-nurbs')
  const node = compiled.document.nodes.find(n => n.op === 'brep_profile_loft')!
  expect(node).toMatchObject({ heights: [0, 20] })
  const { kind, ...model } = buildOwnNurbs(compiled.document, { action: 'build' }).report.definitions[node.id]
  expect(kind).toBe('brep')
  const brep = model as NurbsBrep
  expect(inspectNurbsBrep(brep).topologyValid).toBe(true)
  expect(brep.bodies).toHaveLength(1)
  // The section areas integrated by Simpson's rule up to the height where the legs part and from there on.
  expect(analyzeNurbsBrep(brep).signedVolumeMm3).toBeCloseTo(3616.25, 6)
  const scene = await parseOpenSCAD(text)
  expect(scene.meshes).toHaveLength(1)
  expect(scene.volume).toBeCloseTo(3616.25, 0)
})

it('explains sections that cannot be joined', async () => {
  await expect(parseOpenSCAD(source('[[[base],[bore]],[[left],[right]]]'))).rejects.toThrow(/no hole to lead to/)
  await expect(parseOpenSCAD(source('[[[base]],[[left],[right]]]', '[0mm,10mm,20mm]'))).rejects.toThrow(/one height/)
  await expect(parseOpenSCAD(source('[[[base]],[[left],[right]]]', '[0mm,0mm]'))).rejects.toThrow()
})
