import type { PolygonMesh } from './geometry/polygon'

export const MESH_TOOLS = [
  'inspect',
  'section',
  'projection',
  'compare',
  'cut',
  'split',
  'repair',
  'decimate',
  'simplifyCoplanar',
  'refine',
  'hull',
  'offset',
  'shell',
] as const
export type MeshToolName = (typeof MESH_TOOLS)[number]

export interface MeshToolRequest {
  tool: MeshToolName
  /** Percent of triangles, refinement levels, distance, tolerance or plane position in mm, by tool. */
  value: number
  /** Normal of the section or cut plane, or direction of the projection. */
  axis: 'x' | 'y' | 'z'
}

export type MeshToolFacts = Partial<Record<keyof typeof FACT_LABELS, number>>
export interface MeshToolResult {
  /** Shapes that replace the source; none when the tool only measures. */
  meshes: PolygonMesh[]
  facts: MeshToolFacts
}

/** The number each tool needs: start value and limits. Tools without a number are left out. */
export const MESH_TOOL_VALUES: Partial<
  Record<MeshToolName, { start: number; min?: number; max?: number; step: number; ru: string; en: string }>
> = {
  section: { start: 0, step: 1, ru: 'Положение, мм', en: 'Position, mm' },
  cut: { start: 0, step: 1, ru: 'Положение, мм', en: 'Position, mm' },
  repair: { start: 0, min: 0, max: 1, step: 0.001, ru: 'Сварить вершины ближе, мм', en: 'Weld vertices within, mm' },
  decimate: { start: 50, min: 1, max: 100, step: 5, ru: 'Оставить треугольников, %', en: 'Triangles to keep, %' },
  refine: { start: 1, min: 1, max: 3, step: 1, ru: 'Уровни', en: 'Levels' },
  offset: { start: 0.5, step: 0.1, ru: 'Расстояние, мм', en: 'Distance, mm' },
  shell: { start: 1, min: 0.001, step: 0.1, ru: 'Толщина, мм', en: 'Thickness, mm' },
}

export const MESH_TOOL_LABELS: Record<MeshToolName, { ru: string; en: string }> = {
  inspect: { ru: 'Измерить меш', en: 'Measure mesh' },
  section: { ru: 'Сечение плоскостью', en: 'Plane section' },
  projection: { ru: 'Контур проекции', en: 'Projection outline' },
  compare: { ru: 'Сравнить с объектом', en: 'Compare with object' },
  cut: { ru: 'Разрезать плоскостью', en: 'Cut by plane' },
  split: { ru: 'Разрезать другим объектом', en: 'Split by another object' },
  repair: { ru: 'Сварить и починить', en: 'Weld and repair' },
  decimate: { ru: 'Упростить', en: 'Simplify' },
  simplifyCoplanar: { ru: 'Объединить плоские грани', en: 'Merge flat faces' },
  refine: { ru: 'Сгладить (Loop)', en: 'Smooth (Loop)' },
  hull: { ru: 'Выпуклая оболочка', en: 'Convex hull' },
  offset: { ru: 'Сместить поверхность', en: 'Offset surface' },
  shell: { ru: 'Сделать полым', en: 'Hollow out' },
}

const FACT_LABELS = {
  trianglesBefore: { ru: 'треугольников было', en: 'triangles before' },
  trianglesAfter: { ru: 'треугольников стало', en: 'triangles after' },
  maxDistance: { ru: 'наибольшее измеренное отклонение, мм', en: 'largest measured deviation, mm' },
  rmsDistance: { ru: 'среднеквадратичное отклонение, мм', en: 'RMS deviation, mm' },
  areaDelta: { ru: 'разница площади, мм²', en: 'area difference, mm²' },
  volumeDelta: { ru: 'разница объёма, мм³', en: 'volume difference, mm³' },
  volume: { ru: 'объём был, мм³', en: 'volume before, mm³' },
  outsideVolume: { ru: 'часть снаружи, мм³', en: 'part outside, mm³' },
  insideVolume: { ru: 'часть внутри, мм³', en: 'part inside, mm³' },
  volumeLoss: { ru: 'потеря объёма, мм³', en: 'volume lost, mm³' },
  contours: { ru: 'контуров', en: 'contours' },
  holes: { ru: 'из них отверстий', en: 'of them holes' },
  area: { ru: 'площадь сечения, мм²', en: 'section area, mm²' },
  outlineArea: { ru: 'площадь проекции, мм²', en: 'projected area, mm²' },
  perimeter: { ru: 'периметр, мм', en: 'perimeter, mm' },
  weldedVertices: { ru: 'сварено вершин', en: 'welded vertices' },
  removedTriangles: { ru: 'удалено лишних треугольников', en: 'surplus triangles removed' },
  flippedTriangles: { ru: 'перевёрнуто треугольников', en: 'triangles turned over' },
  filledHoles: { ru: 'закрыто отверстий', en: 'holes filled' },
  refusedHoles: { ru: 'осталось открытых отверстий', en: 'holes left open' },
  minQuality: { ru: 'худшее качество треугольника (0–1)', en: 'worst triangle quality (0–1)' },
  meanQuality: { ru: 'среднее качество', en: 'mean quality' },
  degenerate: { ru: 'вырожденных треугольников', en: 'degenerate triangles' },
  sharpEdges: { ru: 'острых рёбер', en: 'sharp edges' },
  flatRegions: { ru: 'плоских участков', en: 'flat regions' },
  boxX: { ru: 'габарит 1, мм', en: 'box side 1, mm' },
  boxY: { ru: 'габарит 2, мм', en: 'box side 2, mm' },
  boxZ: { ru: 'габарит 3, мм', en: 'box side 3, mm' },
}

/** Tools that take a second object. */
export const needsOtherObject = (tool: MeshToolName) => tool === 'compare' || tool === 'split'

export const isMeshToolFact = (key: string) => Object.hasOwn(FACT_LABELS, key)

/** Middle of the points along an axis, rounded to a hundredth of a millimetre. */
export function middleAlong(positions: ArrayLike<number>, axis: MeshToolRequest['axis']): number {
  let low = Infinity,
    high = -Infinity
  for (let i = 'xyz'.indexOf(axis); i < positions.length; i += 3) {
    low = Math.min(low, positions[i]!)
    high = Math.max(high, positions[i]!)
  }
  return low <= high ? Math.round((low + high) * 50) / 100 : 0
}

/** Refuses a value the tool cannot take, before any work starts. */
export function checkMeshToolRequest(request: MeshToolRequest): void {
  const limits = MESH_TOOL_VALUES[request.tool]
  if (!limits) return
  const { value } = request
  const whole = request.tool !== 'refine' || Number.isInteger(value)
  if (!Number.isFinite(value) || !whole || value < (limits.min ?? -1e6) || value > (limits.max ?? 1e6))
    throw new Error(`${limits.en}: value is out of range.`)
}

export function formatMeshToolNotice(tool: MeshToolName, facts: MeshToolFacts, locale: 'ru' | 'en'): string {
  const rows = (Object.keys(FACT_LABELS) as (keyof typeof FACT_LABELS)[]).flatMap(key => {
    const value = facts[key]
    return value === undefined ? [] : [`${FACT_LABELS[key][locale]}: ${Number(value.toPrecision(5))}`]
  })
  return `${MESH_TOOL_LABELS[tool][locale]}. ${rows.join('; ')}.`
}
