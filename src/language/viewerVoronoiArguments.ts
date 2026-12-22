import { type VoronoiGradientMode, type VoronoiPattern } from '../kernel/geometry/voronoi'
import { finiteNumber, vectorValue } from '../parser/astDiscovery'
import { arg } from '../parser/expressionEvaluator'
import type { EvalContext } from '../parser/types'
import { evaluationError } from './openScadStableExpressionEval'
import type { CallNode, Value } from './openscadCompiler'
import { type CoupleWallsSpec, type RimNotchSpec } from './trabecularLattice'

type ViewerVoronoiPattern = VoronoiPattern | 'trabecular'
const VORONOI_PATTERNS = new Set<ViewerVoronoiPattern>([
  'trabecular',
  'voronoi',
  'web',
  'honeycomb',
  'isogrid',
  'triangles',
  'grid',
])
const GRADIENT_MODES = new Set<VoronoiGradientMode>(['none', 'vertical', 'radial'])

function parseVec2(value: Value, ctx: EvalContext, p: number, label: string): [number, number] {
  const vector = vectorValue(value, ctx, p, label)
  if (vector.length < 2) evaluationError(ctx, p, `${label} must have at least two coordinates`)
  return [vector[0]!, vector[1]!]
}

function parseFlag(node: CallNode, name: string, ctx: EvalContext): boolean {
  const raw = arg(node, name, -1, 0, ctx)
  if (typeof raw === 'boolean') return raw
  return finiteNumber(raw, ctx, node.p, `viewer_voronoi ${name}`) > 0
}

function parseRectList(
  node: CallNode,
  name: string,
  ctx: EvalContext,
): Array<readonly [number, number, number, number]> {
  const raw = arg(node, name, -1, [], ctx)
  if (!Array.isArray(raw)) evaluationError(ctx, node.p, `viewer_voronoi ${name} must be a list of rectangles`)
  return raw
    .map(rect => {
      const v = vectorValue(rect, ctx, node.p, `viewer_voronoi ${name} entry`)
      if (v.length < 4) evaluationError(ctx, node.p, `Each ${name} rectangle needs [x0, y0, x1, y1]`)
      return [v[0]!, v[1]!, v[2]!, v[3]!] as const
    })
    .filter(r => Math.abs(r[2] - r[0]) > 1e-6 && Math.abs(r[3] - r[1]) > 1e-6)
}

function parseNotchList(node: CallNode, name: string, ctx: EvalContext): RimNotchSpec[] {
  const raw = arg(node, name, -1, [], ctx)
  if (!Array.isArray(raw)) evaluationError(ctx, node.p, `viewer_voronoi ${name} must be a list of notches`)
  return raw
    .map(entry => {
      const v = vectorValue(entry, ctx, node.p, `viewer_voronoi ${name} entry`)
      if (v.length < 5) evaluationError(ctx, node.p, `Each ${name} notch needs [uCenter, topY, nw, nd, pad]`)
      return {
        uCenter: v[0]!,
        topY: v[1]!,
        nw: v[2]!,
        nd: v[3]!,
        pad: v[4]!,
      }
    })
    .filter(n => n.nw > 1e-6 && n.nd > 1e-6 && n.pad >= 0)
}

function parseCoupleWalls(node: CallNode, ctx: EvalContext): CoupleWallsSpec | undefined {
  const raw = arg(node, 'couple_walls', -1, [], ctx)
  if (!Array.isArray(raw)) evaluationError(ctx, node.p, 'viewer_voronoi couple_walls must be a list')
  if (raw.length === 0) return undefined
  const v = vectorValue(raw, ctx, node.p, 'viewer_voronoi couple_walls')
  if (v.length < 14 || v[0]! <= 0) return undefined
  return {
    perimeter: v[0]!,
    sShift: v[1]!,
    spanX: v[2]!,
    sideSpan: v[3]!,
    cornerArc: v[4]!,
    innerR: v[5]!,
    cx: v[6]!,
    cyBack: v[7]!,
    cyFront: v[8]!,
    wallOverhang: v[9]!,
    wallCell: v[10]!,
    wallRib: v[11]!,
    wallJitter: v[12]!,
    wallSeed: v[13]!,
    wallHeight: v.length >= 15 ? v[14] : undefined,
  }
}

