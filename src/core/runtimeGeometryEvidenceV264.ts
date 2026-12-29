import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate. Notices are those of v226.
export const RUNTIME_GEOMETRY_EVIDENCE_V264 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('7f011e4cfb1b8188cc8c42caa3acacc215059b8c83980f3dd66ae747a92f2046', '2026-12-28'),
  rustLockfileSha256: '00ed5887db607dc8c2e87a4cbd8186e0eece103e3083ae938a485e5103ca012e',
} as const)
