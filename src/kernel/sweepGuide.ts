import { callGeometryRust } from './geometry/kernel'
import type { NurbsCurve } from './nurbsCurve'

type Vec3 = [number, number, number]
const GUIDE_PROBLEMS = ['open', 'start', 'short', 'near', 'back', 'seam', 'sharp'] as const
export type SweepGuideProblem = (typeof GUIDE_PROBLEMS)[number]
/** Why a guide cannot lead the profile, how far along the path and where. */
export interface SweepGuideFailure {
  kind: SweepGuideProblem
  /** Travelled part of the path, 0 to 1. */
  part: number
  gapMm: number
  at: Vec3
}
/** What the guide did to an accepted sweep. */
export interface SweepGuideReport {
  stations: number
  nearestMm: number
  farthestMm: number
  /** Largest measured distance between a wall and the guided profile halfway between two stations. */
  deviationMm: number
}
/** The place travels in the message, because only text and field survive the way out of the worker. */
export class SweepGuideError extends Error {
  constructor(failure: SweepGuideFailure) {
    super(`SWEEP_GUIDE:${JSON.stringify(failure)}`)
    this.name = 'SweepGuideError'
  }
}
export function sweepGuideFailure(message: string): SweepGuideFailure | null {
  const start = message.indexOf('SWEEP_GUIDE:')
  if (start < 0) return null
  try {
    const value = JSON.parse(message.slice(start + 12)) as SweepGuideFailure
    return GUIDE_PROBLEMS.includes(value.kind) && [value.part, value.gapMm, ...value.at].every(Number.isFinite)
      ? value
      : null
  } catch {
    return null
  }
}
export interface GuidedStations {
  directions: Vec3[]
  distances: number[]
  deviation: number
  problem: { kind: SweepGuideProblem; station: number; at: Vec3; gap: number } | null
}
/** Places where the guide crosses the planes normal to the path, one for each station. */
export const guideSweepStations = (request: {
  guide: NurbsCurve
  origins: Vec3[]
  tangents: Vec3[]
  closed: boolean
  radius: number
  scaled: boolean
  tolerance: number
}): GuidedStations => callGeometryRust('cad_sweep_guide', request)

const TEXT: Record<SweepGuideProblem, [string, string]> = {
  open: [
    'Путь замкнут, а направляющая нет. Замкните её или выберите другую.',
    'The path is closed but the guide is not. Close it or choose another one.',
  ],
  start: [
    'Направляющая не проходит через плоскость профиля в начале пути: до плоскости {gap} мм. Продлите её до этой плоскости.',
    'The guide does not cross the plane of the profile at the start of the path: it stops {gap} mm away. Extend it to that plane.',
  ],
  short: [
    'Направляющая кончается раньше пути, на {part} % его длины. Продлите её или укоротите путь.',
    'The guide ends before the path, at {part} % of its length. Extend it or shorten the path.',
  ],
  near: [
    'На {part} % пути направляющая подходит к нему вплотную, и профиль не знает, куда повернуться. Отведите её в сторону.',
    'At {part} % of the path the guide comes right up to it, so the profile has no way to face. Move it aside.',
  ],
  back: [
    'На {part} % пути направляющая идёт назад: она лежит дальше центра его изгиба. Приблизьте её к пути.',
    'At {part} % of the path the guide runs backwards: it lies beyond the centre of the bend. Bring it closer to the path.',
  ],
  seam: [
    'Обойдя замкнутый путь, направляющая не вернулась в начало: осталось {gap} мм. Направляющая должна обходить путь один раз.',
    'After one turn of the closed path the guide does not come back to its start: {gap} mm are left. It must go round once.',
  ],
  sharp: [
    'На {part} % пути направляющая поворачивает профиль слишком резко. Сгладьте её или ослабьте точность гладкого пути.',
    'At {part} % of the path the guide turns the profile too sharply. Smooth it or loosen the smooth path tolerance.',
  ],
}
export function sweepGuideText(failure: SweepGuideFailure, ru: boolean): string {
  const number = (value: number, digits: number) => {
    const text = String(Number(value.toFixed(digits)))
    return ru ? text.replace('.', ',') : text
  }
  return TEXT[failure.kind][ru ? 0 : 1]
    .replace('{part}', number(failure.part * 100, 0))
    .replace('{gap}', number(failure.gapMm, 3))
}
