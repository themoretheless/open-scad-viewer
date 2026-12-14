import { beforeAll, expect, it } from 'vitest'
import { parseOpenSCAD } from '../src/language/openscadParser'
import { buildOwnNurbs } from '../src/language/rushGraphNurbsKernel'
import { compileRushGraphNurbs } from '../src/language/rushGraphNurbs'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { warmLanguageKernel } from '../src/language/languages/kernel'

beforeAll(async () => {
  await Promise.all([warmLanguageKernel(), warmGeometryKernel()])
})

const panel = 'base = line_curve(start:[0mm,0mm,2mm],end:[3mm,0mm,2mm])\npanel = base.surface_extrude([0mm,3mm,0mm])'
const box = 'stock = brep_box([0mm,0mm,0mm],[10mm,8mm,6mm])'
const command = (source: string) => parseOpenSCAD('// @rush/1\n' + source)
it.each([
  [
    'rounded through bore',
    'sleeve = brep_tube(12mm,5mm,10mm)',
    'sleeve.brep_finish_bore(5mm,"round",[0.5mm],"chamfer",[1mm,2mm],[8mm,11mm,1mm,9mm])',
  ],
  [
    'asymmetric corner',
    '',
    'brep_ridge_corner([0mm,0mm,18mm],[[-12mm,-12mm,6mm],[12mm,-12mm,6mm],[12mm,12mm,6mm],[-12mm,12mm,6mm]],0mm,[7mm,1mm,8mm,0.75mm],[3mm,8mm],trim_to_walls:true)',
  ],
  ['column', panel, 'panel.brep_graph_column(-2mm)'],
  ['common', panel, 'panel.brep_graph_column(-2mm).brep_intersection(panel.brep_graph_column(0mm))'],
  [
    'overlapping footprints',
    panel +
      '\nclipLine = line_curve(start:[1mm,1mm,4mm],end:[5mm,1mm,4mm])\nclipPanel = clipLine.surface_extrude([0mm,3mm,0mm])',
    'panel.brep_graph_column(-2mm).brep_subtract(clipPanel.brep_graph_column(0mm))',
  ],
  ['shell', box, 'stock.brep_miter_shell([0,2],1mm,"outward",100000)'],
  ['closed shell', box, 'stock.brep_miter_shell([],1mm)'],
  ['normal displacement', panel, 'panel.brep_thicken_surface(-0.5mm,0.001mm,0.0001mm,10000)'],
])(
  'delivers %s through both source compilation and the retained geometry resolver',
  async (_name, start, operation) => {
    const scene = await command(start + '\nshow ' + operation + '.brep_tessellate(4)')
    expect(scene.meshes).toHaveLength(1)
    expect(scene.meshes[0]!.indices.length).toBeGreaterThan(0)
    expect(scene.meshes[0]!.faceIdsAuthoritative).toBe(true)
  },
)
it('rejects invalid work limits and angular lengths before evaluation', async () => {
  for (const op of [
    'stock.brep_miter_shell([0],1mm,"inward",0)',
    'stock.brep_miter_shell([0],1deg)',
    'stock.brep_miter_shell([0],1mm,"sideways")',
  ])
    await expect(command(box + '\nshow ' + op + '.brep_tessellate(4)')).rejects.toThrow()
})
it('resolves signed wall options, parameters and construction proof through rush/nurbs-1', () => {
  const document = {
    language: 'rush/nurbs-1',
    units: 'mm',
    parameters: [{ id: 'wall', value: 1 }],
    nodes: [
      { id: 'stock', op: 'brep_box', min: [0, 0, 0], max: [10, 8, 6] },
      { id: 'shell', op: 'brep_miter_shell', input: 'stock', openings: [0, 2], thickness_mm: { param: 'wall' } },
      { id: 'display', op: 'brep_tessellate', input: 'shell', segments: 4 },
    ],
    root: 'display',
  }
  expect(compileRushGraphNurbs(document).resolved_document.nodes[1]).toMatchObject({
    shell_direction: 'inward',
    max_cells: 100000,
    thickness_mm: 1,
  })
  const result = buildOwnNurbs(document, { action: 'build' })
  expect(result).toMatchObject({
    report: {
      construction: {
        shell: {
          measurement: { operation: 'brep_miter_shell', report: { audit: { ok: true }, namingComplete: true } },
        },
      },
    },
  })
  expect(() =>
    buildOwnNurbs(
      { ...document, nodes: document.nodes.map(n => (n.id === 'shell' ? { ...n, openings: [0, 0] } : n)) },
      { action: 'build' },
    ),
  ).toThrow()
})

it('refines the shared edge chain for a thin sleeve and rejects bad units or impossible work', async () => {
  const display = (size: string) => command('show brep_tube(12mm,11.95mm,10mm).brep_tessellate(4' + size + ')')
  const a = await display('')
  const b = await display(',edge_tolerance_mm:0.002mm')
  expect(b.meshes[0]!.indices.length).toBeGreaterThan(a.meshes[0]!.indices.length)
  for (const bad of [',0mm', ',0.1deg', ',0.00000000001mm']) await expect(display(bad)).rejects.toThrow()
})
