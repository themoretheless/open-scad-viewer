import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate.
export const RUNTIME_GEOMETRY_EVIDENCE_V224 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('23673f4d1e798c7b29062de561d838fe0e52accfb40cf649934ff772aa46cb6f', '2026-12-23'),
} as const)
