import { invert, type Mat4 } from '../kernel/geometry/math3d'
import type { GMesh } from './types'

export type TransformEasing = 'linear' | 'easeInOut' | 'easeOut'

export interface MeshTransformSelector {
  readonly color?: readonly [number, number, number]
  readonly colorTolerance?: number
  readonly minX?: number
  readonly maxX?: number
  readonly minY?: number
  readonly maxY?: number
  readonly minZ?: number
  readonly maxZ?: number
}

export interface MeshTransformAnimationSpec {
  readonly indices?: readonly number[]
  readonly selector?: MeshTransformSelector
  readonly pivot?: readonly [number, number, number] | 'auto'
  readonly axis?: readonly [number, number, number]
  readonly fromDeg?: number
  readonly toDeg?: number
  readonly translateFrom?: readonly [number, number, number]
  readonly translateTo?: readonly [number, number, number]
  readonly scaleFrom?: readonly [number, number, number] | number
  readonly scaleTo?: readonly [number, number, number] | number
  readonly durationMs?: number
  readonly delayMs?: number
  readonly easing?: TransformEasing
}

export interface ActiveMeshTransformAnimation {
  readonly mesh: GMesh
  readonly baseTransform: Mat4
  readonly pivot: readonly [number, number, number]
  readonly axis: readonly [number, number, number]
  readonly fromDeg: number
  readonly toDeg: number
  readonly translateFrom: readonly [number, number, number]
  readonly translateTo: readonly [number, number, number]
  readonly scaleFrom: readonly [number, number, number]
  readonly scaleTo: readonly [number, number, number]
  readonly startTime: number
  readonly delayMs: number
  readonly durationMs: number
  readonly easing: TransformEasing
}

function easeProgress(t: number, easing: TransformEasing): number {
  if (easing === 'linear') return t
  if (easing === 'easeOut') {
    const inv = 1 - t
    return 1 - inv * inv * inv
  }
  return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2
}

function normalizeAxis(raw?: readonly [number, number, number]): readonly [number, number, number] {
  const x = raw?.[0] ?? 0
  const y = raw?.[1] ?? 1
  const z = raw?.[2] ?? 0
  const len = Math.hypot(x, y, z)
  return len > 1e-9 ? [x / len, y / len, z / len] : [0, 1, 0]
}

function clampScaleAxis(value: number): number {
  if (!Number.isFinite(value)) return 1
  if (Math.abs(value) < 1e-4) return value < 0 ? -1e-4 : 1e-4
  return value
}

function normalizeScale(raw?: readonly [number, number, number] | number): readonly [number, number, number] {
  if (typeof raw === 'number') {
    const s = clampScaleAxis(raw)
    return [s, s, s]
  }
  if (Array.isArray(raw)) {
    return [clampScaleAxis(raw[0] ?? 1), clampScaleAxis(raw[1] ?? 1), clampScaleAxis(raw[2] ?? 1)]
  }
  return [1, 1, 1]
}

function multiplyRowMajor(a: Mat4, b: Mat4): Mat4 {
  const out = new Float32Array(16)
  for (let row = 0; row < 4; row++) {
    const r = row * 4
    const a0 = a[r]!
    const a1 = a[r + 1]!
    const a2 = a[r + 2]!
    const a3 = a[r + 3]!
    for (let col = 0; col < 4; col++) {
      out[r + col] = a0 * b[col]! + a1 * b[4 + col]! + a2 * b[8 + col]! + a3 * b[12 + col]!
    }
  }
  return out
}

function buildPivotTransform(
  pivot: readonly [number, number, number],
  axis: readonly [number, number, number],
  angleRad: number,
  translation: readonly [number, number, number],
  scale: readonly [number, number, number],
): Mat4 {
  const [ux, uy, uz] = axis
  const c = Math.cos(angleRad)
  const s = Math.sin(angleRad)
  const k = 1 - c
  const [sx, sy, sz] = scale
  const r00 = (c + ux * ux * k) * sx
  const r01 = (ux * uy * k - uz * s) * sy
  const r02 = (ux * uz * k + uy * s) * sz
  const r10 = (uy * ux * k + uz * s) * sx
  const r11 = (c + uy * uy * k) * sy
  const r12 = (uy * uz * k - ux * s) * sz
  const r20 = (uz * ux * k - uy * s) * sx
  const r21 = (uz * uy * k + ux * s) * sy
  const r22 = (c + uz * uz * k) * sz
  const [px, py, pz] = pivot
  const m = new Float32Array(16)
  m[0] = r00
  m[1] = r01
  m[2] = r02
  m[3] = px + translation[0] - (r00 * px + r01 * py + r02 * pz)
  m[4] = r10
  m[5] = r11
  m[6] = r12
  m[7] = py + translation[1] - (r10 * px + r11 * py + r12 * pz)
  m[8] = r20
  m[9] = r21
  m[10] = r22
  m[11] = pz + translation[2] - (r20 * px + r21 * py + r22 * pz)
  m[15] = 1
  return m
}

