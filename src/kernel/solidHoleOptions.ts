// Apart from solidHole so that the input fields do not load the geometry modules.
export interface SolidHoleOptions {
  holeKind: 'simple' | 'counterbore' | 'countersink'
  holeDiameter: number
  holeThrough: boolean
  /** Full-diameter depth from the face, head included; ignored for a through hole. */
  holeDepth: number
  holeHeadDiameter: number
  /** Counterbore only: the depth of a countersink follows from its angle. */
  holeHeadDepth: number
  /** Full angle of the countersink cone, degrees. */
  holeHeadAngle: number
  /** Full angle of the drill point below a blind hole, degrees; 180 leaves a flat bottom. */
  holePointAngle: number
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
  holeHeadAngle: 90,
  holePointAngle: 180,
  holeX: 0,
  holeY: 0,
}
