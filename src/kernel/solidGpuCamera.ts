import type { OrbitCamera } from '../app/directModelingTools'

export interface SolidGpuView {
  camera: OrbitCamera
  /** SVG viewBox: left, top, size (square). */
  viewBox: [number, number, number]
}

/** Rotation rows reproduce projectDirectPoint: x' = x cy + y sy; y' = (x sy - y cy) sp - z cp; z' = (x sy - y cy) cp + z sp. */
export function solidRotationColumns(camera: OrbitCamera, out?: Float32Array): Float32Array {
  const cy = Math.cos(camera.yaw),
    sy = Math.sin(camera.yaw),
    cp = Math.cos(camera.pitch),
    sp = Math.sin(camera.pitch)
  // mat3x3 in WGSL is column-major with 16-byte column stride.
  const target = out ?? new Float32Array(12)
  target[0] = cy
  target[1] = sy * sp
  target[2] = sy * cp
  target[3] = 0
  target[4] = sy
  target[5] = -cy * sp
  target[6] = -cy * cp
  target[7] = 0
  target[8] = 0
  target[9] = -cp
  target[10] = sp
  target[11] = 0
  return target
}

export function isSolidGpuSupported(): boolean {
  return typeof navigator !== 'undefined' && 'gpu' in navigator && !!navigator.gpu
}
