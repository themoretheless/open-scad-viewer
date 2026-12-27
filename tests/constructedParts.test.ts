import { describe, expect, it } from 'vitest'
import { constructedBodies, constructionChanges, type ConstructedBody } from '../src/core/constructedParts'
import type { NativeGeometryArtifact } from '../src/core/nativeGeometry'
import { NativeTopologyFollower, type NativeTopology } from '../src/core/nativeTopology'
import { buildBrepSemanticScene } from '../src/kernel/brepSemanticScene'
import { readNativeTopology } from '../src/kernel/nativeTopologyReader'
import { buildTextNurbsScene } from '../src/language/rushFrontendScene'
import { lowerOpenSCADToSemanticProgram } from '../src/language/semantic/semanticProgramLowerer'

type Nodes = readonly Record<string, unknown>[]

/** The snapshot of the last node of a program. */
async function rush(...nodes: Nodes): Promise<NativeGeometryArtifact> {
  const document = { language: 'rush/nurbs-1', units: 'mm', parameters: [], nodes, root: nodes.at(-1)!.id }
  return (await buildTextNurbsScene(document, 'preview')).meshes[0]!.nativeGeometry!
}

/** The snapshot of the first body of an OpenSCAD program. */
async function openscad(source: string): Promise<NativeGeometryArtifact> {
  const program = lowerOpenSCADToSemanticProgram(`// @language openscad-viewer/brep-1\n${source}`)
  return (await buildBrepSemanticScene(program, { quality: 'preview', segments: 8 })).result.meshes[0]!.nativeGeometry!
}

const moved = (id: string, input: string, [x, y, z]: readonly number[]) => ({
  id,
  op: 'transform',
  input,
  matrix: [
    [1, 0, 0, x],
    [0, 1, 0, y],
    [0, 0, 1, z],
    [0, 0, 0, 1],
  ],
})
const box = (id: string, ...max: number[]) => ({ id, op: 'brep_box', min: [0, 0, 0], max })
const pin = (id: string, radius: number) => ({ id, op: 'brep_cylinder', radius, height: 40 })
const cut = (id: string, ...inputs: string[]) => ({ id, op: 'brep_boolean', inputs, operation: 'difference' })
const construction = (artifact: NativeGeometryArtifact) =>
  (JSON.parse(artifact.geometryJson) as { construction?: ConstructedBody[] }).construction

/** How the parts of the first revision are found in the second, and their numbers there. */
function follow(before: NativeGeometryArtifact, after: NativeGeometryArtifact) {
  const [from, to] = [readNativeTopology(before)!, readNativeTopology(after)!]
  const follower = new NativeTopologyFollower(from, to)
  const find = (part: 'face' | 'edge', names: (topology: NativeTopology) => readonly string[]) =>
    names(from).map((_, index) => {
      const transfer = follower[part](index)
      return 'id' in transfer ? names(to).indexOf(transfer.id) : transfer.status
    })
  return {
    from,
    faces: find('face', topology => topology.faces),
    edges: find('edge', topology => topology.edges.names),
  }
}

