import type { GeometryEngineStaticManifest } from '../geometryExecution'
import { computeGeometryManifestDigest } from './manifestDigest'
import { deepFreeze } from '../objects'

const ownRustCadManifestV1: GeometryEngineStaticManifest = {
  engineClass: 'mesh',
  displayName: 'Own Rust CAD',
  permanent: true,
  maturity: 'production',
  engineKey: 'own-rust-cad-v1',
  kernelFingerprint: 'sha256:fde93f46f61330609eaab5c7470be0bb24a2ff14a64d0b83788c5c0051d82af6',
  semanticProgramVersion: 'legacy-direct-evaluator-v1',
  capabilityManifestVersion: 'own-rust-node-v1',
  languageContracts: ['legacy/current'],
  inputContract: 'legacy-source-direct',
  capabilities: ['analysis.metrics', 'csg.boolean', 'export.obj', 'export.stl', 'geometry.mesh'],
  plannedCapabilities: ['provenance.source-ranges'],
  qualities: ['preview', 'full'],
  representations: ['mesh'],
  plannedRepresentations: [],
  exportFormats: ['stl', 'obj'],
  plannedExportFormats: [],
  limits: { sourceCharacters: 250_000, triangles: 750_000 },
  isolation: 'in-process-serialized',
  deployment: 'node-mcp',
  qualification: {
    status: 'qualified',
    recordId: 'docs/qualification/own-rust-cad-v1.json',
    corpusVersion: 'own-rust-cad-v1',
    target: 'browser-worker/node-mcp',
  },
  dependency: {
    packageName: 'workspace:geometry-bridge',
    version: '0.1.0',
    licenseExpression: 'MIT',
    sbomRef: 'THIRD_PARTY_NOTICES.md',
    sbomSha256: 'ff988c02c87aac5ee582a393378bb59ff40a024850dd377abd0cde7fdad231e6',
    lockfileSha256: '70eb933b3607298caa00f7cdd96a953f313e6cc080a34f9b3c5c58694c765704',
  },
  rollbackCompatibility: {
    disableEngineCapability: true,
    sourceContractPreserved: true,
    crossEngineFallback: false,
    minimumCatalogSchema: 3,
  },
  manifestDigest: '',
  automaticFallback: false,
}
ownRustCadManifestV1.manifestDigest = computeGeometryManifestDigest(ownRustCadManifestV1)
deepFreeze(ownRustCadManifestV1)
export { ownRustCadManifestV1 }
