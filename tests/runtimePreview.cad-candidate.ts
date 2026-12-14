import { describe, expect, it } from 'vitest'
import identity from '../src/generated/geometry-kernels/identity'
import {
  ACTIVE_GEOMETRY_MANIFEST_VERSIONS,
  GEOMETRY_MANIFEST_ARCHIVE,
  computeGeometryManifestDigest,
  geometryProviderAdmissionForManifest,
} from '../src/core/geometryExecution'
import { developmentManifest } from '../src/core/geometryExecution/developmentManifest'
import { GeometryBuildEngine, type GeometryBackendProvider } from '../src/kernel/geometryBuildEngine'
import { isExecutionDescriptor } from '../src/kernel/geometryWorkerProtocol/executionDescriptor'

describe('unpublished browser build', () => {
  const request = { quality: 'full', purpose: 'full' } as const
  for (const [kind, source] of [
    ['mesh', 'cube(1);'],
    ['brep', '// @language openscad-viewer/brep-1\ncube(1);'],
  ] as const) {
    it('binds only the built-in ' + kind + ' worker to an unqualified local manifest', async () => {
      const engine = new GeometryBuildEngine()
      const local = developmentManifest(kind)!
      expect(local).toBeDefined()
      expect(local.kernelFingerprint).toEqual('sha256:' + identity.sha256)
      expect(local.qualification).toMatchObject({ status: 'not-qualified', recordId: null })
      expect(local.dependency.sbomSha256).toBeNull()
      expect(local.manifestDigest).toBe(computeGeometryManifestDigest(local))
      expect(geometryProviderAdmissionForManifest(local)).toMatchObject({
        allowed: false,
        reasonCode: 'qualification-incomplete',
      })
      expect(Object.isFrozen(local.qualification)).toBe(true)
      expect(local.capabilityManifestVersion in GEOMETRY_MANIFEST_ARCHIVE).toBe(false)
      if (!Object.values(GEOMETRY_MANIFEST_ARCHIVE).some(m => m.kernelFingerprint === local.kernelFingerprint)) {
        expect(() => ACTIVE_GEOMETRY_MANIFEST_VERSIONS[kind]).toThrow(/No qualified runtime manifest/)
      }
      const plan = engine.planSource(source, request)
      expect(plan.engineClass).toBe(kind)
      expect(plan.manifestDigest).toBe(local.manifestDigest)
      expect(isExecutionDescriptor(plan, 'full', 'runtime-or-planned')).toBe(true)
      expect(isExecutionDescriptor(plan, 'full')).toBe(false)
      for (const field of ['manifestDigest', 'engineKey', 'kernelFingerprint', 'capabilityManifestVersion']) {
        expect(isExecutionDescriptor({ ...plan, [field]: 'f'.repeat(64) }, 'full', 'runtime-or-planned')).toBe(false)
      }
      expect(() => new GeometryBuildEngine([local as unknown as GeometryBackendProvider])).toThrow(/built-in/)
      const denied = new GeometryBuildEngine(undefined, { revokedManifestDigests: [local.manifestDigest] })
      await expect(denied.buildSource(source, request)).rejects.toThrow(/revoked/)
    })
  }
})
