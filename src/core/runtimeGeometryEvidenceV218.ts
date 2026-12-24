import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate.
export const RUNTIME_GEOMETRY_EVIDENCE_V218 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('691ae5b9cece98a5e10bee2dce4aa0ea3adecee960d475ec95569f72af4bb8b8', '2026-12-22'),
} as const)
