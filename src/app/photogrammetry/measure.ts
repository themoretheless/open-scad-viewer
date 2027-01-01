type Vector3 = readonly [number, number, number]

/** Flat coordinates and corner indices, three numbers per vertex and per triangle. */
export interface PhotoMesh {
  positions: Float64Array | Float32Array
  triangles: Uint32Array
}

/** `scale * rotation * p + translation` */
export interface PhotoPose {
  scale: number
  rotation: number[][]
  translation: number[]
}

export interface PhotoCompareOptions {
  /** 'rigid' keeps the size of the surface, 'similarity' also finds its scale. */
  fit: 'none' | 'rigid' | 'similarity'
  /** Pose to start from, or the pose itself without a fit. */
  start?: PhotoPose
  /** At least three marked points that belong together, instead of `start`. */
  startPoints?: { surface: Vector3[]; reference: Vector3[] }
  /** For `withinTolerance`, in units of the reference. Without it everything counts. */
  tolerance?: number
}

/** Only 'reliable' is a success. */
export type PhotoFitStatus =
  'not-fitted' | 'reliable' | 'unchecked' | 'ambiguous' | 'poor' | 'scale-at-limit' | 'not-converged'

export interface PhotoDeviation {
  samples: number
  mean: number
  median: number
  p95: number
  maximum: number
  withinTolerance: number
  rms: number
  /** Mean signed distance, positive outside of the other mesh. */
  bias: number
}

/** All distances are in units of the reference. */
export interface PhotoComparison {
  fit: {
    status: PhotoFitStatus
    /** From the surface to the reference. */
    transform: PhotoPose
    iterations: number
    rms: number
    /** These three are null without a fit. */
    inlierRms: number | null
    outlierShare: number | null
    missingShare: number | null
    freeMotions: number
    otherPoses: number
    keptStart: boolean
  }
  /** Accuracy. */
  surfaceToReference: PhotoDeviation
  /** Completeness: parts the surface lacks have large distances. */
  referenceToSurface: PhotoDeviation
}

export interface PhotoKnownDistance {
  from: Vector3
  to: Vector3
  /** Measured length. */
  distance: number
  /** Expected error relative to the other distances, 1 when left out. */
  deviation?: number
}

export interface PhotoScaleEstimate {
  /** Measured length per length in the reconstruction. */
  scale: number
  /** Null for a single distance, which nothing checks. */
  standardError: number | null
  residuals: number[]
  rmsResidual: number
  /** Index of a distance that disagrees with all the others. */
  suspect: number | null
}

/** Positions as f64 and then triangles as u32, in two parts that need no extra copy. */
export function photoMeshBytes(mesh: PhotoMesh): [Uint8Array, Uint8Array] {
  if (!mesh.triangles.length || mesh.positions.length % 3 || mesh.triangles.length % 3) {
    throw new Error('A mesh needs three numbers per vertex and per triangle')
  }
  const positions = mesh.positions instanceof Float64Array ? mesh.positions : Float64Array.from(mesh.positions)
  return [positions, mesh.triangles].map(part => new Uint8Array(part.buffer, part.byteOffset, part.byteLength)) as [
    Uint8Array,
    Uint8Array,
  ]
}
