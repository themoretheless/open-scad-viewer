/** Lines and squares that show named edges and control nets over the model. */
import type { ControlNets } from '../../core/nativeTopology'
import { transformPoint, type Vec3 } from '../../kernel/geometry/math3d'
import { releaseOverlaySlot, writeOverlaySlot } from '../overlayBuilder'
import type { PickHit } from '../rendererContracts'
import { PART_LINE_FLOATS } from '../shaders/partLine'
import type { GMesh, OverlaySlot } from '../types'
import { edgeLine } from './hits'
import type { PartScene, ShownNet } from './picking'

type Colour = readonly [number, number, number, number]

/** Colours of parts; chosen and preselected ones match the faces. */
export const PART_COLOURS = {
  net: [0.25, 0.52, 0.95, 0.75],
  point: [0.25, 0.52, 0.95, 1],
  selected: [1, 0.58, 0.08, 1],
  hovered: [0.08, 0.88, 1, 1],
  offered: [1, 0.85, 0.2, 1],
} as const satisfies Record<string, Colour>

/** Half widths in CSS pixels. */
const WIDTH = { net: 0.6, point: 2.5, edge: 1.6, chosenPoint: 4.5 }

export interface PartMark {
  readonly hit: PickHit
  readonly colour: Colour
}

/** Lines of the vertex layout of the part shader. */
class Lines {
  readonly values: Float32Array<ArrayBuffer>
  private at = 0

  constructor(count: number) {
    this.values = new Float32Array(count * PART_LINE_FLOATS)
  }

  add(a: Vec3, b: Vec3, colour: Colour, width: number) {
    this.values.set(a, this.at)
    this.values.set(b, this.at + 3)
    this.values.set(colour, this.at + 6)
    this.values[this.at + 10] = width
    this.at += PART_LINE_FLOATS
  }
}

function addNet(lines: Lines, nets: ControlNets, net: number, transform: GMesh['transform']) {
  const place = (index: number) =>
    transformPoint(transform, [nets.points[index * 3]!, nets.points[index * 3 + 1]!, nets.points[index * 3 + 2]!])
  for (let link = nets.linkStarts[net]!; link < nets.linkStarts[net + 1]!; link++)
    lines.add(place(nets.links[link * 2]!), place(nets.links[link * 2 + 1]!), PART_COLOURS.net, WIDTH.net)
  for (let point = nets.starts[net]!; point < nets.starts[net + 1]!; point++)
    lines.add(place(point), place(point), PART_COLOURS.point, WIDTH.point)
}

const emptySlot = (): OverlaySlot => ({ buffer: null, capacity: 0, count: 0 })

export class PartsLayer {
  private readonly nets = emptySlot()
  private readonly marks = emptySlot()

  /** False when the nets do not fit into one buffer; then none is drawn. */
  showNets(dev: GPUDevice | null, scene: PartScene, shown: readonly ShownNet[]): boolean {
    const bodies = shown.map(({ mesh, net }) => {
      const body = scene.meshes[mesh]!
      return { net, transform: body.transform, nets: scene.topology(body)!.nets }
    })
    const sizes = bodies.map(
      ({ net, nets }) => nets.starts[net + 1]! - nets.starts[net]! + nets.linkStarts[net + 1]! - nets.linkStarts[net]!,
    )
    const lines = new Lines(sizes.reduce((sum, size) => sum + size, 0))
    for (const { nets, net, transform } of bodies) addNet(lines, nets, net, transform)
    writeOverlaySlot(dev, this.nets, lines.values, PART_LINE_FLOATS)
    return !dev || this.nets.count * PART_LINE_FLOATS === lines.values.length
  }

  showMarks(dev: GPUDevice | null, scene: PartScene, marks: readonly PartMark[]) {
    const paths = marks.flatMap(({ hit, colour }) => {
      const mesh = hit.native && scene.isMeshVisible(hit.meshIndex) ? scene.meshes[hit.meshIndex] : undefined
      const topology = mesh && scene.topology(mesh)
      if (!topology || !hit.native) return []
      return hit.native.kind === 'edge'
        ? [{ path: edgeLine(mesh, topology, hit.native.index), colour, width: WIDTH.edge }]
        : [{ path: [hit.point, hit.point], colour, width: WIDTH.chosenPoint }]
    })
    const lines = new Lines(paths.reduce((sum, { path }) => sum + path.length - 1, 0))
    for (const { path, colour, width } of paths)
      for (let at = 1; at < path.length; at++) lines.add(path[at - 1]!, path[at]!, colour, width)
    writeOverlaySlot(dev, this.marks, lines.values, PART_LINE_FLOATS)
  }

  draw(pass: GPURenderPassEncoder, sceneBG: GPUBindGroup, pipeline: (shader: string) => GPURenderPipeline) {
    // What the model hides shines through weakly, below everything that is seen.
    for (const shader of ['hiddenPartLine', 'partLine'])
      for (const { buffer, count } of [this.nets, this.marks]) {
        if (!buffer || !count) continue
        pass.setPipeline(pipeline(shader))
        pass.setBindGroup(0, sceneBG)
        pass.setVertexBuffer(0, buffer)
        pass.draw(6, count)
      }
  }

  release() {
    releaseOverlaySlot(this.nets)
    releaseOverlaySlot(this.marks)
  }
}
