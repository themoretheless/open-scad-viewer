import type { NurbsBrep } from './geometry/brep/core'
import { normalizePolygonMesh, type PolygonMesh } from './geometry/polygon'
import { validRepairMesh } from './mainSolidProtocol/results/manifoldRepair'
import { callGeometryRust } from './geometry/kernel'

export interface ArmRadius { edgeId: string; radiusMm: number }
export interface SixArmRequest { model: NurbsBrep; arms: ArmRadius[] }
interface Panel { polygon: number[][]; bounds: number[][]; heightsMm: string[][] }
export interface SixArmPreview {
  schema: 'six-arm-exact-panels/1'
  xyScaleMm: '17325/32768'
  arms: ArmRadius[]
  panels: Panel[]
  handles: number[][]
  midlineRadiusIntervalsMm: number[][][]
}
export function validSixArmPreview(value: unknown, expected: ArmRadius[]): value is SixArmPreview {
  const r = value as Partial<SixArmPreview> | null
  const pair = (p: unknown): p is [number, number] => Array.isArray(p) && p.length === 2 && p.every(Number.isFinite)
  return r?.schema === 'six-arm-exact-panels/1' && r.xyScaleMm === '17325/32768' &&
    expected.length === 6 && Array.isArray(r.arms) && r.arms.length === 6 && r.arms.every((a,i) =>
      a?.edgeId === expected[i]!.edgeId && a.radiusMm === expected[i]!.radiusMm) &&
    Array.isArray(r.handles) && r.handles.length === 3 && r.handles.every(p => pair(p) && p.every(x => x >= 0 && x <= 1)) &&
    Array.isArray(r.midlineRadiusIntervalsMm) && r.midlineRadiusIntervalsMm.length === 3 && r.midlineRadiusIntervalsMm.every(p =>
      Array.isArray(p) && p.length === 2 && p.every(v => pair(v) && v[0] > 0 && v[0] <= v[1])) &&
    Array.isArray(r.panels) && r.panels.length === 19 && r.panels.every(p => Array.isArray(p?.bounds) && p.bounds.length === 2 &&
      p.bounds.every(b => pair(b) && b[0] < b[1]) && Array.isArray(p.polygon) &&
      p.polygon.length >= 3 && p.polygon.every(pair) && Array.isArray(p.heightsMm) &&
      p.heightsMm.length >= 2 && p.heightsMm.every(row => Array.isArray(row) &&
        row.length >= 2 && row.length === p.heightsMm[0]?.length &&
        row.every(z => typeof z === 'string' && /^-?\d+(\/[1-9]\d*)?$/.test(z))))
}
export function previewSixArms(request: SixArmRequest): SixArmPreview {
  const r = callGeometryRust('cad_six_arm_profile_panels', { ...request })
  if (!validSixArmPreview(r, request.arms)) throw Error('Invalid six-arm preview response')
  return r
}

export interface RoofSeam {
  edgeId: string
  faceIds: [string, string]
}

function validRoofSeams(seams: RoofSeam[], model: NurbsBrep): boolean {
  const ids = model.topologyIds
  if (!ids || !Array.isArray(ids.edges) || !Array.isArray(ids.faces) ||
      !Array.isArray(model.faces) || !Array.isArray(model.loops) ||
      !Array.isArray(seams) || seams.length !== 45) return false
  const owners = new Map<string, Set<string>>()
  for (const [index, face] of model.faces.entries()) {
    const faceId = ids.faces[index]
    if (!faceId || !face || !Array.isArray(face.holes)) return false
    for (const loop of [face.outer, ...face.holes]) {
      const wire = model.loops[loop]
      if (!wire || !Array.isArray(wire.coedges)) return false
      for (const use of wire.coedges) {
        const edgeId = ids.edges[use?.edge]
        if (!edgeId) return false
        let faces = owners.get(edgeId)
        if (!faces) owners.set(edgeId, faces = new Set())
        faces.add(faceId)
      }
    }
  }
  const seen = new Set<string>()
  return seams.every(seam => {
    const faces = owners.get(seam?.edgeId)
    if (!faces || seen.has(seam.edgeId)) return false
    seen.add(seam.edgeId)
    return faces.size === 2 && Array.isArray(seam.faceIds) && seam.faceIds.length === 2 &&
      seam.faceIds[0] !== seam.faceIds[1] && seam.faceIds.every(id => faces.has(id))
  })
}

export interface SixArmBody {
  schema: 'six-arm-sewn-body/1'
  arms: ArmRadius[]
  model: NurbsBrep
  roofSeams?: RoofSeam[]
  mesh: PolygonMesh
  lines: [number,number,number][][]
}
export function validSixArmBody(value: unknown, expected: ArmRadius[]): value is SixArmBody {
  const r = value as Partial<SixArmBody> | null
  return r?.schema === 'six-arm-sewn-body/1' && expected.length === 6 &&
    Array.isArray(r.arms) && r.arms.length === 6 && r.arms.every((arm,i) =>
      arm?.edgeId === expected[i]!.edgeId && arm.radiusMm === expected[i]!.radiusMm) &&
    r.model?.bodies?.length === 1 && r.model.shells?.length === 1 && r.model.shells[0]?.closed === true &&
    (r.roofSeams === undefined || validRoofSeams(r.roofSeams, r.model)) &&
    validRepairMesh(r.mesh) && Array.isArray(r.lines) && r.lines.length > 0 &&
    r.lines.length === r.model.edges?.length && r.lines.every(line => Array.isArray(line) &&
      line.length >= 2 && line.every(p => Array.isArray(p) && p.length === 3 && p.every(Number.isFinite)))
}
export function buildSixArmBody(request: SixArmRequest): SixArmBody {
  const r = callGeometryRust('cad_six_arm_profile_panels', {...request, sewnBody:true})
  if (!validSixArmBody(r,request.arms)) throw Error('Invalid sewn corner response')
  normalizePolygonMesh(r.mesh)
  return r
}

export interface SeamCheck {
  edgeId: string
  positionPassed: boolean
  normalPassed: boolean
  curvaturePassed: boolean
  positionMm: number
  normal: number
  curvaturePerMm: number
}
export interface SixArmCheck { seams: SeamCheck[] }

export function validSixArmCheck(value: unknown, expected: string[]): value is SixArmCheck {
  const rows = (value as Partial<SixArmCheck> | null)?.seams
  if (!Array.isArray(rows) || rows.length !== 45 || expected.length !== rows.length) return false
  const remaining = new Set(expected)
  return rows.every(row => row && remaining.delete(row.edgeId) &&
    [row.positionPassed, row.normalPassed, row.curvaturePassed].every(v => typeof v === 'boolean') &&
    [row.positionMm, row.normal, row.curvaturePerMm].every(v => Number.isFinite(v) && v >= 0))
}

export function checkSixArmSeams(model: NurbsBrep, edgeIds: string[]): SixArmCheck {
  const result = callGeometryRust('cad_six_arm_seam_check', { model })
  if (!validSixArmCheck(result, edgeIds)) throw Error('Invalid six-arm seam report')
  return result
}
