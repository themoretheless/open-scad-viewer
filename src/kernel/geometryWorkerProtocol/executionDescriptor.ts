import { developmentManifest } from '../../core/geometryExecution/developmentManifest'
import { GEOMETRY_MANIFEST_ARCHIVE, geometryEngineClassForLanguageContract } from '../../core/geometryExecution'
import type { GeometryExecutionDescriptor } from '../../core/geometryExecution'
import type { GeometryQuality } from '../../core/build'
import { isNonNegativeFiniteNumber } from '../../core/workerPayloadPrimitives'
import { hasExactKeys, isDenseExactArray, isRecord, hasBoundedDataProperties } from './isRecord'

export function isExecutionDescriptor(
  value: unknown,
  quality: GeometryQuality,
  allowedEvidence: 'runtime' | 'runtime-or-planned' = 'runtime',
): value is GeometryExecutionDescriptor {
  if (
    !isRecord(value) ||
    !hasExactKeys(value, [
      'languageContract',
      'requiredCapabilities',
      'engineClass',
      'engineKey',
      'kernelFingerprint',
      'semanticProgramVersion',
      'capabilityManifestVersion',
      'manifestDigest',
      'purpose',
      'quality',
      'representation',
      'evidence',
      'effectiveLimits',
      'automaticFallback',
    ]) ||
    (value.languageContract !== 'legacy/current' && value.languageContract !== 'openscad-viewer/brep-1') ||
    (value.engineClass !== 'mesh' && value.engineClass !== 'brep') ||
    value.engineClass !== geometryEngineClassForLanguageContract(value.languageContract) ||
    typeof value.engineKey !== 'string' ||
    !value.engineKey ||
    typeof value.kernelFingerprint !== 'string' ||
    !value.kernelFingerprint ||
    typeof value.semanticProgramVersion !== 'string' ||
    !value.semanticProgramVersion ||
    typeof value.capabilityManifestVersion !== 'string' ||
    !value.capabilityManifestVersion ||
    typeof value.manifestDigest !== 'string' ||
    !/^[a-f0-9]{64}$/.test(value.manifestDigest) ||
    value.purpose !== quality ||
    value.quality !== quality ||
    (value.representation !== 'mesh' && value.representation !== 'brep') ||
    (value.engineClass === 'mesh' && value.representation !== 'mesh') ||
    (allowedEvidence === 'runtime'
      ? value.evidence !== 'runtime'
      : value.evidence !== 'runtime' && value.evidence !== 'planned') ||
    value.automaticFallback !== false ||
    !isDenseExactArray(value.requiredCapabilities, 32) ||
    value.requiredCapabilities.some(
      capability => typeof capability !== 'string' || !/^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$/.test(capability),
    ) ||
    new Set(value.requiredCapabilities).size !== value.requiredCapabilities.length ||
    !isRecord(value.effectiveLimits) ||
    !hasBoundedDataProperties(value.effectiveLimits, 32) ||
    Object.values(value.effectiveLimits).some(limit => !isNonNegativeFiniteNumber(limit))
  )
    return false

  const manifest =
    developmentManifest(value.engineClass) ??
    GEOMETRY_MANIFEST_ARCHIVE[value.capabilityManifestVersion as keyof typeof GEOMETRY_MANIFEST_ARCHIVE]
  if (
    !manifest ||
    value.capabilityManifestVersion !== manifest.capabilityManifestVersion ||
    value.engineClass !== manifest.engineClass ||
    value.engineKey !== manifest.engineKey ||
    value.kernelFingerprint !== manifest.kernelFingerprint ||
    value.semanticProgramVersion !== manifest.semanticProgramVersion ||
    value.manifestDigest !== manifest.manifestDigest ||
    !(manifest.languageContracts as readonly string[]).includes(value.languageContract as string) ||
    !(manifest.qualities as readonly string[]).includes(quality)
  )
    return false

  const representations =
    value.evidence === 'runtime'
      ? (manifest.representations as readonly string[])
      : ([...manifest.representations, ...manifest.plannedRepresentations] as readonly string[])
  if (!representations.includes(value.representation as string)) return false
  if (
    value.evidence === 'runtime' &&
    (value.requiredCapabilities as string[]).some(
      capability => !(manifest.capabilities as readonly string[]).includes(capability),
    )
  )
    return false

  const effectiveLimits = value.effectiveLimits as Record<string, number>
  const manifestLimits = manifest.limits as Readonly<Record<string, number>>
  const limitKeys = Object.keys(effectiveLimits).sort()
  const manifestLimitKeys = Object.keys(manifestLimits).sort()
  return (
    limitKeys.length === manifestLimitKeys.length &&
    limitKeys.every((key, index) => key === manifestLimitKeys[index] && effectiveLimits[key] === manifestLimits[key])
  )
}
