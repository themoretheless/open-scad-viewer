import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate. Notices are those of v226.
export const RUNTIME_GEOMETRY_EVIDENCE_V267 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('55ae9083421a8c1ea8b7793bec28aed27bea427ec58e9c212eb6d01a91004522', '2026-12-30'),
  rustLockfileSha256: '00ed5887db607dc8c2e87a4cbd8186e0eece103e3083ae938a485e5103ca012e',
} as const)
