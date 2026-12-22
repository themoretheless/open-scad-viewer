import { generateVoronoiCells, type VoronoiPattern } from '../kernel/geometry/voronoi'
import { finiteNumber } from '../parser/astDiscovery'
import { arg, currentEntityId, kernelCall } from '../parser/expressionEvaluator'
import type { EvalContext, Shape, Shape2D } from '../parser/types'
import { evaluationError, isStableProfile } from './openScadStableExpressionEval'
import type { RGBA } from './openscadColors'
import type { CallNode } from './openscadCompiler'
import {
  bboxOfPoly,
  clampMaxSegsForPanel,
  clipCellsAroundNotches,
  clipCellsAgainstClipOut,
  clipOverhangRoof,
  clipToInnerCavity,
  deterministicWallMaxSegs,
  emitCoupledVoronoiFloor,
  finalizeWallCell,
  finalizeWallCells,
  generateTrabecularCells,
  overlapsKeepOut,
  roundVoronoiCell,
  sanitizeAndCCW,
  signedArea,
  warpPointUnderNotches,
  type CoupleWallsSpec,
  type Pt,
} from './trabecularLattice'
import { cachedPerimeterVoronoiCells, estimateVoronoiSites } from './perimeterVoronoiCells'
import { parseViewerVoronoi, type ViewerVoronoiParams } from './viewerVoronoiArguments'

/** Rib positions and openings where the wall pattern meets the floor, or null when it is too sparse to couple. */
function coupledWallRibs(
  ctx: EvalContext,
  p: number,
  pattern: VoronoiPattern,
  coupleWalls: CoupleWallsSpec,
  gradient: number,
  radius: number,
): { ribs: number[]; openings: ReadonlyArray<readonly [number, number]> } | null {
  const wallMaxY =
    coupleWalls.wallHeight !== undefined
      ? Math.max(0.5, coupleWalls.wallHeight + coupleWalls.wallRib * 0.5)
      : Math.max(20, coupleWalls.wallCell * 3)
  const effJitter = pattern === 'honeycomb' ? 0 : coupleWalls.wallJitter
  const cached = cachedPerimeterVoronoiCells(ctx, p, {
    pattern,
    perimeter: coupleWalls.perimeter,
    minY: -coupleWalls.wallRib,
    maxY: wallMaxY,
    cell: coupleWalls.wallCell,
    rib: coupleWalls.wallRib,
    seed: coupleWalls.wallSeed,
    jitter: effJitter,
    overhang: coupleWalls.wallOverhang,
    gradient,
    gradientMode: 'vertical',
    frame: 0,
    maxSites: 600,
  })
  if (!cached) return null
  const pad = Math.max(coupleWalls.wallCell * 1.5, 20)
  const wallBaseMaxSegs = deterministicWallMaxSegs(
    coupleWalls.perimeter,
    coupleWalls.spanX,
    wallMaxY,
    coupleWalls.wallCell,
    coupleWalls.wallCell,
  )
  const yProbe = 0.01
  const rawIntervals: Array<{ bMinX: number; bMaxX: number; mid: number }> = []
  for (const entry of cached) {
    if (entry.maxX < -1 || entry.minX > coupleWalls.perimeter + 1) continue
    const finalized = finalizeWallCell(sanitizeAndCCW(entry.poly), {
      min: [-pad, 0],
      max: [coupleWalls.perimeter + pad, wallMaxY],
      rib: coupleWalls.wallRib,
      overhang: coupleWalls.wallOverhang,
      slope: 0,
      frame: 0,
      radius,
      maxSegs: wallBaseMaxSegs,
      keepOut: [],
      openLeft: true,
      openRight: true,
      openBottom: true,
    })
    if (!finalized) continue
    const xs: number[] = []
    for (let i = 0; i < finalized.length; i++) {
      const a = finalized[i]!
      const b = finalized[(i + 1) % finalized.length]!
      if ((a[1] <= yProbe && b[1] >= yProbe) || (b[1] <= yProbe && a[1] >= yProbe)) {
        const dy = b[1] - a[1]
        if (Math.abs(dy) <= 1e-9) xs.push(a[0], b[0])
        else xs.push(a[0] + ((yProbe - a[1]) / dy) * (b[0] - a[0]))
      }
    }
    if (xs.length < 2) continue
    const bMinX = Math.min(...xs)
    const bMaxX = Math.max(...xs)
    if (bMaxX - bMinX <= 0.1) continue
    const mid = 0.5 * (bMinX + bMaxX)
    if (mid >= 0 && mid < coupleWalls.perimeter) rawIntervals.push({ bMinX, bMaxX, mid })
  }
  rawIntervals.sort((a, b) => a.mid - b.mid)
  const intervals: typeof rawIntervals = []
  for (const item of rawIntervals) {
    const prev = intervals[intervals.length - 1]
    if (prev && item.mid - prev.mid < coupleWalls.wallRib * 0.4) continue
    intervals.push(item)
  }
  if (intervals.length < 3) return null
  const ribs: number[] = []
  for (let i = 0; i < intervals.length - 1; i++) {
    ribs.push(0.5 * (intervals[i]!.bMaxX + intervals[i + 1]!.bMinX) + coupleWalls.sShift)
  }
  ribs.push(
    0.5 * (intervals[intervals.length - 1]!.bMaxX + intervals[0]!.bMinX + coupleWalls.perimeter) + coupleWalls.sShift,
  )
  const openings = intervals.map(iv => [iv.bMinX + coupleWalls.sShift, iv.bMaxX + coupleWalls.sShift] as const)
  return { ribs, openings }
}

