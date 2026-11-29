import type { GeometryEngineStaticManifest } from '../geometryExecution'
import { computeGeometryManifestDigest } from './geometryEngineClassForLanguageContract'
import { runtimeEvidenceByVersion } from './runtimeEvidenceByVersion'

// Private candidate binding. Publication requires the referenced complete
// qualification record; historical manifests remain immutable.
function bindCurrentRuntime(
  base: GeometryEngineStaticManifest,
  version: string,
  engineKey: string,
  evidence: {
    wasmSha256: string
    noticesSha256: string
    lockfileSha256: string
    recordId: string
    corpusVersion: string
  },
): GeometryEngineStaticManifest {
  const manifest: GeometryEngineStaticManifest = {
    ...base,
    engineKey,
    capabilityManifestVersion: version,
    kernelFingerprint: `sha256:${evidence.wasmSha256}`,
    qualification: {
      status: 'qualified',
      recordId: evidence.recordId,
      corpusVersion: evidence.corpusVersion,
      target: 'browser-worker/node-mcp',
    },
    dependency: { ...base.dependency, sbomSha256: evidence.noticesSha256, lockfileSha256: evidence.lockfileSha256 },
    manifestDigest: '',
  }
  manifest.manifestDigest = computeGeometryManifestDigest(manifest)
  return manifest
}

type RuntimeVersion = keyof typeof runtimeEvidenceByVersion
type RuntimeManifestKey = `own-rust-node-v${RuntimeVersion}` | `brep-closed-v${RuntimeVersion}`

export function bindRuntimeArchive(mesh: GeometryEngineStaticManifest, brep: GeometryEngineStaticManifest) {
  // Keep the archive in descending release order for callers enumerating providers.
  const runtimeManifestEntries = Object.entries(runtimeEvidenceByVersion)
    .reverse()
    .flatMap(([version, evidence]) => {
      const meshKey = `own-rust-node-v${version}`
      const brepKey = `brep-closed-v${version}`
      return [
        [meshKey, bindCurrentRuntime(mesh, meshKey, `own-rust-cad-v${version}`, evidence)],
        [brepKey, bindCurrentRuntime(brep, brepKey, `rust-brep-closed-v${version}`, evidence)],
      ] as const
    })
  return Object.fromEntries(runtimeManifestEntries) as Record<RuntimeManifestKey, GeometryEngineStaticManifest>
}
