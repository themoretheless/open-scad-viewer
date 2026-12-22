import { generateVoronoiCells, type VoronoiGradientMode, type VoronoiPattern } from '../kernel/geometry/voronoi'
import { kernelCall } from '../parser/expressionEvaluator'
import type { EvalContext } from '../parser/types'
import { bboxOfPoly, type Pt } from './trabecularLattice'

interface CachedPerimeterCell {
  poly: Pt[]
  minX: number
  maxX: number
}

const PERIMETER_CACHE_LIMIT = 16
const voronoiPerimeterCache = new Map<string, CachedPerimeterCell[]>()

export function estimateVoronoiSites(pattern: VoronoiPattern, w: number, h: number, cell: number): number {
  const nx = Math.max(1, Math.ceil(w / cell))
  const ny = Math.max(1, Math.ceil(h / cell))
  if (pattern === 'isogrid') {
    const rows = Math.ceil(h / ((cell * Math.sqrt(3)) / 2)) + 2
    return (nx + 2) * rows * 2
  }
  if (pattern === 'grid' || pattern === 'triangles') return nx * ny
  const rows = Math.max(1, Math.ceil(h / ((cell * Math.sqrt(3)) / 2)))
  return nx * rows
}

function generateTiledDeterministicCells(
  ctx: EvalContext,
  p: number,
  params: {
    pattern: VoronoiPattern
    minX: number
    maxX: number
    minY: number
    maxY: number
    cell: number
    rib: number
    seed: number
    jitter: number
    overhang: number
    gradient: number
    gradientMode: VoronoiGradientMode
    frame: number
  },
): Pt[][] | null {
  const h = params.maxY - params.minY
  const isoRows = Math.ceil(h / ((params.cell * Math.sqrt(3)) / 2)) + 2
  const ny = Math.max(1, Math.ceil(h / params.cell))
  const hexRows = Math.max(1, Math.ceil(h / ((params.cell * Math.sqrt(3)) / 2)))
  const rawMaxCols =
    params.pattern === 'isogrid'
      ? Math.floor(540 / (2 * isoRows)) - 2
      : params.pattern === 'grid' || params.pattern === 'triangles'
        ? Math.floor(540 / ny)
        : Math.floor(540 / hexRows)
  if (rawMaxCols < 4) return null
  const maxCols = rawMaxCols
  const overlapCols = Math.min(3, Math.floor(maxCols / 4))
  const strideCols = Math.max(1, maxCols - 2 * overlapCols)
  const out: Pt[][] = []

  for (let chunk = 0; chunk < 64; chunk++) {
    const startCol = chunk * strideCols
    const tileMinX = params.minX + startCol * params.cell
    const tileMaxX = tileMinX + maxCols * params.cell
    const isLast = tileMaxX >= params.maxX - 1e-6
    const keepMinX = chunk === 0 ? -Infinity : tileMinX + overlapCols * params.cell
    const keepMaxX = isLast ? Infinity : tileMinX + (overlapCols + strideCols) * params.cell

    const chunkCells = kernelCall(ctx, p, () =>
      generateVoronoiCells({
        min: [tileMinX, params.minY],
        max: [tileMaxX, params.maxY],
        pattern: params.pattern,
        cell: params.cell,
        rib: params.rib,
        seed: params.seed,
        jitter: params.jitter,
        overhangAngle: params.overhang > 0 ? params.overhang : null,
        stressGradient: params.gradient,
        gradientMode: params.gradientMode,
        cornerRadius: 0,
        slope: 0,
        frame: params.frame,
        keepOut: [],
        maxSites: 600,
      }),
    )
    for (const poly of chunkCells) {
      if (poly.length < 3) continue
      const cx = poly.reduce((sum, pt) => sum + pt[0], 0) / poly.length
      if (cx >= keepMinX && cx < keepMaxX) out.push(poly)
    }
    if (isLast) break
  }
  return out
}

export function cachedPerimeterVoronoiCells(
  ctx: EvalContext,
  p: number,
  params: {
    pattern: VoronoiPattern
    perimeter: number
    minY: number
    maxY: number
    cell: number
    rib: number
    seed: number
    jitter: number
    overhang: number
    gradient: number
    gradientMode: VoronoiGradientMode
    frame: number
    maxSites: number
  },
): CachedPerimeterCell[] | null {
  const key = [
    params.pattern,
    params.perimeter.toFixed(4),
    params.minY.toFixed(4),
    params.maxY.toFixed(4),
    params.cell.toFixed(4),
    params.rib.toFixed(4),
    params.seed,
    params.jitter.toFixed(4),
    params.overhang.toFixed(4),
    params.gradient.toFixed(4),
    params.gradientMode,
    params.frame.toFixed(4),
    params.maxSites,
  ].join('|')
  const cached = voronoiPerimeterCache.get(key)
  if (cached) return cached

  const pad = Math.max(params.cell * 1.5, 20)
  const minX = -pad
  const maxX = params.perimeter + pad
  const est = estimateVoronoiSites(params.pattern, maxX - minX, params.maxY - params.minY, params.cell)

  let raw: Pt[][] | null
  if (est <= 560) {
    raw = kernelCall(ctx, p, () =>
      generateVoronoiCells({
        min: [minX, params.minY],
        max: [maxX, params.maxY],
        pattern: params.pattern,
        cell: params.cell,
        rib: params.rib,
        seed: params.seed,
        jitter: params.jitter,
        overhangAngle: params.overhang > 0 ? params.overhang : null,
        stressGradient: params.gradient,
        gradientMode: params.gradientMode,
        cornerRadius: 0,
        slope: 0,
        frame: params.frame,
        keepOut: [],
        maxSites: Math.min(600, Math.max(Math.trunc(params.maxSites), 600)),
      }),
    )
  } else if (params.pattern !== 'voronoi' && params.pattern !== 'web') {
    raw = generateTiledDeterministicCells(ctx, p, {
      ...params,
      minX,
      maxX,
    })
  } else {
    return null
  }
  if (raw === null) return null
  const indexed: CachedPerimeterCell[] = raw.map(poly => {
    const bb = bboxOfPoly(poly)
    return { poly, minX: bb.minX, maxX: bb.maxX }
  })
  if (voronoiPerimeterCache.size >= PERIMETER_CACHE_LIMIT) {
    const oldest = voronoiPerimeterCache.keys().next().value
    if (oldest !== undefined) voronoiPerimeterCache.delete(oldest)
  }
  voronoiPerimeterCache.set(key, indexed)
  return indexed
}
