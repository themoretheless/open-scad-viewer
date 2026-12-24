import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate.
export const RUNTIME_GEOMETRY_EVIDENCE_V225 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('3a44ea7caf157850592c3402799978fa8312971fe947fbfa51e25364aa75fc1d', '2026-12-23'),
} as const)