describe('parts of a body whose size changes', () => {
  it.each([
    ['a box', box('part', 20, 30, 10), box('part', 20, 45, 10)],
    ['a cylinder', pin('part', 5), pin('part', 8)],
    ['a tube', { ...pin('part', 5), op: 'brep_tube', radius: undefined, outer_radius: 9, inner_radius: 4 }, null],
  ])('are found by their place in the step that builds %s', async (_name, first, second) => {
    const clean = (node: object) => JSON.parse(JSON.stringify(node)) as Record<string, unknown>
    const before = await rush(clean(first))
    const after = await rush(clean(second ?? { ...first, inner_radius: 6 }))
    const { from, faces, edges } = follow(before, after)
    expect(faces).toEqual(from.faces.map((_, index) => index))
    expect(edges).toEqual(from.edges.names.map((_, index) => index))
    // The body itself needs no list: all its parts are the parts of the step.
    expect(construction(before)).toEqual([
      { step: expect.stringMatching(/^part\n/), structure: expect.stringMatching(/^[0-9a-f]{16}$/) },
    ])
  })

  it('are found in a body made of several steps', async () => {
    const plate = (width: number, radius: number) =>
      rush(
        box('plate', width, 30, 10),
        pin('rod', radius),
        moved('placed', 'rod', [12, 12, -5]),
        cut('part', 'plate', 'placed'),
      )
    const before = await plate(40, 4)
    const { from, faces, edges } = follow(before, await plate(50, 6))
    expect(faces).toEqual(from.faces.map((_, index) => index))
    expect(edges.every(edge => edge !== 'lost')).toBe(true)
    expect(construction(before)!.map(({ step, faces: listed }) => [step.split('\n')[0], listed!.length])).toEqual([
      ['plate', 6],
      ['rod', expect.any(Number)],
    ])
  })

  it('are found in an exact OpenSCAD body, whose steps have no names', async () => {
    const plate = (width: number, radius: number) =>
      openscad(`difference(){cube([${width},30,10]);translate([12,12,-5])cylinder(r=${radius},h=40);}`)
    const before = await plate(40, 4)
    const { from, faces, edges } = follow(before, await plate(50, 6))
    expect(faces).toEqual(from.faces.map((_, index) => index))
    expect(edges.every(edge => edge !== 'lost')).toBe(true)
    expect(construction(before)!.every(({ step }) => step.startsWith('occv1:'))).toBe(true)
  })

  it('are not looked for in a step that builds something else', async () => {
    const plate = (width: number, ...more: number[][]) =>
      rush(
        { id: 'outline', op: 'polygon_profile', outer: [[0, 0], [width, 0], ...more, [0, 9]], holes: [] },
        { id: 'part', op: 'brep_extrude', input: 'outline', height: 5 },
      )
    const triangle = await plate(9)
    expect(follow(triangle, await plate(12)).faces).toEqual([0, 1, 2, 3, 4])
    // Another corner moves the numbers of the sides, so none of them is known.
    expect(new Set(follow(triangle, await plate(9, [9, 9])).faces)).not.toContain('confirmation-required')
    expect(follow(triangle, await plate(9, [9, 9])).faces).toContain('lost')
    expect(new Set(follow(await rush(box('part', 20, 30, 10)), await rush(pin('part', 5))).faces)).toEqual(
      new Set(['lost']),
    )
  })

  it('are asked for when two equal bodies become different', async () => {
    const pins = (first: number, second: number) =>
      rush(
        box('plate', 80, 30, 10),
        pin('one', first),
        pin('two', second),
        moved('left', 'one', [12, 12, -5]),
        moved('right', 'two', [60, 12, -5]),
        cut('half', 'plate', 'left'),
        cut('part', 'half', 'right'),
      )
    const { from, faces } = follow(await pins(4, 4), await pins(3, 5))
    const walls = from.faces.flatMap((_, face) => (faces[face] === 'confirmation-required' ? [face] : []))
    expect(walls.length).toBeGreaterThan(0)
    expect(faces.filter(face => face === 'lost')).toEqual([])
  })
})

describe('the record of the steps', () => {
  const names = { faces: ['f:01', 'f:02'], edges: ['e:01'] } as never
  const sheet = {
    edges: [{ vertices: [0, 1] }],
    loops: [{ coedges: [{ edge: 0, reversed: false }] }],
    faces: [{ outer: 0, holes: [] }],
  }

  it('is empty for a body without names', () => {
    expect(constructedBodies(sheet, [['step', sheet]])).toEqual([])
  })

  it('lists only the parts that live on', () => {
    const source = { ...sheet, topologyIds: names }
    const body = { ...sheet, topologyIds: { faces: ['f:02'], edges: [] } as never }
    const [listed] = constructedBodies(body, [['step', source]])
    expect(listed).toMatchObject({ step: 'step', faces: [[1, 'f:02']], edges: [] })
    expect(
      constructedBodies({ ...body, topologyIds: { faces: ['f:09'], edges: [] } as never }, [['step', source]]),
    ).toEqual([])
    const changes = constructionChanges([listed!], { faces: ['f:02'], edges: [] } as never)
    expect(changes.map(({ kind, children }) => [kind, children])).toEqual([['modified', ['f:02']]])
  })

  it('has another fingerprint when the parts are joined in another way', () => {
    const [first, second] = [false, true].map(reversed => {
      const body = { ...sheet, loops: [{ coedges: [{ edge: 0, reversed }] }], topologyIds: names }
      return constructedBodies(body, [['step', body]])[0]!.structure
    })
    expect(first).not.toBe(second)
  })
})
