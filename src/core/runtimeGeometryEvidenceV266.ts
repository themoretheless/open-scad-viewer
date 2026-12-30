import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate. Notices are those of v226.
export const RUNTIME_GEOMETRY_EVIDENCE_V266 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('438aeb08dc330ae99de2d6cae9959240611aebd808b5024511c093d345c62ec3', '2026-12-29'),
  rustLockfileSha256: '00ed5887db607dc8c2e87a4cbd8186e0eece103e3083ae938a485e5103ca012e',
} as const)