export function selectAnimatedMeshIndices(meshes: readonly GMesh[], spec: MeshTransformAnimationSpec): number[] {
  if (Array.isArray(spec.indices) && spec.indices.length > 0) {
    return spec.indices.filter(i => Number.isInteger(i) && i >= 0 && i < meshes.length)
  }
  const sel = spec.selector
  if (!sel) return []
  const tol = sel.colorTolerance ?? 0.05
  const matched: number[] = []
  for (let i = 0; i < meshes.length; i++) {
    const mesh = meshes[i]!
    if (sel.color) {
      if (
        Math.abs(mesh.color[0] - sel.color[0]) > tol ||
        Math.abs(mesh.color[1] - sel.color[1]) > tol ||
        Math.abs(mesh.color[2] - sel.color[2]) > tol
      ) {
        continue
      }
    }
    const [cx, cy, cz] = mesh.worldBounds.center
    if (sel.minX !== undefined && cx < sel.minX) continue
    if (sel.maxX !== undefined && cx > sel.maxX) continue
    if (sel.minY !== undefined && cy < sel.minY) continue
    if (sel.maxY !== undefined && cy > sel.maxY) continue
    if (sel.minZ !== undefined && cz < sel.minZ) continue
    if (sel.maxZ !== undefined && cz > sel.maxZ) continue
    matched.push(i)
  }
  return matched
}

export function createTransformAnimationEntries(
  meshes: readonly GMesh[],
  spec: MeshTransformAnimationSpec,
  now: number,
): ActiveMeshTransformAnimation[] {
  const indices = selectAnimatedMeshIndices(meshes, spec)
  if (!indices.length) return []
  const axis = normalizeAxis(spec.axis)
  const hasMoveOrScale = spec.translateTo !== undefined || spec.scaleTo !== undefined
  const fromDeg = Number.isFinite(spec.fromDeg) ? spec.fromDeg! : 0
  const toDeg = Number.isFinite(spec.toDeg) ? spec.toDeg! : hasMoveOrScale ? 0 : 180
  const translateFrom: readonly [number, number, number] = spec.translateFrom ?? [0, 0, 0]
  const translateTo: readonly [number, number, number] = spec.translateTo ?? [0, 0, 0]
  const scaleFrom = normalizeScale(spec.scaleFrom)
  const scaleTo = normalizeScale(spec.scaleTo)
  const durationMs = Math.max(1, Number.isFinite(spec.durationMs) ? spec.durationMs! : 1_000)
  const delayMs = Math.max(0, Number.isFinite(spec.delayMs) ? spec.delayMs! : 0)
  const easing: TransformEasing =
    spec.easing === 'linear' || spec.easing === 'easeOut' ? spec.easing : 'easeInOut'
  return indices.map(i => {
    const mesh = meshes[i]!
    const pivot: readonly [number, number, number] =
      spec.pivot && spec.pivot !== 'auto'
        ? [spec.pivot[0], spec.pivot[1], spec.pivot[2]]
        : [mesh.worldBounds.center[0], mesh.worldBounds.center[1], mesh.worldBounds.center[2]]
    return {
      mesh,
      baseTransform: new Float32Array(mesh.transform),
      pivot,
      axis,
      fromDeg,
      toDeg,
      translateFrom,
      translateTo,
      scaleFrom,
      scaleTo,
      startTime: now,
      delayMs,
      durationMs,
      easing,
    }
  })
}

