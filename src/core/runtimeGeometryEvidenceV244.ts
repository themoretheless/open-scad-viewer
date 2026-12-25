import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate. Notices and lockfiles are those of v226.
export const RUNTIME_GEOMETRY_EVIDENCE_V244 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('1e67189fc2ea2261fe182bb034d9524e3f4c737d9da280554fc978aeaad3f5c7', '2026-12-25'),
} as const)
