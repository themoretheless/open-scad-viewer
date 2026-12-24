import type { TransparentBsp } from './transparentBsp'

type Point = readonly number[]
export interface CpuOrbitFace {
  /** Corners and the normal in the space of the model. */
  vertices: readonly Point[]
  normal: Point
  opacity: number
  stroke: boolean
  /** A face of a closed opaque body is left out when it looks away. */
  cull: boolean
  /** Faces of one style get the same colour at the same lightness. */
  style: string
  color: (shade: number) => string
}
/** Rows of the camera: to the right, down the screen and toward the eye. */
export type CameraRows = readonly [Point, Point, Point]
/** Triangles in painting order; six coordinates each. */
export interface CpuOrbitFrame {
  count: number
  points: Float64Array
  colors: string[]
  opacities: Float32Array
  strokes: Uint8Array
}

const row = (m: Point, x: number, y: number, z: number) => m[0]! * x + m[1]! * y + m[2]! * z

/**
 * A scene prepared once for a turn of the camera without WebGPU. A frame only multiplies stored corners by the
 * camera and walks the stored order, so nothing is allocated per triangle.
 */
export class CpuOrbitScene {
  private readonly corners: Float64Array
  private readonly owner: Uint32Array
  private readonly order: Uint32Array
  private readonly depth: Float64Array
  private readonly shades: Array<Map<number, string>>
  private readonly styleOf: Uint32Array
  private readonly frameData: CpuOrbitFrame

  constructor(
    private readonly faces: readonly CpuOrbitFace[],
    private readonly tree: TransparentBsp | null,
  ) {
    const count = tree ? tree.fragmentCount : faces.length
    this.corners = tree ? tree.vertices : Float64Array.from(faces.flatMap(face => face.vertices.flatMap(p => [...p])))
    this.owner = tree ? tree.ownerIndexes : Uint32Array.from(faces.keys())
    this.order = Uint32Array.from({ length: count }, (_, i) => i)
    this.depth = new Float64Array(tree ? 0 : count)
    const styles = new Map<string, number>()
    this.styleOf = Uint32Array.from(faces, face => {
      if (!styles.has(face.style)) styles.set(face.style, styles.size)
      return styles.get(face.style)!
    })
    this.shades = Array.from(styles, () => new Map<number, string>())
    this.frameData = {
      count: 0,
      points: new Float64Array(count * 6),
      colors: new Array<string>(count).fill(''),
      opacities: new Float32Array(count),
      strokes: new Uint8Array(count),
    }
  }

  private sort([, , toward]: CameraRows): void {
    if (this.tree) {
      this.tree.writeOrder([toward[0]!, toward[1]!, toward[2]!], this.order)
      return
    }
    const { corners, depth } = this
    for (let i = 0, o = 0; i < depth.length; i++, o += 9)
      depth[i] = row(
        toward,
        corners[o]! + corners[o + 3]! + corners[o + 6]!,
        corners[o + 1]! + corners[o + 4]! + corners[o + 7]!,
        corners[o + 2]! + corners[o + 5]! + corners[o + 8]!,
      )
    // The order of the previous frame is nearly right, which is what the built-in sort is quickest at.
    this.order.sort((a, b) => depth[a]! - depth[b]!)
  }

  /** The returned arrays are reused by the next frame. */
  frame(camera: CameraRows): CpuOrbitFrame {
    this.sort(camera)
    const [right, down, toward] = camera
    const { corners, owner, frameData, faces } = this
    const { points, colors, opacities, strokes } = frameData
    let count = 0
    for (const index of this.order) {
      const o = index * 9
      const face = faces[owner[index]!]!
      const at = count * 6
      for (let k = 0; k < 3; k++) {
        const x = corners[o + k * 3]!,
          y = corners[o + k * 3 + 1]!,
          z = corners[o + k * 3 + 2]!
        points[at + k * 2] = row(right, x, y, z)
        points[at + k * 2 + 1] = row(down, x, y, z)
      }
      const ax = points[at]!,
        ay = points[at + 1]!
      const turn = (points[at + 2]! - ax) * (points[at + 5]! - ay) - (points[at + 3]! - ay) * (points[at + 4]! - ax)
      // Screen y points down, so a front face winds clockwise.
      if (face.cull && turn >= 0) continue
      const [x, y, z] = face.normal as [number, number, number]
      const light = 48 + 20 * row(toward, x, y, z) - 15 * row(down, x, y, z) + 8 * row(right, x, y, z)
      const shade = Math.round(Math.max(24, Math.min(78, light)))
      const known = this.shades[this.styleOf[owner[index]!]!]!
      let color = known.get(shade)
      if (color === undefined) known.set(shade, (color = face.color(shade)))
      colors[count] = color
      opacities[count] = face.opacity
      strokes[count] = face.stroke ? 1 : 0
      count++
    }
    // A new object per frame, so the canvas sees that the picture changed.
    return { ...frameData, count }
  }
}
