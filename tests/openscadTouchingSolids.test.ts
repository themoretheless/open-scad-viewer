import { beforeAll, describe, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { parseOpenSCAD } from '../src/language/openscadParser'

const PROFILES = ['openscad/stable-2021.01', undefined] as const

async function evaluate(source: string, languageProfile: (typeof PROFILES)[number]) {
  const result = await parseOpenSCAD(source, languageProfile ? { languageProfile } : {})
  return { volume: result.volume, triangles: result.meshes.reduce((sum, mesh) => sum + mesh.indices.length / 3, 0) }
}
const range = (n: number) => Array.from({ length: n }, (_, i) => i)
const ngon = (radius: number, sides: number) => ((sides * radius * radius) / 2) * Math.sin((2 * Math.PI) / sides)

beforeAll(() => warmGeometryKernel())

describe.each(PROFILES)('solids that touch each other (%s)', profile => {
  it.each([
    ['at a corner', 'cube(1); translate([1,1,1]) cube(1);', 2],
    ['along an edge', 'cube(10); translate([10,10,0]) cube(10);', 2000],
    ['along a tilted edge', 'rotate([20,30,0]) cube(10); rotate([20,30,0]) translate([10,10,0]) cube(10);', 2000],
    [
      'at their tips',
      'cylinder(r1=5,r2=0,h=5,$fn=16); translate([0,0,5]) cylinder(r1=0,r2=5,h=5,$fn=16);',
      (2 * ngon(5, 16) * 5) / 3,
    ],
    [
      'along a line of their sides',
      'cylinder(r=5,h=4,$fn=32); translate([10,0,0]) cylinder(r=5,h=4,$fn=32);',
      8 * ngon(5, 32),
    ],
    ['as voxels', 'for (x=[0:3]) for (y=[0:3]) for (z=[0:3]) if ((x+y+z)%2 == 0) translate([x,y,z]) cube(1);', 32],
    [
      'as columns of a height map',
      'for (x=[0:5]) for (y=[0:5]) translate([x,y,0]) cube([1,1,1+((x*3+y*5)%7)/5]);',
      range(36).reduce((sum, i) => sum + 1 + ((Math.floor(i / 6) * 3 + (i % 6) * 5) % 7) / 5, 0),
    ],
  ])('joins them %s', async (_, parts, volume) => {
    expect((await evaluate(`union(){ ${parts} }`, profile)).volume).toBeCloseTo(volume, 6)
  })

  it('takes such a solid into further operations', async () => {
    const pair = 'union(){ cube(10); translate([10,10,0]) cube(10); }'
    const ball = 'translate([5,5,10]) sphere(3,$fn=16);'
    const { volume } = await evaluate('sphere(3,$fn=16);', profile)
    expect((await evaluate(`difference(){ ${pair} ${ball} }`, profile)).volume).toBeCloseTo(2000 - volume / 2, 6)
    expect((await evaluate(`union(){ ${pair} ${ball} }`, profile)).volume).toBeCloseTo(2000 + volume / 2, 6)
  })

  it('cuts notches that meet along an edge', async () => {
    const source = 'difference(){ cube(10); translate([-1,-1,3]) cube([6,6,4]); translate([5,5,3]) cube([6,6,4]); }'
    expect((await evaluate(source, profile)).volume).toBeCloseTo(800, 6)
  })
})

describe('Booleans of many solids', () => {
  it('cuts a hundred leaning holes and joins a hundred posts', async () => {
    const at = 'for (i=[0:99]) translate([5+10*(i%10), 5+10*floor(i/10), 0])'
    const plate = 'translate([-2,-2,-3]) cube([104,104,6]);'
    const area = 100 * ngon(3, 24)
    const holes = `difference(){ ${plate} ${at} multmatrix([[1,0,0.1,0],[0,1,0.05,0],[0,0,1,0],[0,0,0,1]]) cylinder(h=20,r=3,$fn=24,center=true); }`
    const posts = `union(){ ${plate} ${at} cylinder(h=9,r=3,$fn=24); }`
    expect((await evaluate(holes, PROFILES[0])).volume).toBeCloseTo(6 * 104 * 104 - 6 * area, 5)
    expect((await evaluate(posts, PROFILES[0])).volume).toBeCloseTo(6 * 104 * 104 + 6 * area, 5)
  })

  it('leaves no trace of the pieces in flat faces', async () => {
    // Four hundred overlapping cubes and one block of the same shape.
    const cubes = 'for (x=[0:19]) for (y=[0:19]) translate([x,y,0]) cube([1.5,1.5,1]);'
    const { volume, triangles } = await evaluate(`union(){ ${cubes} }`, PROFILES[0])
    expect(volume).toBeCloseTo(20.5 * 20.5, 6)
    expect(triangles).toBe(12)
  })

  it('joins crossed layers of bars', async () => {
    const bars = 'for (i=[0:19]) { translate([i*5,0,0]) cube([2,100,2]); translate([0,i*5,1]) cube([100,2,2]); }'
    const { volume } = await evaluate(`union(){ ${bars} }`, PROFILES[0])
    expect(volume).toBeCloseTo(2 * 20 * 400 - 400 * 4, 5)
  })

  it('joins and cuts dense spheres', async () => {
    const pair = 'sphere(30,$fn=128); translate([20,0,0]) sphere(30,$fn=128);'
    const [one, union, difference, common] = await Promise.all(
      ['sphere(30,$fn=128);', `union(){ ${pair} }`, `difference(){ ${pair} }`, `intersection(){ ${pair} }`].map(
        async source => (await evaluate(source, PROFILES[0])).volume,
      ),
    )
    expect(union + common).toBeCloseTo(2 * one, 4)
    expect(difference + common).toBeCloseTo(one, 4)
  })

  it('turns and extrudes rings inside rings', async () => {
    const rings =
      'difference(){ circle(10,$fn=96); circle(8,$fn=96); } difference(){ circle(6,$fn=96); circle(4,$fn=96); }'
    const area = ngon(10, 96) - ngon(8, 96) + ngon(6, 96) - ngon(4, 96)
    expect((await evaluate(`linear_extrude(2) { ${rings} }`, PROFILES[0])).volume).toBeCloseTo(2 * area, 6)
    // Pappus: a polygon of 96 sides around the axis.
    const turned = await evaluate(`rotate_extrude($fn=96) translate([20,0]) { ${rings} }`, PROFILES[0])
    expect(turned.volume / (area * 20 * 96 * Math.sin((2 * Math.PI) / 96))).toBeCloseTo(1, 9)
  })
})

describe('flat Minkowski sums', () => {
  const area = async (source: string) => (await evaluate(`linear_extrude(1) ${source}`, PROFILES[0])).volume
  const brush = 'circle(1,$fn=32);'

  it('rounds the outer corners of an outline that bends inwards', async () => {
    const bar = 'union(){ square([10,2]); square([2,10]); }'
    expect(await area(`minkowski(){ ${bar} ${brush} }`)).toBeCloseTo(36 + 40 + 1.25 * ngon(1, 32) - 1, 6)
  })

  it('makes holes smaller and sums separate parts', async () => {
    const frame = 'difference(){ square(10,center=true); square(6,center=true); }'
    expect(await area(`minkowski(){ ${frame} square(2,center=true); }`)).toBeCloseTo(144 - 16, 6)
    const apart = 'union(){ square(2); translate([10,0]) square(2); }'
    expect(await area(`minkowski(){ ${apart} ${brush} }`)).toBeCloseTo(2 * (4 + 8 + ngon(1, 32)), 6)
  })
})
