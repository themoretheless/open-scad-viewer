import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate. Notices are those of v226.
export const RUNTIME_GEOMETRY_EVIDENCE_V270 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('305c549a56c27c0a58e9530e725571260c9a10c0657e50ed54e8cec30487577b', '2026-12-31'),
  rustLockfileSha256: '00ed5887db607dc8c2e87a4cbd8186e0eece103e3083ae938a485e5103ca012e',
} as const)
