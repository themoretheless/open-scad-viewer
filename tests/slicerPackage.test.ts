import { inflateRawSync } from 'node:zlib'
import { expect, it } from 'vitest'
import { exportForSlicer, standing, wallCount, type SlicerPlan } from '../src/exchange/slicerPackage'

const mesh = {
  positions: [0, 0, 0, 10, 0, 0, 10, 20, 0, 0, 20, 0, 0, 0, 30, 10, 0, 30, 10, 20, 30, 0, 20, 30],
  indices: [0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7],
}
const volume = ({ positions: p, indices: n }: typeof mesh) => {
  let six = 0
  for (let t = 0; t < n.length; t += 3) {
    const [a, b, c] = [0, 1, 2].map(k => p.slice(3 * n[t + k]!, 3 * n[t + k]! + 3)) as [number[], number[], number[]]
    six += a[0]! * (b[1]! * c[2]! - b[2]! * c[1]!)
    six += a[1]! * (b[2]! * c[0]! - b[0]! * c[2]!)
    six += a[2]! * (b[0]! * c[1]! - b[1]! * c[0]!)
  }
  return six / 6
}

/** Files by their central directory, as a slicer finds them. */
function unzip(data: Uint8Array): Record<string, string> {
  const view = new DataView(data.buffer, data.byteOffset, data.byteLength)
  const text = (bytes: Uint8Array) => new TextDecoder().decode(bytes)
  const end = data.length - 22
  expect(view.getUint32(end, true)).toBe(0x06054b50)
  let at = view.getUint32(end + 16, true)
  const files: Record<string, string> = {}
  for (let left = view.getUint16(end + 10, true); left; left--) {
    const [size, length] = [view.getUint32(at + 20, true), view.getUint16(at + 28, true)]
    const local = view.getUint32(at + 42, true)
    const start = local + 30 + view.getUint16(local + 26, true)
    files[text(data.subarray(at + 46, at + 46 + length))] = text(inflateRawSync(data.subarray(start, start + size)))
    at += 46 + length
  }
  return files
}

it('stands the part along the chosen axis without mirroring it', () => {
  const moved = { ...mesh, positions: mesh.positions.map(value => value - 7) }
  for (const [up, size] of [
    ['x', [20, 30, 10]],
    ['y', [30, 10, 20]],
    ['z', [10, 20, 30]],
  ] as const) {
    const { positions, indices } = standing(moved, up)
    const along = (axis: number) => positions.filter((_, i) => i % 3 === axis)
    expect([0, 1, 2].map(axis => Math.min(...along(axis)))).toEqual([0, 0, 0])
    expect([0, 1, 2].map(axis => Math.max(...along(axis)))).toEqual(size)
    expect(volume({ positions, indices })).toBeCloseTo(6000, 6)
  }
})

it('takes the fewest walls that reach the thickness', () => {
  expect([0.4, 0.42, 0.87, 0.9, 1.2, 1.33].map(wallCount)).toEqual([1, 1, 2, 3, 3, 4])
})

it('writes the settings of the part for both families of slicers', async () => {
  const plan: SlicerPlan = { name: 'Arm "A" & B', up: 'x', density: 0.15, wallMm: 1.2 }
  const files = unzip((await exportForSlicer(mesh, plan)).data)
  const id = /<object id="(\d+)"/.exec(files['3D/3dmodel.model']!)![1]!
  const [bambu, prusa] = [files['Metadata/model_settings.config']!, files['Metadata/Slic3r_PE_model.config']!]
  for (const config of [bambu, prusa]) {
    expect(config).toContain(`<object id="${id}"`)
    expect(config).toContain('value="Arm &quot;A&quot; &amp; B"')
    expect(config).toContain('value="gyroid"')
  }
  expect(bambu).toContain('key="sparse_infill_density" value="15%"')
  expect(bambu).toContain('key="wall_loops" value="3"')
  expect(prusa).toContain('type="object" key="fill_density" value="15%"')
  // Without the range of its triangles PrusaSlicer opens an empty object.
  expect(prusa).toContain('<volume firstid="0" lastid="11"/>')
  expect(files['[Content_Types].xml']).toContain('Extension="config"')
})

it('prints a part without infill solid', async () => {
  const files = unzip((await exportForSlicer(mesh, { name: 'a', up: 'z', density: 0, wallMm: 1.2 })).data)
  expect(files['Metadata/model_settings.config']).toContain('key="sparse_infill_density" value="100%"')
  expect(files['Metadata/model_settings.config']).toContain('value="zig-zag"')
  expect(files['Metadata/Slic3r_PE_model.config']).toContain('value="rectilinear"')
})
