import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate. Notices and lockfiles are those of v226.
export const RUNTIME_GEOMETRY_EVIDENCE_V261 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('b4f4aadad7acf74aff46c78c9e0d38d0c03c211e007fa238096c74c1490fb954', '2026-12-28'),
} as const)
