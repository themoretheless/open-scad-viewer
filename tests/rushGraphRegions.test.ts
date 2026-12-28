import { expect, it } from 'vitest'
import { inflateSync } from 'node:zlib'
import { HeadlessGeometryService } from '../src/mcp/geometryService'
import { renderRushGraphPreviews } from '../src/mcp/rushGraphPreview'
import { describeRegions } from '../src/mcp/rushGraphRegions'
import { reportedEdgeSchema, reportedFaceSchema } from '../src/mcp/rushRegionSchemas'

const PLATE = 'translate([100,20,3]) difference(){cube([20,10,5]);translate([10,5,-1])cylinder(r=2,h=7,$fn=32);}'

async function plate() {
  return (await new HeadlessGeometryService().compile(PLATE)).meshes
}

function pixels(png: Buffer): Buffer {
  return inflateSync(png.subarray(41, 41 + png.readUInt32BE(33)))
}

/** Pixels where red clearly leads: only marks look like that. */
function marked(png: Buffer): number {
  const rows = pixels(png)
  let count = 0
  for (let y = 0; y < 192; y++)
    for (let x = 0; x < 192; x++) {
      const at = y * 577 + 1 + 3 * x
      if (rows[at]! > rows[at + 1]! + 60) count++
    }
  return count
}

it('names the faces and edges of a placed plate with a hole', async () => {
  const meshes = await plate()
  const triangles = meshes[0]!.indices.length / 3
  const runs = [{ mesh: 0, triangle_start: 0, triangle_end: triangles, node_id: 'plate' }]
  const { report } = describeRegions(meshes, runs, 40, [])
  expect(report).toMatchObject({ face_count: 7, edge_count: 14, unknown_highlights: [] })
  for (const face of report.faces) expect(reportedFaceSchema.parse(face)).toEqual(face)
  for (const edge of report.edges) expect(reportedEdgeSchema.parse(edge)).toEqual(edge)
  expect(report.faces[0]!.id).toBe('0:f1')
  const hole = report.faces.find(face => face.shape.kind === 'cylinder')!
  expect(hole.node_ids).toEqual(['plate'])
  expect(hole.shape).toMatchObject({ kind: 'cylinder', inner: true, sweep_degrees: 360 })
  if (hole.shape.kind !== 'cylinder') throw new Error('not round')
  expect(hole.shape.radius_mm).toBeCloseTo(2, 3)
  expect(hole.shape.length_mm).toBeCloseTo(5, 3)
  expect(hole.shape.origin[0]).toBeCloseTo(110, 3)
  expect(hole.shape.origin[1]).toBeCloseTo(25, 3)
  const rims = report.edges.filter(edge => edge.line.kind === 'arc')
  expect(rims).toHaveLength(2)
  for (const rim of rims) {
    expect(rim).toMatchObject({ bend: 'convex', closed: true })
    expect(rim.faces).toContain(hole.id)
  }
})

it('lists what is asked for by name even beyond the limit', async () => {
  const meshes = await plate()
  const { report } = describeRegions(meshes, [], 1, ['0:f7', '0:e14', '0:f8', '3:e1'])
  expect(report.faces.map(face => face.id)).toEqual(['0:f1', '0:f7'])
  expect(report.edges.map(edge => edge.id)).toEqual(['0:e1', '0:e14'])
  expect(report.unknown_highlights).toEqual(['0:f8', '3:e1'])
  expect(report).toMatchObject({ face_count: 7, edge_count: 14 })
})

it('marks chosen faces and edges in the pictures and hides what is behind the body', async () => {
  const meshes = await plate()
  const { report, marks } = describeRegions(meshes, [], 40, [])
  const plain = renderRushGraphPreviews(meshes, marks)
  expect(plain.map(view => marked(view.png))).toEqual([0, 0, 0])
  // The lines are darker than any shaded triangle.
  expect(plain[2]!.png.equals(renderRushGraphPreviews(meshes)[2]!.png)).toBe(false)

  const top = report.faces.find(face => face.shape.kind === 'plane' && face.shape.normal[2] === 1)!
  const [, above, corner] = renderRushGraphPreviews(meshes, describeRegions(meshes, [], 40, [top.id]).marks)
  expect(marked(above!.png)).toBeGreaterThan(5000)
  expect(marked(corner!.png)).toBeGreaterThan(1000)

  const bottomRim = report.edges.find(edge => edge.line.kind === 'arc' && edge.max[2] < 4)!
  const hidden = renderRushGraphPreviews(meshes, describeRegions(meshes, [], 40, [bottomRim.id]).marks)
  expect(marked(hidden[0]!.png)).toBe(0)
  const topRim = report.edges.find(edge => edge.line.kind === 'arc' && edge.max[2] > 4)!
  const seen = renderRushGraphPreviews(meshes, describeRegions(meshes, [], 40, [topRim.id]).marks)
  expect(marked(seen[1]!.png)).toBeGreaterThan(100)
})
