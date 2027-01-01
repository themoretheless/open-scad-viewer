import type { PhotoPixels } from '../../src/app/photogrammetry/kernel'

type V3 = [number, number, number]
const SIDE = 256
/** Focal length in pixels and the bend of the lens the photos are taken with. */
export const SCENE_LENS = { focal: 270, k1: -0.14 }
/** Volume of the half ball of radius one that lies on the table. */
export const SCENE_VOLUME = (2 * Math.PI) / 3

const dot = (a: V3, b: V3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
const unit = (a: V3): V3 => {
  const length = Math.hypot(...a)
  return [a[0] / length, a[1] / length, a[2] / length]
}

/** Smooth noise from 0 to 1 that depends on the place in space only. */
function noise(x: number, y: number, z: number, seed: number): number {
  const at = (v: number): [number, number] => {
    const t = v - Math.floor(v)
    return [Math.floor(v), t * t * (3 - 2 * t)]
  }
  const [[i, u], [j, v], [k, w]] = [at(x), at(y), at(z)]
  let sum = 0
  for (let corner = 0; corner < 8; corner++) {
    const [a, b, c] = [corner & 1, (corner >> 1) & 1, corner >> 2]
    let h = seed
    for (const part of [i + a, j + b, k + c]) {
      h = Math.imul(h ^ part, 0x9e3779b1)
      h ^= h >>> 15
    }
    sum += (((h >>> 8) & 0xffff) / 65535) * (a ? u : 1 - u) * (b ? v : 1 - v) * (c ? w : 1 - w)
  }
  return sum
}

function photo(from: V3, rgb: Uint8Array): void {
  const z = unit([-from[0], -from[1], 0.2 - from[2]])
  const x = unit(cross(z, [0, 0, 1]))
  const y = cross(z, x)
  for (let pixel = 0; pixel < SIDE * SIDE; pixel++) {
    const bent = [(pixel % SIDE) - SIDE / 2, Math.floor(pixel / SIDE) - SIDE / 2].map(v => v / SCENE_LENS.focal)
    let [a, b] = bent as [number, number]
    for (let step = 0; step < 20; step++) {
      const radial = 1 + SCENE_LENS.k1 * (a * a + b * b)
      a = bent[0]! / radial
      b = bent[1]! / radial
    }
    const ray = unit([0, 1, 2].map(n => a * x[n]! + b * y[n]! + z[n]!) as V3)
    const along = -dot(from, ray)
    const inside = along * along - dot(from, from) + 1
    const t = inside > 0 ? along - Math.sqrt(inside) : -from[2] / ray[2]
    const p = from.map((v, n) => v + t * ray[n]!) as V3
    const fine = noise(p[0] * 14 + 90, p[1] * 14 + 90, p[2] * 14 + 90, 77)
    for (let channel = 0; channel < 3; channel++) {
      const coarse = noise(p[0] * 5 + 40, p[1] * 5 + 40, p[2] * 5 + 40, 11 + channel)
      rgb[pixel * 3 + channel] = Math.round(30 + 90 * coarse + 110 * fine)
    }
  }
}

/** Twenty photos of a painted half ball on a painted table, with a guessed focal length. */
export function scenePhotos(): PhotoPixels[] {
  const photos: PhotoPixels[] = []
  for (const [count, lift, distance] of [
    [12, 32, 3.9],
    [8, 62, 3.7],
  ] as const) {
    for (let i = 0; i < count; i++) {
      const turn = (2 * Math.PI * (i + lift / 90)) / count
      const up = (lift * Math.PI) / 180
      const rgb = new Uint8Array(SIDE * SIDE * 3)
      const out = distance * Math.cos(up)
      photo([out * Math.cos(turn), out * Math.sin(turn), distance * Math.sin(up)], rgb)
      photos.push({ width: SIDE, height: SIDE, focal: SCENE_LENS.focal * 1.04, rgb })
    }
  }
  return photos
}