function emitCoupledRustFloor(
  ctx: EvalContext,
  p: number,
  opts: {
    pattern: VoronoiPattern
    minPt: readonly [number, number]
    maxPt: readonly [number, number]
    cell: number
    rib: number
    seed: number
    jitter: number
    gradient: number
    radius: number
    keepOut: readonly (readonly [number, number, number, number])[]
    coupleWalls: CoupleWallsSpec
  },
): Pt[][] | null {
  const { pattern, minPt, maxPt, cell, rib, seed, jitter, gradient, radius, keepOut, coupleWalls } = opts
  if (pattern === 'voronoi' || pattern === 'web' || pattern === 'honeycomb') {
    const walls = coupledWallRibs(ctx, p, pattern, coupleWalls, gradient, radius)
    if (!walls) return null
    return emitCoupledVoronoiFloor(
      {
        min: minPt,
        max: maxPt,
        cell,
        rib,
        seed,
        jitter: pattern === 'honeycomb' ? 0 : jitter,
        gradient,
        radius,
        keepOut,
      },
      coupleWalls,
      walls.ribs,
      walls.openings,
    )
  }

  const alignedMinX = minPt[0] + coupleWalls.innerR - Math.ceil((coupleWalls.innerR + cell) / cell) * cell
  const nx = Math.max(1, Math.ceil((maxPt[0] - alignedMinX + cell) / cell))
  const alignedMaxX = alignedMinX + nx * cell
  const alignedMinY = minPt[1] + coupleWalls.innerR - Math.ceil((coupleWalls.innerR + cell) / cell) * cell
  const ny = Math.max(1, Math.ceil((maxPt[1] - alignedMinY + cell) / cell))
  const alignedMaxY = alignedMinY + ny * cell
  if (estimateVoronoiSites(pattern, alignedMaxX - alignedMinX, alignedMaxY - alignedMinY, cell) > 580) return null

  const rawCells = kernelCall(ctx, p, () =>
    generateVoronoiCells({
      min: [alignedMinX, alignedMinY],
      max: [alignedMaxX, alignedMaxY],
      pattern,
      cell,
      rib,
      seed,
      jitter,
      overhangAngle: null,
      stressGradient: gradient,
      gradientMode: 'radial',
      cornerRadius: 0,
      slope: 0,
      frame: 0,
      keepOut: [],
      maxSites: 600,
    }),
  )
  const flareOut = radius > 0.1 ? radius + 1.5 : 0
  const clipMin: [number, number] = [minPt[0] - flareOut, minPt[1] - flareOut]
  const clipMax: [number, number] = [maxPt[0] + flareOut, maxPt[1] + flareOut]
  const clipR = coupleWalls.innerR > 0 ? coupleWalls.innerR + flareOut : 0
  const kept: Pt[][] = []
  for (const poly of rawCells) {
    const inner = clipToInnerCavity(poly, minPt, maxPt, coupleWalls.innerR)
    if (inner.length < 3) continue
    const bb = bboxOfPoly(inner)
    if (bb.width < rib * 1.1 || bb.height < rib * 1.1 || Math.abs(signedArea(inner)) < rib * rib * 0.75) continue
    if (!keepOut.some(rect => overlapsKeepOut(inner, rect))) {
      kept.push(flareOut > 0 ? clipToInnerCavity(poly, clipMin, clipMax, clipR) : inner)
    }
  }
  if (radius <= 1e-4) return kept
  const maxSegs = clampMaxSegsForPanel(kept, 8)
  return kept.map(poly => roundVoronoiCell(poly, radius, 0, maxSegs))
}