export function sampleTransformAnimation(
  anim: ActiveMeshTransformAnimation,
  now: number,
): { transform: Mat4; inverseTransform: Mat4; done: boolean } {
  const elapsed = now - anim.startTime - anim.delayMs
  const rawT = Math.min(1, Math.max(0, elapsed / anim.durationMs))
  const u = easeProgress(rawT, anim.easing)
  const angleRad = ((anim.fromDeg + (anim.toDeg - anim.fromDeg) * u) * Math.PI) / 180
  const translation: readonly [number, number, number] = [
    anim.translateFrom[0] + (anim.translateTo[0] - anim.translateFrom[0]) * u,
    anim.translateFrom[1] + (anim.translateTo[1] - anim.translateFrom[1]) * u,
    anim.translateFrom[2] + (anim.translateTo[2] - anim.translateFrom[2]) * u,
  ]
  const scale: readonly [number, number, number] = [
    clampScaleAxis(anim.scaleFrom[0] + (anim.scaleTo[0] - anim.scaleFrom[0]) * u),
    clampScaleAxis(anim.scaleFrom[1] + (anim.scaleTo[1] - anim.scaleFrom[1]) * u),
    clampScaleAxis(anim.scaleFrom[2] + (anim.scaleTo[2] - anim.scaleFrom[2]) * u),
  ]
  const animMat = buildPivotTransform(anim.pivot, anim.axis, angleRad, translation, scale)
  const transform = multiplyRowMajor(animMat, anim.baseTransform)
  return { transform, inverseTransform: invert(transform), done: rawT >= 1 }
}

function fmtNum(v: number): string {
  return Number.isInteger(v) ? String(v) : String(Number(v.toFixed(2)))
}

function fmtVec(v: readonly [number, number, number]): string {
  const uniform = Math.abs(v[0] - v[1]) < 1e-4 && Math.abs(v[1] - v[2]) < 1e-4
  return uniform ? fmtNum(v[0]) : `[${v.map(fmtNum).join(',')}]`
}

export function summarizeTransformAnimation(spec: MeshTransformAnimationSpec): string {
  const parts: string[] = []
  const hasMoveOrScale = spec.translateTo !== undefined || spec.scaleTo !== undefined
  const fromDeg = Number.isFinite(spec.fromDeg) ? spec.fromDeg! : 0
  const toDeg = Number.isFinite(spec.toDeg) ? spec.toDeg! : hasMoveOrScale ? 0 : 180
  if (Math.abs(toDeg - fromDeg) > 1e-4) {
    const axis = normalizeAxis(spec.axis)
    const axisLabel =
      Math.abs(axis[0] - 1) < 1e-3
        ? 'X'
        : Math.abs(axis[1] - 1) < 1e-3
          ? 'Y'
          : Math.abs(axis[2] - 1) < 1e-3
            ? 'Z'
            : `[${axis.map(fmtNum).join(',')}]`
    parts.push(`rot ${axisLabel} ${fmtNum(fromDeg)}°→${fmtNum(toDeg)}°`)
  }
  const tFrom: readonly [number, number, number] = spec.translateFrom ?? [0, 0, 0]
  const tTo: readonly [number, number, number] = spec.translateTo ?? [0, 0, 0]
  if (
    Math.abs(tTo[0] - tFrom[0]) > 1e-4 ||
    Math.abs(tTo[1] - tFrom[1]) > 1e-4 ||
    Math.abs(tTo[2] - tFrom[2]) > 1e-4
  ) {
    const delta: readonly [number, number, number] = [tTo[0] - tFrom[0], tTo[1] - tFrom[1], tTo[2] - tFrom[2]]
    parts.push(`move Δ[${delta.map(fmtNum).join(',')}]`)
  }
  const sFrom = normalizeScale(spec.scaleFrom)
  const sTo = normalizeScale(spec.scaleTo)
  if (
    Math.abs(sTo[0] - sFrom[0]) > 1e-4 ||
    Math.abs(sTo[1] - sFrom[1]) > 1e-4 ||
    Math.abs(sTo[2] - sFrom[2]) > 1e-4
  ) {
    parts.push(`scale ${fmtVec(sFrom)}→${fmtVec(sTo)}`)
  }
  const durationSec = Math.max(0.001, (Number.isFinite(spec.durationMs) ? spec.durationMs! : 1_000) / 1000)
  parts.push(`${Number(durationSec.toFixed(1))}s`)
  return parts.join(' · ')
}
