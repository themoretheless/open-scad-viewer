import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate. Notices are those of v226.
export const RUNTIME_GEOMETRY_EVIDENCE_V265 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('0001ba42c79221d846ce87202f4ba76c20c48c207d44fb2f0a5a642b68a471ed', '2026-12-29'),
  rustLockfileSha256: '00ed5887db607dc8c2e87a4cbd8186e0eece103e3083ae938a485e5103ca012e',
} as const)
