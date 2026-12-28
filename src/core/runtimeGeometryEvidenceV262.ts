import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate. Notices and lockfiles are those of v226.
export const RUNTIME_GEOMETRY_EVIDENCE_V262 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('162c74b31141a496fa8af3313d8567b4d5ed205165dad795910e9450b5c56211', '2026-12-28'),
} as const)
