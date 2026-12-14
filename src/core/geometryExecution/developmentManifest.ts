import identity from '../../generated/geometry-kernels/identity'
import {
  CURRENT_GEOMETRY_MANIFEST_VERSIONS,
  GEOMETRY_MANIFEST_ARCHIVE,
  type GeometryEngineClass,
  type GeometryEngineStaticManifest,
} from '../geometryExecution'
import { deepFreeze } from '../objects'
import { computeGeometryManifestDigest } from './manifestDigest'

// Only the serve-only CAD preview plugin injects this fingerprint. A dev
// worker has no release record and never joins the archive or MCP registry.
declare const __OSV_BROWSER_CAD_PREVIEW_SHA256__: string
const previews = new Map<GeometryEngineClass, GeometryEngineStaticManifest>()

export function developmentManifest(engine: GeometryEngineClass): GeometryEngineStaticManifest | undefined {
  if (typeof __OSV_BROWSER_CAD_PREVIEW_SHA256__ === 'undefined' || !import.meta.env?.DEV) return
  if (__OSV_BROWSER_CAD_PREVIEW_SHA256__ !== identity.sha256 || !/^[a-f0-9]{64}$/.test(identity.sha256))
    throw new Error('Local CAD preview identity does not match the staged artifact')
  const existing = previews.get(engine)
  if (existing) return existing
  const contract = GEOMETRY_MANIFEST_ARCHIVE[CURRENT_GEOMETRY_MANIFEST_VERSIONS[engine]]
  const preview: GeometryEngineStaticManifest = {
    ...contract,
    displayName: contract.displayName + ' (local preview)',
    engineKey: 'local-cad-' + engine,
    capabilityManifestVersion: 'local-cad-' + engine + '-' + identity.sha256,
    kernelFingerprint: 'sha256:' + identity.sha256,
    maturity: 'contract',
    deployment: 'not-deployed',
    qualification: { status: 'not-qualified', recordId: null, corpusVersion: null, target: 'local-browser-worker' },
    dependency: { ...contract.dependency, sbomRef: null, sbomSha256: null, lockfileSha256: null },
    manifestDigest: '',
  }
  preview.manifestDigest = computeGeometryManifestDigest(preview)
  previews.set(engine, deepFreeze(preview))
  return preview
}
