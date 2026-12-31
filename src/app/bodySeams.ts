import type { FaceSeam } from '../kernel/geometry/brep/faceSeams'

export const SEAM_COLORS: Readonly<Record<FaceSeam['continuity'], string>> = {
  none: '#ff647c',
  G0: '#f5b942',
  G1: '#4aa3ff',
  G2: '#4ccf8a',
}
/** Without the edges that are sharp on purpose: a body mostly consists of them. */
export const shownSeams = (seams: readonly FaceSeam[], sharpDeg: number): FaceSeam[] =>
  seams.filter(seam => seam.continuity !== 'G0' || !(seam.maxAngleDeg > sharpDeg))
