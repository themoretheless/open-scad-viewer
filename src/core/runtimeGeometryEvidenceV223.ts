import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate.
export const RUNTIME_GEOMETRY_EVIDENCE_V223 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('f3720d226a522c6a1a3fd13ede734b900af6453f2b6a87281df64d61ada202c2', '2026-12-23'),
} as const)
