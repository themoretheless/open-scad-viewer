import { computed } from 'svet'
import { lineAndColumn } from '../appHelpers'
import type {
  DistanceMeasurement as PanelMeasurement,
  InspectSelection,
  SceneMeshRow,
  SourceProvenanceRow,
} from '../components/cadPanels.types'
import type { MeshData } from '../core/mesh'
import { inspectMesh } from '../kernel/meshInspection'
import { measureBodyProperties, type BodyProperties } from '../app/bodyProperties'
import type { UseViewportDisplayControlsOptions } from './useViewportDisplayControls'

export function useViewportInspection({
  sceneMeshes,
  meshVisibility,
  renderedSource,
  code,
  selectedMesh,
  hoveredHit,
  selectedHit,
  measurement,
  lang,
  translate: t,
}: UseViewportDisplayControlsOptions) {
  const sceneRows = computed<SceneMeshRow[]>(() =>
    sceneMeshes.value.map((mesh, index) => {
      const meshId = mesh.entityId ?? index
      const grouped = new Map<string | number, SourceProvenanceRow>()
      for (const run of mesh.provenance) {
        if (!run.source) continue
        const sourceKey = run.source.instanceId ?? run.source.operationId ?? run.source.id
        const existing = grouped.get(sourceKey)
        const triangleCount = run.triangleEnd - run.triangleStart
        if (existing) existing.triangleCount = (existing.triangleCount ?? 0) + triangleCount
        else {
          const location = lineAndColumn(renderedSource.value || code.value, run.source.start)
          grouped.set(sourceKey, {
            id: `${meshId}:${sourceKey}`,
            sourceId: run.source.id,
            label: run.source.label,
            sourceStart: run.source.start,
            sourceEnd: run.source.end,
            line: location.line,
            column: location.column,
            originalId: run.source.originalId,
            triangleCount,
            color: mesh.color,
          })
        }
      }
      return {
        id: meshId,
        name: `${t('object')} ${index + 1}`,
        visible: meshVisibility.value[index] !== false,
        triangleCount: mesh.indices.length / 3,
        color: mesh.color,
        sources: [...grouped.values()],
      }
    }),
  )

  const sceneMeshId = (index: number | null) => (index === null ? null : (sceneMeshes.value[index]?.entityId ?? index))
  const selectedSceneMeshId = computed(() => sceneMeshId(selectedMesh.value))
  const hoveredMesh = computed(() => sceneMeshId(hoveredHit.value?.meshIndex ?? null))

  const bodyPropertiesCache = new WeakMap<MeshData, BodyProperties>()
  /** Per-body measured properties of the selected body; volume only when the body is closed. */
  function bodyInspection(mesh: MeshData): Partial<InspectSelection> {
    let properties = bodyPropertiesCache.get(mesh)
    if (!properties) {
      properties = measureBodyProperties(mesh)
      bodyPropertiesCache.set(mesh, properties)
    }
    return {
      surfaceArea: properties.surfaceArea,
      ...(properties.closed ? { volume: Math.abs(properties.volume) } : {}),
      vertexCount: properties.vertexCount,
      edgeCount: properties.edgeCount,
      faceCount: properties.faceCount,
      closed: properties.closed,
      ...(properties.centroid ? { centroid: properties.centroid } : {}),
    }
  }

  const currentInspection = computed<InspectSelection | null>(() => {
    const index = selectedMesh.value
    const mesh = index === null ? null : sceneMeshes.value[index]
    if (!mesh || index === null) return null
    const facts = inspectMesh(mesh, index)
    const hit = selectedHit.value?.meshIndex === index ? selectedHit.value : null
    let source: SourceProvenanceRow | undefined
    if (hit?.source) {
      const location = lineAndColumn(renderedSource.value || code.value, hit.source.start)
      source = {
        id: `${mesh.entityId ?? index}:${hit.source.instanceId ?? hit.source.operationId ?? hit.source.originalId}`,
        sourceId: hit.source.id,
        label: hit.source.label,
        sourceStart: hit.source.start,
        sourceEnd: hit.source.end,
        line: location.line,
        column: location.column,
        originalId: hit.source.originalId,
        color: mesh.color,
      }
    }
    return {
      meshId: mesh.entityId ?? index,
      meshName: `${t('object')} ${index + 1}`,
      triangleCount: facts.triangles,
      ...bodyInspection(mesh),
      ...(hit?.point !== undefined ? { position: hit.point } : {}),
      // Edges and control points have no normal of their own.
      ...(hit?.native ? { part: hit.native } : hit?.normal !== undefined ? { normal: hit.normal } : {}),
      ...(facts.bounds != null ? { bounds: facts.bounds } : {}),
      ...(source !== undefined ? { source } : {}),
    }
  })

  const formatNumber = (value: number) => value.toLocaleString(lang.value, { maximumFractionDigits: 3 })
  /** What is chosen, in one line. */
  const selectedSummary = computed(() => {
    const index = selectedMesh.value
    if (index === null) return ''
    const { native: part, cycleCount = 0, cycleIndex = 0 } = selectedHit.value ?? {}
    return [
      `${t('selected')}: ${t('object')} ${index + 1} / ${sceneMeshes.value.length}`,
      part?.kind === 'edge' && `${t('edge')} ${formatNumber(part.length)} mm`,
      part?.kind === 'control-point' && `${t('controlPoint')} ${part.place?.join(':') ?? ''}`.trimEnd(),
      cycleCount > 1 && `${t('depthCandidate')} ${cycleIndex + 1}/${cycleCount}`,
    ]
      .filter(Boolean)
      .join(' · ')
  })

  const panelMeasurement = computed<PanelMeasurement | null>(() =>
    measurement.value
      ? {
          points: measurement.value.points,
          ...(measurement.value.distance != null ? { distance: measurement.value.distance } : {}),
        }
      : null,
  )

  return { sceneRows, selectedSceneMeshId, hoveredMesh, currentInspection, selectedSummary, panelMeasurement }
}