export async function evalViewerBend(
  node: CallNode,
  ctx: EvalContext,
  childShapes: () => Promise<Shape[]>,
): Promise<Shape[]> {
  if (isStableProfile(ctx))
    evaluationError(ctx, node.p, 'viewer_bend is a viewer mesh extension, not standard OpenSCAD')
  const radius = finiteNumber(arg(node, 'radius', 0, 0, ctx), ctx, node.p, 'bend radius')
  const center = finiteNumber(arg(node, 'center', 1, 0, ctx), ctx, node.p, 'bend center')
  const step = finiteNumber(arg(node, 'step', 2, 5, ctx), ctx, node.p, 'bend mesh step')
  if (radius <= 0 || step <= 0) evaluationError(ctx, node.p, 'Bend radius and mesh step must be positive')
  const reverse = arg(node, 'reverse', 3, false, ctx) === true
  const shapes = await childShapes()
  if (!ctx.kernel.bend3) evaluationError(ctx, node.p, 'Bend is unavailable for this geometry backend')
  return shapes.map(shape => {
    if (shape.dimension !== 3) evaluationError(ctx, node.p, 'viewer_bend requires a 3D solid')
    return {
      ...shape,
      geometry: kernelCall(ctx, node.p, () => ctx.kernel.bend3!(shape.geometry, radius, center, reverse, step)),
    }
  })
}

/** Cells of a wall panel cut from the shared perimeter pattern, so neighbouring panels meet at the seam. */
function perimeterPanelCells(
  cached: NonNullable<ReturnType<typeof cachedPerimeterVoronoiCells>>,
  v: ViewerVoronoiParams,
): Pt[][] {
  const {
    minPt,
    maxPt,
    cell,
    rib,
    overhang,
    radius,
    frame,
    seamOffset,
    seamDir,
    perimeter,
    openLeft,
    openRight,
    openBottom,
    keepOut,
    notches,
  } = v
  const span = maxPt[0] - minPt[0]
  const sA = seamOffset
  const sB = seamOffset + seamDir * span
  const sMin = Math.min(sA, sB)
  const sMax = Math.max(sA, sB)
  const baseMaxSegs = deterministicWallMaxSegs(perimeter, span, maxPt[1] - minPt[1], cell, cell)
  const selected = cached.filter(entry => entry.maxX >= sMin - 1 && entry.minX <= sMax + 1)
  const maxSegs = clampMaxSegsForPanel(
    selected.map(e => e.poly),
    baseMaxSegs,
  )
  const outCells: Pt[][] = []
  for (const entry of selected) {
    const mapped: Pt[] = entry.poly.map(([sx, sy]) => {
      const lx = minPt[0] + (sx - seamOffset) * seamDir
      return notches.length > 0 ? warpPointUnderNotches(lx, sy, minPt[1], maxPt[1], notches) : [lx, sy]
    })
    const localPoly = sanitizeAndCCW(mapped)
    for (const finalized of finalizeWallCells(localPoly, {
      min: minPt,
      max: maxPt,
      rib,
      overhang,
      slope: 0,
      frame,
      radius,
      maxSegs,
      keepOut,
      notches,
      openLeft,
      openRight,
      openBottom,
    })) {
      outCells.push(finalized)
    }
  }
  return outCells
}

