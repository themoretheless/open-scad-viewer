// Apart from solidHole so that the input fields do not load the geometry modules.
export interface SolidHoleOptions {
  holeKind: 'simple' | 'counterbore'
  holeDiameter: number
  holeThrough: boolean
  /** Full depth from the face, counterbore included; ignored for a through hole. */
  holeDepth: number
  holeHeadDiameter: number
  holeHeadDepth: number
  /** Offset of the axis from the middle of the face: model X and Y on a level face, else horizontal and vertical. */
  holeX: number
  holeY: number
}
export const HOLE_DEFAULTS: Readonly<SolidHoleOptions> = {
  holeKind: 'simple',
  holeDiameter: 5,
  holeThrough: true,
  holeDepth: 10,
  holeHeadDiameter: 10,
  holeHeadDepth: 3,
  holeX: 0,
  holeY: 0,
}