/** Read and check the call arguments in declaration order, so the first bad one is reported. */
export function parseViewerVoronoi(node: CallNode, ctx: EvalContext) {
  const rawMin = arg(node, 'min', -1, undefined, ctx)
  const rawMax = arg(node, 'max', -1, undefined, ctx)
  const rawSize = arg(node, 'size', 0, undefined, ctx)
  const minPt: [number, number] = rawMin !== undefined ? parseVec2(rawMin, ctx, node.p, 'viewer_voronoi min') : [0, 0]
  let maxPt: [number, number]
  if (rawMax !== undefined) {
    maxPt = parseVec2(rawMax, ctx, node.p, 'viewer_voronoi max')
  } else if (rawSize !== undefined) {
    const sizePt = parseVec2(rawSize, ctx, node.p, 'viewer_voronoi size')
    maxPt = [minPt[0] + sizePt[0], minPt[1] + sizePt[1]]
  } else {
    evaluationError(ctx, node.p, 'viewer_voronoi requires size or min/max bounds')
  }
  const cell = finiteNumber(arg(node, 'cell', 1, 16, ctx), ctx, node.p, 'viewer_voronoi cell')
  const rib = finiteNumber(arg(node, 'rib', 2, 2.4, ctx), ctx, node.p, 'viewer_voronoi rib')
  const patternRaw = arg(node, 'pattern', -1, 'voronoi', ctx)
  if (typeof patternRaw !== 'string' || !VORONOI_PATTERNS.has(patternRaw as ViewerVoronoiPattern))
    evaluationError(
      ctx,
      node.p,
      'viewer_voronoi pattern must be trabecular, voronoi, honeycomb, isogrid, triangles or grid',
    )
  const seed = finiteNumber(arg(node, 'seed', -1, 1, ctx), ctx, node.p, 'viewer_voronoi seed')
  const jitter = finiteNumber(arg(node, 'jitter', -1, 0.7, ctx), ctx, node.p, 'viewer_voronoi jitter')
  const overhang = finiteNumber(arg(node, 'overhang', -1, 0, ctx), ctx, node.p, 'viewer_voronoi overhang')
  if (overhang < 0) evaluationError(ctx, node.p, 'viewer_voronoi overhang must be non-negative')
  const gradient = finiteNumber(arg(node, 'gradient', -1, 0, ctx), ctx, node.p, 'viewer_voronoi gradient')
  const modeRaw = arg(node, 'gradient_mode', -1, 'none', ctx)
  if (typeof modeRaw !== 'string' || !GRADIENT_MODES.has(modeRaw as VoronoiGradientMode))
    evaluationError(ctx, node.p, 'viewer_voronoi gradient_mode must be none, vertical or radial')
  const radius = finiteNumber(arg(node, 'radius', -1, 0, ctx), ctx, node.p, 'viewer_voronoi radius')
  const slope = finiteNumber(arg(node, 'slope', -1, 0, ctx), ctx, node.p, 'viewer_voronoi slope')
  const frame = finiteNumber(arg(node, 'frame', -1, 0, ctx), ctx, node.p, 'viewer_voronoi frame')
  const maxSites = finiteNumber(arg(node, 'max_sites', -1, 400, ctx), ctx, node.p, 'viewer_voronoi max_sites')
  const seamOffset = finiteNumber(arg(node, 'seam_offset', -1, 0, ctx), ctx, node.p, 'viewer_voronoi seam_offset')
  const seamDir = finiteNumber(arg(node, 'seam_dir', -1, 1, ctx), ctx, node.p, 'viewer_voronoi seam_dir') < 0 ? -1 : 1
  const perimeter = finiteNumber(arg(node, 'perimeter', -1, 0, ctx), ctx, node.p, 'viewer_voronoi perimeter')
  const openLeft = parseFlag(node, 'open_left', ctx)
  const openRight = parseFlag(node, 'open_right', ctx)
  const openBottom = parseFlag(node, 'open_bottom', ctx)
  finiteNumber(arg(node, 'fold_span', -1, 0, ctx), ctx, node.p, 'viewer_voronoi fold_span')
  const keepOut = parseRectList(node, 'keep_out', ctx)
  const clipOut = parseRectList(node, 'clip_out', ctx)
  const notches = parseNotchList(node, 'notches', ctx)
  const coupleWalls = parseCoupleWalls(node, ctx)
  return {
    pattern: patternRaw as ViewerVoronoiPattern,
    gradientMode: modeRaw as VoronoiGradientMode,
    minPt,
    maxPt,
    cell,
    rib,
    seed,
    jitter,
    overhang,
    gradient,
    radius,
    slope,
    frame,
    maxSites,
    seamOffset,
    seamDir,
    perimeter,
    openLeft,
    openRight,
    openBottom,
    keepOut,
    clipOut,
    notches,
    coupleWalls,
  }
}
export type ViewerVoronoiParams = ReturnType<typeof parseViewerVoronoi>
