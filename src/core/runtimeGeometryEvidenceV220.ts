import { runtimeApiEvidence } from './runtimeApiEvidence'
import { RUNTIME_GEOMETRY_EVIDENCE_V226 } from './runtimeGeometryEvidenceV226'

// Finite exact-artifact API baseline, broader qualification separate.
export const RUNTIME_GEOMETRY_EVIDENCE_V220 = Object.freeze({
  ...RUNTIME_GEOMETRY_EVIDENCE_V226,
  ...runtimeApiEvidence('ce76248efaa4dc64f23641a5460d600b4d83588d654e0ab462c32cfad01c0f56', '2026-12-23'),
} as const)
