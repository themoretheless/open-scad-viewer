import { isMeshToolFact, type MeshToolResult } from '../../meshToolOptions'
import type { MainSolidExpectation } from '../../mainSolidProtocol'
import { validRepairMesh } from './manifoldRepair'

/** How many shapes each tool returns; a tool that is not listed returns one. */
const MESH_COUNT: Record<string, number> = { inspect: 0, section: 0, projection: 0, compare: 0, cut: 2, split: 2 }

export function validMeshToolResult(job: Extract<MainSolidExpectation, { kind: 'meshTool' }>, value: unknown): boolean {
  const result = value as MeshToolResult
  return (
    Array.isArray(result?.meshes) &&
    result.meshes.length === (MESH_COUNT[job.tool] ?? 1) &&
    result.meshes.every(
      mesh =>
        validRepairMesh(mesh) &&
        (mesh.uv === undefined || (mesh.uv.length * 3 === mesh.positions.length * 2 && mesh.uv.every(Number.isFinite))),
    ) &&
    !!result.facts &&
    Object.entries(result.facts).every(([key, fact]) => isMeshToolFact(key) && Number.isFinite(fact))
  )
}
