import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate. Notices and lockfiles are those of v226.
export const RUNTIME_GEOMETRY_EVIDENCE_V254 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('e0e0d323bb768d64c2be9a72e80af1ca720f9cd90dc22edee4b6e30fed8160f6', '2026-12-26'),
} as const)
