import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate. Notices and lockfiles are those of v226.
export const RUNTIME_GEOMETRY_EVIDENCE_V232 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('bba94a3c8a3657cb5e7a3944bdcce70ad0c4b7e0cd17fc293bc340b92c1dc97c', '2026-12-24'),
} as const)