/** Cells of a standalone panel, generated in its own bounds. */
function standalonePanelCells(ctx: EvalContext, p: number, v: ViewerVoronoiParams): Pt[][] {
  const {
    pattern,
    gradientMode,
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
    keepOut,
    notches,
  } = v
  const cells = kernelCall(ctx, p, () =>
    generateVoronoiCells({
      min: minPt,
      max: maxPt,
      pattern: pattern as VoronoiPattern,
      cell,
      rib,
      seed,
      jitter,
      overhangAngle: overhang > 0 ? overhang : null,
      stressGradient: gradient,
      gradientMode,
      cornerRadius: 0,
      slope,
      frame,
      keepOut,
      maxSites: Math.trunc(maxSites),
    }),
  )
  const roofLimit = overhang > 0 ? overhang : 45
  const filteredCells =
    notches.length > 0
      ? cells.flatMap(cellPoly => {
          const warped = cellPoly.map(([px, py]) => warpPointUnderNotches(px, py, minPt[1], maxPt[1], notches))
          const items = clipCellsAroundNotches(warped, notches, rib, roofLimit)
          const out: Array<{ poly: Pt[]; effOverhang: number }> = []
          for (const item of items) {
            let p = item.poly
            const effOverhang = overhang > 0 ? overhang : item.touchedNotch ? 45 : 0
            if (overhang > 0) {
              p = clipOverhangRoof(p, overhang)
              if (p.length < 3) continue
            }
            const bb = bboxOfPoly(p)
            const minFactor = item.touchedNotch ? 1.2 : 1.35
            const areaFactor = item.touchedNotch ? 0.8 : 0.9
            if (
              bb.width < rib * minFactor ||
              bb.height < rib * minFactor ||
              Math.abs(signedArea(p)) < rib * rib * areaFactor
            ) {
              continue
            }
            out.push({ poly: p, effOverhang })
          }
          return out
        })
      : cells.map(poly => ({ poly, effOverhang: overhang }))
  const totalCorners = radius > 1e-4 ? filteredCells.reduce((sum, item) => sum + item.poly.length, 0) : 0
  const baseMaxSegs = totalCorners > 0 ? Math.max(3, Math.min(12, Math.floor(2000 / totalCorners))) : 12
  const maxSegs = clampMaxSegsForPanel(
    filteredCells.map(item => item.poly),
    baseMaxSegs,
  )
  return radius > 1e-4
    ? filteredCells.map(item => roundVoronoiCell(item.poly, radius, item.effOverhang, maxSegs))
    : filteredCells.map(item => item.poly)
}

function viewerVoronoiCells(ctx: EvalContext, p: number, v: ViewerVoronoiParams): Pt[][] {
  const { pattern, gradientMode, minPt, maxPt, cell, rib, seed, jitter, overhang, gradient, radius, frame } = v
  const coupleWalls = gradientMode === 'radial' ? v.coupleWalls : undefined
  if (pattern === 'trabecular') return generateTrabecularCells({ ...v, min: minPt, max: maxPt, coupleWalls })
  if (coupleWalls) {
    const { keepOut } = v
    const options = { pattern, minPt, maxPt, cell, rib, seed, jitter, gradient, radius, keepOut, coupleWalls }
    const coupled = emitCoupledRustFloor(ctx, p, options)
    if (coupled) return coupled
  }
  if (v.perimeter > 0 && Math.abs(v.slope) < 1e-6) {
    const cached = cachedPerimeterVoronoiCells(ctx, p, {
      pattern,
      perimeter: v.perimeter,
      minY: v.openBottom ? minPt[1] - rib : minPt[1],
      maxY: maxPt[1],
      cell,
      rib,
      seed,
      jitter,
      overhang,
      gradient,
      gradientMode,
      frame,
      maxSites: v.maxSites,
    })
    if (cached) return perimeterPanelCells(cached, v)
  }
  return standalonePanelCells(ctx, p, v)
}

export function evalViewerVoronoi(node: CallNode, ctx: EvalContext, color: RGBA): Shape2D[] {
  if (isStableProfile(ctx))
    evaluationError(ctx, node.p, 'viewer_voronoi is a viewer mesh extension, not standard OpenSCAD')
  if (ctx.traceHierarchyOnly === true) {
    return [{ dimension: 2, geometry: ctx.kernel.rectangle([1, 1], false), color, entityId: currentEntityId(ctx) }]
  }
  const params = parseViewerVoronoi(node, ctx)
  const { minPt, maxPt, rib, radius, clipOut } = params
  let outCells = viewerVoronoiCells(ctx, node.p, params)

  if (clipOut.length > 0) {
    const bounds = params.coupleWalls && params.gradientMode === 'radial' ? { min: minPt, max: maxPt } : undefined
    outCells = clipCellsAgainstClipOut(outCells, clipOut, rib, radius, bounds)
  }
  if (outCells.length === 0) return []
  return [
    {
      dimension: 2,
      geometry: kernelCall(ctx, node.p, () => ctx.kernel.polygon(outCells, 'NonZero')),
      color: [...color],
      entityId: currentEntityId(ctx),
    },
  ]
}
